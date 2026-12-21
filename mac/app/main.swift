import AppKit
import WebKit
import UniformTypeIdentifiers

private let resources = Bundle.main.resourceURL!
private let ui = resources.appendingPathComponent("ui")
private let index = ui.appendingPathComponent("index.html")
private let smoke = CommandLine.arguments.contains("--smoke-test")

private func isLocalPage(_ url: URL?) -> Bool {
    guard let url, url.isFileURL else { return false }
    return url.standardizedFileURL.path == index.standardizedFileURL.path
}

// A transparent native view only receives presses over the title and brand.
// WebKit reports layout on resize, never in the middle of a mouse-down.
private final class TitleStrip: NSView {
    private var header = NSRect.zero
    private var brand = NSRect.zero
    private var anchor: NSPoint?
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    func install(in window: NSWindow, over web: WKWebView) {
        let content = NSView(frame: NSRect(origin: .zero, size: window.frame.size))
        window.contentView = content
        for view in [web, self] as [NSView] {
            view.frame = content.bounds
            view.autoresizingMask = [.width, .height]
            content.addSubview(view)
        }
    }

    func update(_ message: Any) {
        guard let values = message as? [CGFloat], values.count == 4,
              values.allSatisfy({ $0.isFinite && $0 >= 0 }) else { return }
        header = NSRect(x: 0, y: 0, width: values[0], height: min(values[1], 110))
        brand = NSRect(x: 0, y: 0, width: min(values[2], 250), height: min(values[3], 150))
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        let p = NSPoint(x: point.x, y: bounds.height - point.y)
        return header.contains(p) || brand.contains(p) ? self : nil
    }

    override func mouseDown(with event: NSEvent) {
        anchor = nil
        guard let window, !window.styleMask.contains(.fullScreen), window.attachedSheet == nil else { return }
        anchor = event.locationInWindow
        if NSEvent.pressedMouseButtons & 1 != 0 { window.performDrag(with: event) }
    }

    override func mouseDragged(with event: NSEvent) {
        // Input forwarded directly to the window may bypass WindowServer tracking.
        guard let window, let anchor else { return }
        let p = window.convertPoint(toScreen: event.locationInWindow)
        var frame = window.frame
        frame.origin = NSPoint(x: p.x - anchor.x, y: p.y - anchor.y)
        let screen = NSScreen.screens.first { $0.frame.contains(p) }
        window.setFrameOrigin(window.constrainFrameRect(frame, to: screen).origin)
    }

    override func mouseUp(with event: NSEvent) { anchor = nil }
}

// Only an allowlisted command can leave the page. Only display fields enter it.
final class App: NSObject, NSApplicationDelegate, NSWindowDelegate, WKNavigationDelegate, WKScriptMessageHandler {
    private let defaults = UserDefaults.standard
    private var english: Bool { defaults.string(forKey: "language") == "en" }
    private var background: Bool { defaults.string(forKey: "closeMode") == "background" }
    private var window: NSWindow!
    private let titleStrip = TitleStrip()
    private var web: WKWebView!
    private var status: NSStatusItem?
    private lazy var tray = TrayArt(ui: ui).map { art in
        TrayPopover(art: art) { [weak self] action, state in self?.trayAction(action, from: state) }
    }
    private var trayState: TrayState {
        TrayState(snapshot, english: english, blocked: firmware.busy || updating)
    }
    private var process: Process?
    private var commands: FileHandle?
    private var loaded = false
    private var screenTicket: Int?
    private var screenVisible: Bool {
        !smoke && loaded && !firmware.busy && !updating && !NSApp.isHidden && window.isVisible &&
        !window.isMiniaturized && window.occlusionState.contains(.visible)
    }
    private var snapshot: [String: Any] = ["phase": "searching"]
    private var voice: [String: Any] { snapshot["voice"] as? [String: Any] ?? [:] }
    private var voiceStage: String { voice["stage"] as? String ?? "idle" }
    private var audioState: String { voice["audio"] as? String ?? "unknown" }
    private var recording: Bool { ["speaking", "draining", "pausing"].contains(voiceStage) }
    private var history: [String: Any] { snapshot["history"] as? [String: Any] ?? [:] }
    private var historyOn: Bool { history["enabled"] as? Bool == true }
    private var historyLocales: [String] { history["locales"] as? [String] ?? [] }
    private let historyQueue = DispatchQueue(label: "com.fovea.adv.history", qos: .userInitiated)
    private var changingChannel = false
    private var lastUpdate = ProcessInfo.processInfo.systemUptime
    private var testing = false
    private var refreshReceived = false
    private let firmware = Firmware()
    private lazy var feed = UpdateSession(key: resources.appendingPathComponent("release.der")) { [weak self] in
        self?.showChannel($0)
    }
    private var updateActivity: NSObjectProtocol?
    private var updating: Bool {
        let desk = snapshot["desk"] as? [String: Any]
        let transfer = desk?["upgrade"] as? [String: Any]
        return ["confirm", "write", "verify", "restart"].contains(transfer?["stage"] as? String ?? "")
    }

    private func t(_ zh: String, _ en: String) -> String { english ? en : zh }

    func applicationDidFinishLaunching(_ notification: Notification) {
        signal(SIGPIPE, SIG_IGN)
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.userContentController.add(self, name: "adv")
        config.userContentController.add(self, name: "titleStrip")
        web = WKWebView(frame: .zero, configuration: config)
        web.navigationDelegate = self
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1128, height: 685),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                          backing: .buffered, defer: false)
        window.title = "Fovea ADV"
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.minSize = NSSize(width: 875, height: 590)
        titleStrip.install(in: window, over: web)
        window.delegate = self
        window.isReleasedWhenClosed = false
        window.center()
        firmware.onChange = { [weak self] model in
            self?.showFirmware(model)
            self?.renderMenu()
            if model["stage"] as? String == "verified" { self?.send("refresh") }
        }
        web.loadFileURL(index, allowingReadAccessTo: ui)
        if smoke {
            DispatchQueue.main.asyncAfter(deadline: .now() + 38) { self.finishTest(false, "timeout") }
        } else {
            setupMenu()
            openWindow()
        }
        startReader()
        Timer.scheduledTimer(withTimeInterval: 5, repeats: true) { [weak self] _ in
            guard let self else { return }
            if ProcessInfo.processInfo.systemUptime - self.lastUpdate > 35 {
                self.update(["phase": "stopped"])
            } else {
                self.renderMenu()
            }
        }
    }

    private func item(_ title: String, _ action: Selector? = nil, _ key: String = "") -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.target = self
        return item
    }

    private func setupMenu() {
        let main = NSMenu()
        let root = main.addItem(withTitle: "Fovea ADV", action: nil, keyEquivalent: "")
        let app = NSMenu()
        app.addItem(item(t("打开 Fovea ADV", "Open Fovea ADV"), #selector(openWindow), "o"))
        app.addItem(item(t("刷新设备", "Refresh device"), #selector(refresh), "r"))
        app.addItem(item(t("关闭窗口", "Close window"), #selector(hideWindow), "w"))
        app.addItem(.separator())
        app.addItem(item(t("退出 Fovea ADV", "Quit Fovea ADV"), #selector(quit), "q"))
        root.submenu = app
        let edit = main.addItem(withTitle: t("编辑", "Edit"), action: nil, keyEquivalent: "")
        let actions = NSMenu()
        for (title, action, key) in [(t("剪切","Cut"), #selector(NSText.cut(_:)), "x"),
                                      (t("复制","Copy"), #selector(NSText.copy(_:)), "c"),
                                      (t("粘贴","Paste"), #selector(NSText.paste(_:)), "v"),
                                      (t("全选","Select All"), #selector(NSText.selectAll(_:)), "a")] {
            actions.addItem(withTitle: title, action: action, keyEquivalent: key)
        }
        edit.submenu = actions
        NSApp.mainMenu = main
        renderMenu()
    }

    private func renderMenu() {
        guard !smoke else { return }
        if background {
            if let status {
                tray?.close()
                NSStatusBar.system.removeStatusItem(status)
            }
            status = nil
            return
        }
        if status == nil {
            status = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
            if let button = status?.button {
                button.image = tray?.art.statusImage
                if button.image == nil { button.title = "Fovea ADV" }
                button.imageScaling = .scaleNone
                button.setAccessibilityLabel("Fovea ADV")
                button.target = self
                button.action = #selector(toggleTray(_:))
                button.sendAction(on: [.leftMouseUp, .rightMouseUp])
            }
        }
        let model = trayState
        status?.button?.toolTip = "Fovea ADV · " + model.summary
        status?.button?.setAccessibilityValue(model.summary)
        tray?.refresh(model)
    }

    @objc private func toggleTray(_ sender: NSStatusBarButton) {
        let event = NSApp.currentEvent
        if let tray, event?.type != .rightMouseUp, event?.modifierFlags.contains(.control) != true {
            tray.toggle(from: sender, state: trayState)
            return
        }
        // Keep shortcuts such as refresh, pause and quit on secondary click.
        tray?.close()
        quickMenu().popUp(positioning: nil, at: NSPoint(x: 0, y: sender.bounds.maxY), in: sender)
    }

    private func trayAction(_ action: TrayAction, from presented: TrayState) {
        guard !smoke, !background else { return }
        let current = trayState
        let target: String
        switch action {
        case .bridge(let start):
            guard current.generation == presented.generation, current.canToggle, current.enabled != start else { return }
            voiceCommand(start ? "start" : "pause")
            return
        case .profile(let mode):
            guard current.canEdit, presented.canEdit, !recording,
                  let gen = current.generation, gen == presented.generation,
                  current.revision == presented.revision, current.profile == presented.profile,
                  mode == 0 || mode == 1, mode != current.profile?.mode,
                  let desk = snapshot["desk"] as? [String: Any], let saved = desk["config"] as? String,
                  var bytes = Data(base64Encoded: saved), bytes.count == 464 else { return }
            bytes[1] = UInt8(mode)
            send("desk:\(gen):\(bytes.base64EncodedString())")
            return
        case .home: target = "home"
        case .settings: target = "prefs"
        case .voice: target = "voice"
        case .shortcut: target = "shortcut"
        case .history: target = "records"
        }
        openWindow()
        guard loaded, isLocalPage(web.url), !firmware.busy, !updating else { return }
        web.callAsyncJavaScript("openFromTray(target)", arguments: ["target": target],
                                in: nil, in: .page, completionHandler: nil)
    }

    private func quickMenu() -> NSMenu {
        let online = snapshot["phase"] as? String == "online"
        let menu = NSMenu()
        menu.addItem(item(t("打开 Fovea ADV", "Open Fovea ADV"), #selector(openWindow)))
        menu.addItem(.separator())
        if online {
            let hid = snapshot["keyboard"] as? Bool
            let ready = snapshot["voiceReady"] as? Bool == true
            menu.addItem(item(hid == nil ? t("键盘状态未知", "Keyboard unknown") :
                                hid! ? t("键盘已连接", "Keyboard connected") : t("键盘未连接", "Keyboard disconnected")))
            let message = ["speaking": t("正在收音", "Receiving audio"), "draining": t("正在播放尾音", "Finishing audio"),
                           "pausing": t("收尾后暂停", "Pausing after audio"), "starting": t("正在启用语音", "Starting voice"),
                           "paused": t("语音已暂停", "Voice paused")][voiceStage]
            menu.addItem(item(message ?? (ready ? t("语音桥就绪", "Voice bridge ready") : t("语音桥未就绪", "Voice bridge not ready"))))
            if ["ready", "speaking", "draining"].contains(voiceStage) {
                menu.addItem(item(t("暂停语音", "Pause voice"), #selector(pauseVoice)))
            } else if !ready && snapshot["binding"] as? String == "local" && audioState == "ready"
                        && ["idle", "paired", "paused", "error"].contains(voiceStage) {
                menu.addItem(item(t("启用语音", "Enable voice"), #selector(startVoice)))
            }
        } else {
            menu.addItem(item(t("暂无设备数据", "No device data")))
        }
        menu.addItem(.separator())
        menu.addItem(item(t("听写记录", "Dictation history"), #selector(showHistory)))
        let toggle = item(t("在 Mac 上保存听写记录", "Save dictation history on Mac"),
                          historyOn || !historyLocales.isEmpty ? #selector(toggleHistory) : nil)
        toggle.state = historyOn ? .on : .off
        menu.addItem(toggle)
        menu.addItem(.separator())
        menu.addItem(item(t("刷新设备", "Refresh device"), #selector(refresh)))
        menu.addItem(item(t("退出 Fovea ADV", "Quit Fovea ADV"), #selector(quit)))
        return menu
    }

    @objc private func showHistory() {
        openWindow()
        web.evaluateJavaScript("document.querySelector('nav [data-page=records]').click()")
    }

    @objc private func toggleHistory() {
        if historyOn { send("history:off"); return }
        showHistory()
        let preferred = history["locale"] as? String ?? ""
        if let locale = historyLocales.contains(preferred) ? preferred : historyLocales.first {
            historyCommand("history:enable:" + locale, fromMenu: true)
        }
    }

    private func historyCommand(_ cmd: String, fromMenu: Bool = false) {
        let parts = cmd.split(separator: ":", maxSplits: 4, omittingEmptySubsequences: false).map(String.init)
        guard parts.count >= 2, !smoke else { return }
        if parts[1] == "page", parts.count == 5, let token = Int(parts[2]),
           let offset = Int(parts[3]), offset >= 0, parts[4].utf8.count <= 1024 {
            historyQueue.async { [weak self] in
                let rows = HistoryReader().page(query: parts[4], offset: offset)
                DispatchQueue.main.async { [weak self] in
                    guard let self, self.loaded, isLocalPage(self.web.url) else { return }
                    self.web.callAsyncJavaScript("receiveHistory(token,rows,failed)",
                        arguments: ["token": token, "rows": rows ?? [], "failed": rows == nil],
                        in: nil, in: .page, completionHandler: nil)
                }
            }
            return
        }
        guard fromMenu || (NSApp.isActive && window.isKeyWindow && !window.isMiniaturized && window.isVisible) else { return }
        if cmd == "history:off" || cmd == "history:check" { send(cmd); return }
        guard parts.count == 3 else { return }
        let value = parts[2]
        let alert = NSAlert()
        let confirm: String
        switch parts[1] {
        case "copy" where HistoryReader.validID(value):
            let body = HistoryReader().page(query: "", offset: 0, id: value)?.first?["text"] as? String
            var copied = false
            if let body {
                NSPasteboard.general.clearContents()
                copied = NSPasteboard.general.setString(body, forType: .string)
            }
            web.callAsyncJavaScript("historyCopied(ok)", arguments: ["ok": copied],
                                    in: nil, in: .page, completionHandler: nil)
            return
        case "enable" where historyLocales.contains(value):
            let name = Locale(identifier: english ? "en" : "zh_CN").localizedString(forIdentifier: value) ?? value
            alert.messageText = historyOn ? t("切换本地转写语言？", "Change transcription language?") :
                t("在 Mac 上保存听写记录？", "Save dictation history on Mac?")
            alert.informativeText = t("从下一次 ADV 听写开始，使用\(name)在本机转写。仅保存最终文字和时间、时长、模式及设备信息，不保存录音。文字可能与 Typeless 润色结果不同。关闭后保留已有记录。",
                "Starting with the next ADV dictation, transcribe locally in \(name). Only final text, time, duration, mode and device details are saved. No recordings are kept. Text may differ from Typeless. Turning this off keeps existing entries.")
            confirm = historyOn ? t("切换", "Change") : t("开启记录", "Enable history")
        case "delete" where HistoryReader.validID(value):
            alert.messageText = t("删除 Mac 上的这条听写记录？", "Delete this entry from your Mac?")
            alert.informativeText = t("删除后无法恢复。", "This cannot be undone.")
            confirm = t("删除", "Delete")
        case "clear" where value == history["revision"] as? String:
            let n = history["count"] as? Int ?? 0
            alert.messageText = t("清空 Mac 上的全部 \(n) 条听写记录？", "Clear all \(n) entries on this Mac?")
            alert.informativeText = t("会清空全部记录，包括搜索结果之外的条目，并取消正在处理的转写。此操作无法撤销。",
                "This deletes all entries, including those outside your search, and cancels pending transcriptions. This cannot be undone.")
            confirm = t("清空", "Clear all")
        default: return
        }
        if parts[1] == "enable" {
            alert.addButton(withTitle: confirm)
            alert.addButton(withTitle: t("取消","Cancel"))
            if alert.runModal() == .alertFirstButtonReturn { send(cmd) }
        } else {
            alert.addButton(withTitle: t("取消","Cancel"))
            alert.addButton(withTitle: confirm).hasDestructiveAction = true
            if alert.runModal() == .alertSecondButtonReturn { send(cmd) }
        }
    }

    @objc private func openWindow() {
        if status != nil { tray?.close() }
        NSApp.setActivationPolicy(.regular)
        if window.isMiniaturized { window.deminiaturize(nil) }
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    @objc private func hideWindow() {
        guard !firmware.writing, !updating else { openWindow(); return }
        firmware.cancel()
        feed.cancel()
        stopScreen()
        window.orderOut(nil)
        NSApp.setActivationPolicy(.accessory)
    }

    private func stopScreen() {
        guard screenTicket != nil else { return }
        screenTicket = nil
        send("screen:off")
    }
    func windowDidChangeOcclusionState(_ notification: Notification) {
        if !screenVisible { stopScreen() }
    }
    func windowDidMiniaturize(_ notification: Notification) { stopScreen(); feed.cancel() }
    func applicationDidHide(_ notification: Notification) { stopScreen(); feed.cancel() }

    @objc private func quit() { NSApp.terminate(nil) }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if firmware.writing || updating { openWindow(); return .terminateCancel }
        guard recording && !smoke else { return .terminateNow }
        openWindow()
        let alert = NSAlert()
        alert.messageText = t("语音还在传输", "Audio is still in progress")
        alert.informativeText = t("松开语音键，等待尾音播放完毕后再退出。现在关窗也能继续听写。",
                                  "Release the voice key and let audio finish before quitting. You can close the window during dictation.")
        alert.runModal()
        return .terminateCancel
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        hideWindow()
        return false
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !smoke { openWindow() }
        return true
    }

    private func startReader() {
        guard process == nil else { return }
        let child = Process(), input = Pipe(), output = Pipe()
        child.executableURL = resources.appendingPathComponent("FoveaDeviceService/FoveaDeviceService")
        child.arguments = ["--app"]
        child.standardInput = input
        child.standardOutput = output
        do { try child.run() } catch {
            update(["phase": "stopped"])
            return
        }
        commands = input.fileHandleForWriting
        process = child
        update(["phase": "searching"])
        // Pipe reads may split UTF-8 characters or contain multiple snapshots.
        DispatchQueue.global(qos: .utility).async { [weak self] in
            var buffer = Data()
            // Never let a slow WebKit paint queue block telemetry or voice controls.
            let painting = DispatchSemaphore(value: 1)
            while true {
                let chunk = output.fileHandleForReading.availableData
                if chunk.isEmpty { break }
                buffer.append(chunk)
                while let end = buffer.firstIndex(of: 10) {
                    let line = buffer[..<end]
                    buffer.removeSubrange(...end)
                    guard line.count <= 65536,
                          let state = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else { continue }
                    if let frame = state["screen"] as? [String: Any],
                       let ticket = state["ticket"] as? Int, let generation = state["generation"] as? Int,
                       (frame["pixels"] as? String)?.utf8.count == 43200 {
                        guard painting.wait(timeout: .now()) == .success else { continue }
                        DispatchQueue.main.async { [weak self] in
                            guard let self, self.process === child, self.screenVisible,
                                  self.screenTicket == ticket, generation == self.snapshot["generation"] as? Int,
                                  self.snapshot["verified"] as? Bool == true, !self.recording else {
                                painting.signal()
                                return
                            }
                            self.web.callAsyncJavaScript("screenPreview.display(model)", arguments: ["model": state],
                                                         in: nil, in: .page) { _ in painting.signal() }
                        }
                        continue
                    }
                    guard state["phase"] is String else { continue }
                    DispatchQueue.main.async { [weak self] in
                        if self?.process === child { self?.update(state) }
                    }
                }
                if buffer.count > 65536 { break }
            }
            DispatchQueue.main.async { [weak self] in
                guard let self, self.process === child else { return }
                self.stopReader()
                self.update(["phase": "stopped"])
            }
        }
    }

    private func stopReader() {
        screenTicket = nil
        try? commands?.close()
        commands = nil
        if let process, process.isRunning { process.terminate() }
        process = nil
    }

    func applicationWillTerminate(_ notification: Notification) {
        firmware.cancel()
        feed.cancel()
        stopReader()
    }

    @objc private func refresh() {
        if snapshot["phase"] as? String == "stopped" { stopReader() }
        if process == nil { startReader() }
        else {
            send("refresh")
            if !smoke && !recording { send("audio:check") }
        }
    }

    @objc private func startVoice() { voiceCommand("start") }
    @objc private func pauseVoice() { voiceCommand("pause") }

    private func voiceCommand(_ action: String) {
        guard !updating else { return }
        guard !smoke, let generation = snapshot["generation"] as? Int, !voice.isEmpty else { return }
        if firmware.busy && ["start", "bind"].contains(action) { return }
        if action == "bind" {
            guard snapshot["binding"] as? String == "window", !recording else { return }
            let alert = NSAlert()
            alert.messageText = t("与这台 Mac 匹配语音？", "Pair voice with this Mac?")
            alert.informativeText = t("核对两端的 M 编号。只有在 ADV 上按 Enter 确认才会保存新匹配并替换旧匹配。按 Esc 取消。",
                                      "Compare the two M IDs. Only Enter on the ADV saves the new pairing and replaces the old one. Press Esc to cancel.")
            alert.addButton(withTitle: t("显示匹配编号", "Show pairing ID"))
            alert.addButton(withTitle: t("取消", "Cancel"))
            guard alert.runModal() == .alertFirstButtonReturn,
                  generation == snapshot["generation"] as? Int, snapshot["binding"] as? String == "window" else { return }
        }
        send("voice:\(action):\(generation)")
    }

    private func createChannel() {
        guard !smoke, !changingChannel, audioState == "missingChannel", !recording else { return }
        let alert = NSAlert()
        alert.messageText = t("创建 ADV 2ch？", "Create ADV 2ch?")
        alert.informativeText = t("将 BlackHole 2ch 作为唯一成员创建聚集设备。系统默认输入、输出和其他麦克风保持不变。",
                                  "This creates an aggregate device with BlackHole 2ch as its only member. Other devices and system defaults stay unchanged.")
        alert.addButton(withTitle: t("创建", "Create"))
        alert.addButton(withTitle: t("取消", "Cancel"))
        guard alert.runModal() == .alertFirstButtonReturn, audioState == "missingChannel" else { return }
        changingChannel = true
        let helper = Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent("adv-channel")
        DispatchQueue.global(qos: .userInitiated).async {
            let task = Process()
            task.executableURL = helper
            task.arguments = ["create"]
            task.standardOutput = FileHandle.nullDevice
            task.standardError = FileHandle.nullDevice
            let ok: Bool
            do {
                try task.run()
                task.waitUntilExit()
                ok = task.terminationStatus == 0
            } catch { ok = false }
            DispatchQueue.main.async {
                self.changingChannel = false
                self.send("audio:check")
                if !ok {
                    let failure = NSAlert()
                    failure.messageText = self.t("未能确认 ADV 2ch", "ADV 2ch could not be verified")
                    failure.informativeText = self.t("请在音频 MIDI 设置中检查设备名称和成员，再点重新检测。",
                                                      "Check names and members in Audio MIDI Setup, then check again.")
                    failure.runModal()
                }
            }
        }
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        if !smoke && ["missingDriver", "missingChannel", "conflict"].contains(audioState) {
            send("audio:check")
        }
    }

    private func send(_ command: String) {
        do { try commands?.write(contentsOf: Data((command + "\n").utf8)) }
        catch { stopReader(); update(["phase": "stopped"]) }
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let allowed = action.targetFrame?.isMainFrame == true && isLocalPage(action.request.url)
        if smoke && !allowed { finishTest(false, "navigation blocked") }
        decisionHandler(allowed ? .allow : .cancel)
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        stopScreen()
        loaded = false
        firmware.cancel()
        feed.cancel()
        webView.loadFileURL(index, allowingReadAccessTo: ui)
    }

    private func showFirmware(_ model: [String: Any]) {
        guard loaded else { return }
        web.callAsyncJavaScript("receiveFirmware(model)", arguments: ["model": model],
                                in: nil, in: .page, completionHandler: nil)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        loaded = true
        web.callAsyncJavaScript("prefs(lang, mode)",
                                arguments: ["lang": english ? "en" : "zh-CN",
                                            "mode": background ? "background" : "menu"],
                                in: nil, in: .page, completionHandler: nil)
        present()
        showFirmware(firmware.model)
        feed.present()
        if !smoke && CommandLine.arguments.contains("--show-keys") {
            web.evaluateJavaScript("document.querySelector('nav [data-page=keys]').click()")
        }
    }

    private var updateTarget: UpdateTarget? {
        guard !smoke, !firmware.busy, !updating, !recording else { return nil }
        return UpdateTarget(snapshot)
    }

    private func showChannel(_ state: [String: Any]) {
        guard loaded else { return }
        web.callAsyncJavaScript("receiveChannel(model)", arguments: ["model": state],
                                in: nil, in: .page, completionHandler: nil)
    }

    private func onlineUpdate(_ action: String) {
        if action == "update:cancel" { feed.cancel(); return }
        guard !smoke, !firmware.busy, !updating, window.isVisible, window.isKeyWindow,
              !window.isMiniaturized, NSApp.isActive, !feed.busy else { return }
        if action == "update:source" { feed.promptForSource(english: english); return }
        guard let target = updateTarget else { return }
        switch action {
        case "update:check": feed.check(target)
        case "update:download": feed.download(target)
        case "update:review":
            guard let pkg = feed.verified(for: target) else { return }
            confirmUpdate(pkg, for: target, online: true)
        default: return
        }
    }

    private func chooseUpdate() {
        guard window.isKeyWindow, NSApp.isActive, !feed.busy, let target = updateTarget else { return }
        let panel = NSOpenPanel()
        if let type = UTType(filenameExtension: "fadv") { panel.allowedContentTypes = [type] }
        panel.message = t("选择 Fovea ADV 签名更新包", "Select a signed Fovea ADV update")
        guard panel.runModal() == .OK, let url = panel.url, updateTarget == target else { return }
        do {
            let pkg = try UpdatePackage(url: url, key: resources.appendingPathComponent("release.der"), current: target.build)
            confirmUpdate(pkg, for: target, online: false)
        } catch {
            updateFailure(error)
        }
    }

    private func confirmUpdate(_ pkg: UpdatePackage, for target: UpdateTarget, online: Bool) {
        guard target == updateTarget, pkg.build > target.build else { return }
        let alert = NSAlert()
        alert.messageText = t("更新到 ", "Update to ") + "Fovea ADV \(pkg.version) · \(pkg.build)?"
        let warning = online && feed.track == .preview ? t("候选版，尚未完成实机验证。\n", "Preview build. Device testing pending.\n") : ""
        alert.informativeText = "\(target.name) · \(target.build) → \(pkg.build)\n" + warning +
            t("已核验签名。只写备用分区，保留配对和键位。请保持 USB 连接，继续后在 ADV 按回车确认。",
              "Signature verified. Only the inactive slot will change. Pairing and keys are preserved. Keep USB connected and press Enter on the ADV to confirm.")
        alert.addButton(withTitle: t("取消", "Cancel"))
        alert.addButton(withTitle: t("继续", "Continue"))
        guard alert.runModal() == .alertSecondButtonReturn,
              target == updateTarget, window.isVisible, !window.isMiniaturized,
              !online || feed.verified(for: target)?.digest == pkg.digest else { return }
        do {
            try pkg.stage()
            feed.cancel()
            stopScreen()
            send("desk:\(target.generation):upgrade-\(pkg.digest)")
        } catch {
            updateFailure(error)
        }
    }

    private func updateFailure(_ error: Error) {
        let alert = NSAlert()
        alert.messageText = t("未开始更新", "Update not started")
        if case UpdatePackage.Invalid.older = error {
            alert.informativeText = t("请选择比当前构建更新的固件。", "Choose a newer build.")
        } else {
            alert.informativeText = t("请检查型号、签名、文件完整性和本机缓存权限。", "Check the model, signature, file integrity and cache permissions.")
        }
        alert.runModal()
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame, message.webView === web, isLocalPage(web.url) else { return }
        if message.name == "titleStrip" {
            titleStrip.update(message.body)
            return
        }
        guard message.name == "adv", let cmd = message.body as? String else { return }
        if cmd.hasPrefix("history:") {
            historyCommand(cmd)
            return
        }
        switch cmd {
        case "screen:off":
            stopScreen()
        case "update:source", "update:check", "update:download", "update:review", "update:cancel":
            onlineUpdate(cmd)
        case "update:choose":
            chooseUpdate()
        case "firmware:cancel":
            firmware.cancel()
        case "firmware:first", "firmware:inspect", "firmware:update", "firmware:rollback", "firmware:install", "firmware:restore":
            guard !smoke, NSApp.isActive, window.isKeyWindow, window.isVisible, !window.isMiniaturized else { return }
            if updating || recording || ["ready", "starting", "pairing", "binding"].contains(voiceStage) {
                if !firmware.busy { showFirmware(["stage": "error", "reason": "busy"]) }
            } else if cmd == "firmware:inspect" || cmd == "firmware:first" {
                feed.cancel()
                firmware.inspect(first: cmd == "firmware:first")
            } else {
                firmware.confirm(String(cmd.dropFirst(9)), english: english, window: window)
            }
        case "refresh":
            if smoke { refreshReceived = true }
            refresh()
        case "project:mac", "project:firmware", "project:credits":
            guard !smoke, window.isKeyWindow else { return }
            let path = cmd == "project:mac" ? "fovea-adv-mac" :
                cmd == "project:firmware" ? "fovea-adv-firmware" : "fovea-adv-mac/blob/codex/main/outputs/ADV-Theme-Credits.md"
            if let url = URL(string: "https://github.com/jackerjay/" + path) { NSWorkspace.shared.open(url) }
        case "settings":
            NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.BluetoothSettings")!)
        case "voice:start", "voice:pause", "voice:bind", "voice:cancel":
            voiceCommand(String(cmd.dropFirst(6)))
        case "desk:read":
            guard !smoke, !firmware.busy, let gen = snapshot["generation"] as? Int else { return }
            send("desk:\(gen):read")
        case "agents:check", "agents:clear", "agents:private":
            if !smoke { send(cmd) }
        case "agents:install", "agents:remove", "agents:excerpts":
            guard !smoke else { return }
            let alert = NSAlert()
            alert.messageText = cmd == "agents:install" ? t("接入 Codex？", "Connect Codex?") :
                cmd == "agents:remove" ? t("移除 Codex 接入？", "Remove Codex integration?") :
                t("允许显示 Codex 回复摘录？", "Show excerpts from Codex replies?")
            alert.informativeText = cmd == "agents:excerpts" ?
                t("下一次完成起，回复开头最多 64 个字符会出现在本机和 ADV 屏幕上。内容可能含私人信息。", "Up to 64 characters from future replies appear here and on the ADV. They may include private details.") :
                t("仅修改 Fovea ADV 在本机 Codex 中的 Hook。保留其他配置和本机备份。", "Changes only Fovea ADV hooks in Codex. Keeps other entries and a local backup.")
            alert.addButton(withTitle: t("继续", "Continue"))
            alert.addButton(withTitle: t("取消", "Cancel"))
            if alert.runModal() == .alertFirstButtonReturn { send(cmd) }
        case "audio:check": send(cmd)
        case "audio:create": createChannel()
        case "audio:install":
            if !smoke && audioState == "missingDriver" {
                NSWorkspace.shared.open(URL(string: "https://existential.audio/blackhole/")!)
            }
        case "quit": quit()
        case "lang:en", "lang:zh-CN":
            defaults.set(String(cmd.dropFirst(5)), forKey: "language")
            setupMenu()
        case "mode:menu", "mode:background":
            defaults.set(String(cmd.dropFirst(5)), forKey: "closeMode")
            renderMenu()
        default:
            if cmd.hasPrefix("screen:") {
                let fields = cmd.split(separator: ":")
                guard fields.count == 3, let generation = Int(fields[1]), let ticket = Int(fields[2]),
                      ticket > 0, ticket <= Int(UInt32.max), screenVisible,
                      generation == snapshot["generation"] as? Int, snapshot["verified"] as? Bool == true,
                      let desk = snapshot["desk"] as? [String: Any], desk["screen"] as? Bool == true else {
                    stopScreen()
                    return
                }
                screenTicket = ticket
                send("screen:\(generation):\(ticket)")
                return
            }
            if cmd.hasPrefix("desk:save:") {
                let args = cmd.split(separator: ":")
                guard !smoke, !firmware.busy, !updating, !recording, args.count == 4,
                      let gen = Int(args[2]), gen == snapshot["generation"] as? Int,
                      let data = Data(base64Encoded: String(args[3])), data.count == 464,
                      let desk = snapshot["desk"] as? [String: Any],
                      let saved = desk["config"] as? String, let bytes = Data(base64Encoded: saved),
                      bytes.count == 464, data[4..<8] == bytes[4..<8] else { return }
                let alert = NSAlert()
                alert.messageText = t("将更改保存到 ADV？", "Save changes to ADV?")
                let name = snapshot["name"] as? String ?? "ADV"
                alert.informativeText = name + t(" 将保存键位、语音、主题及连接偏好。请先松开设备上的按键。", " will store key bindings, voice, theme and route preferences. Release all keys first.")
                alert.addButton(withTitle: t("保存并回读", "Save and verify"))
                alert.addButton(withTitle: t("取消", "Cancel"))
                if alert.runModal() == .alertFirstButtonReturn, gen == snapshot["generation"] as? Int {
                    send("desk:\(gen):\(args[3])")
                }
                return
            }
            guard cmd.hasPrefix("select:"), cmd.utf8.count == 17,
                  let choices = snapshot["choices"] as? [String],
                  choices.contains(String(cmd.dropFirst(7))) else { return }
            send(cmd)
        }
    }

    private func update(_ state: [String: Any]) {
        if state["verified"] as? Bool != true || state["generation"] as? Int != snapshot["generation"] as? Int {
            stopScreen()
        }
        snapshot = state
        feed.reconcile(updateTarget)
        if updating && updateActivity == nil {
            updateActivity = ProcessInfo.processInfo.beginActivity(options: [.userInitiated, .idleSystemSleepDisabled],
                                                                  reason: "Fovea ADV USB update")
            stopScreen()
        } else if !updating, let activity = updateActivity {
            ProcessInfo.processInfo.endActivity(activity)
            updateActivity = nil
        }
        lastUpdate = ProcessInfo.processInfo.systemUptime
        renderMenu()
        present()
    }

    private func present() {
        guard loaded else { return }
        let phase = snapshot["phase"] as? String ?? "invalid"
        guard smoke && !testing && !["searching", "connecting", "authorizing"].contains(phase) else {
            web.callAsyncJavaScript("receive(model)", arguments: ["model": snapshot],
                                    in: nil, in: .page, completionHandler: nil)
            return
        }
        testing = true
        let script = """
            await AdvArt.ready
            receive(model)
            const expected = model.battery == null ? '—' : model.battery + '%'
            getSelection().selectAllChildren(document.body)
            await new Promise(resolve => setTimeout(resolve, 60))
            const chromeOK = getSelection().isCollapsed && getComputedStyle(document.querySelector('#heading')).webkitUserSelect === 'none'
            document.querySelector('#refresh').click()
            const overviewOK = chromeOK && document.querySelector('#percent').textContent === expected &&
                   document.querySelectorAll('#homeFacts .datum').length === 6 &&
                   document.querySelector('#connection').textContent.length > 0 &&
                   document.querySelector('#name').textContent === (model.name || '') &&
                   Array.from(document.images).every(i => i.naturalWidth > 0)
            document.querySelector('nav [data-page="keys"]').click()
            const mapOK = document.querySelectorAll('#mapHardware #board button').length === 56 &&
                document.querySelector('#mapHardware').offsetWidth > 0 &&
                document.querySelector('#board [aria-pressed="true"]').dataset.index === '44' &&
                document.querySelector('#keyEdit .cap').textContent === 'Alt'
            document.querySelector('#mapView button:last-child').click()
            const gridOK = document.querySelectorAll('#board.diagram button').length === 56
            document.querySelector('nav [data-page="records"]').click()
            const historyOK = document.getElementById('records').offsetWidth > 0 &&
                document.querySelector('#historySwitch').getAttribute('aria-checked') === String(!!model.history?.enabled)
            document.querySelector('nav [data-page="screen"]').click()
            document.querySelector('[data-mirror="0"]').click()
            const lcd = document.getElementById('previewLCD')
            const size = lcd.getBoundingClientRect()
            const previewOK = lcd.width === 240 && lcd.height === 135 &&
                   size.width * devicePixelRatio === 480 && size.height * devicePixelRatio === 270 &&
                   lcd.toDataURL() === document.getElementById('deviceLCD').toDataURL() &&
                   document.querySelectorAll('#desktops button').length === 4
            document.querySelector('[data-dir="ArrowRight"]').click()
            const navOK = document.querySelector('[data-screen="1"]').getAttribute('aria-pressed') === 'true'
            document.querySelector('[data-mirror="1"]').click()
            return overviewOK && mapOK && gridOK && historyOK && previewOK && navOK && document.querySelectorAll('#stockApps button').length === 13
            """
        web.callAsyncJavaScript(script, arguments: ["model": snapshot], in: nil, in: .page) { response in
            let ok = (try? response.get() as? Bool) == true && !["stopped", "invalid"].contains(phase)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) {
                let strip = self.titleStrip
                let title = strip.hitTest(NSPoint(x: 290, y: strip.bounds.height - 40))
                let page = strip.hitTest(NSPoint(x: 290, y: strip.bounds.height - 200))
                self.finishTest(ok && self.refreshReceived && title === strip && page == nil, phase)
            }
        }
    }

    private func finishTest(_ passed: Bool, _ phase: String) {
        print("WKWebView \(passed ? "PASS" : "FAIL") phase=\(phase) loaded=\(loaded) model=\(snapshot["phase"] ?? "-")")
        stopReader()
        exit(passed ? 0 : 1)
    }
}

let app = NSApplication.shared
let delegate = App()
app.delegate = delegate
app.setActivationPolicy(smoke ? .accessory : .regular)
app.run()
