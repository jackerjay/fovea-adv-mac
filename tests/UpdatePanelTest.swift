import AppKit
import WebKit

// Load the packaged page in WKWebView with the production update session.
// Only the connection snapshot and the app's message dispatcher are test doubles.
// This executable has no device command path. "Review" is the last action.
@main @MainActor final class UpdatePanelTest: NSObject, WKScriptMessageHandler {
    private var web: WKWebView!
    private var feed: UpdateSession!
    private var target: UpdateTarget!
    private var actions = [String]()
    private var renderFailed = false
    enum Issue: Error { case page, buttons, state, screenshot }

    static func main() {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        Task { @MainActor in
            do { try await UpdatePanelTest().run(); exit(0) }
            catch { print("FAIL WKWebView update test", error); exit(1) }
        }
        app.run()
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame, let cmd = message.body as? String else { return }
        actions.append(cmd)
        switch cmd {
        case "update:check": feed.check(target)
        case "update:download": feed.download(target)
        case "update:review": break
        default: renderFailed = true
        }
    }

    private func waitFor(_ expression: String) async throws {
        for _ in 0..<250 {
            if renderFailed { throw Issue.page }
            if try await web.evaluateJavaScript(expression) as? Bool == true { return }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
        print("Timed out", expression, feed.stage, actions)
        throw Issue.state
    }

    private func capture(_ name: String, in folder: URL) async throws {
        let shot = try await web.takeSnapshot(configuration: nil)
        guard let tiff = shot.tiffRepresentation,
              let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:]) else {
            throw Issue.screenshot
        }
        try png.write(to: folder.appendingPathComponent(name + ".png"))
    }

    func run() async throws {
        let args = CommandLine.arguments
        let base = args[1], key = URL(fileURLWithPath: args[2])
        let delegate = try LocalTLS(URL(fileURLWithPath: args[3]), URL(string: base)!.port!)
        let ui = URL(fileURLWithPath: args[4])
        let folder = URL(fileURLWithPath: args[7])
        let now = Date().timeIntervalSince1970
        let migration = args[8] == "tested"
        var desk: [String: Any] = ["wired": true, "direct": true, "sync": "ready", "recording": 0]
        if !migration { desk["slot"] = "app1" }
        let state: [String: Any] = [
            "phase": "online", "name": "DOT-TEST", "tag": "M-TEST", "generation": 9, "verified": true,
            "binding": "local", "keyboard": true, "voiceReady": true, "protocol": "DOT2", "statusAt": now,
            "firmware": args[5], "firmwareBuild": Int(args[6])!,
            "voice": ["stage": "ready", "audio": "ready"],
            "desk": desk]
        guard let device = UpdateTarget(state) else { throw Issue.state }
        target = device
        let domain = "local.fovea.adv.paneltest." + UUID().uuidString
        let defaults = UserDefaults(suiteName: domain)!
        defer { defaults.removePersistentDomain(forName: domain) }
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.userContentController.add(self, name: "adv")
        web = WKWebView(frame: NSRect(x: 0, y: 0, width: 1128, height: 685), configuration: configuration)
        let window = NSWindow(contentRect: web.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = web
        defer { window.contentView = nil; configuration.userContentController.removeScriptMessageHandler(forName: "adv") }
        feed = UpdateSession(key: key, defaults: defaults, makeSession: { FirmwareChannel.session(delegate: delegate) }) { [weak self] model in
            self?.web.callAsyncJavaScript("receiveChannel(model)", arguments: ["model": model], in: nil, in: .page) { result in
                if case .failure = result { self?.renderFailed = true }
            }
        }
        web.loadFileURL(ui.appendingPathComponent("index.html"), allowingReadAccessTo: ui)
        try await waitFor("typeof receiveChannel==='function' && document.readyState==='complete'")
        web.callAsyncJavaScript("""
            prefs('zh-CN', 'menu')
            receive(state)
            document.querySelector('nav [data-page=firmware]').click()
            """, arguments: ["state": state], in: nil, in: .page) { [weak self] result in
                if case .failure = result { self?.renderFailed = true }
            }
        try await waitFor("!$('normalPanel').hidden && page==='firmware'")
        try feed.configure(base + "/view", migration ? .tested : .preview)
        try await waitFor("!$('normalPanel').hidden && !$('onlineAction').disabled && $('onlineAction').dataset.action==='check'")
        _ = try await web.evaluateJavaScript("$('onlineAction').click()")
        try await waitFor("channelState.stage==='found' && $('onlineAction').dataset.action==='download'")
        if migration {
            try await waitFor("!$('normalSource').textContent.includes('app') && !$('normalChoose').disabled")
        }
        try await capture("found", in: folder)
        guard actions == ["update:check"], feed.verified(for: target) == nil else { throw Issue.buttons }
        _ = try await web.evaluateJavaScript("$('onlineAction').click()")
        try await waitFor("channelState.stage==='verified' && $('onlineAction').dataset.action==='review'")
        try await capture("review", in: folder)
        guard actions == ["update:check", "update:download"], let pkg = feed.verified(for: target) else { throw Issue.buttons }
        _ = try await web.evaluateJavaScript("$('onlineAction').click()")
        try await Task.sleep(nanoseconds: 200_000_000)
        guard actions == ["update:check","update:download","update:review"] else { throw Issue.buttons }
        feed.reconcile(nil)
        try await waitFor("channelState.stage==='idle'")
        guard feed.verified(for: target) == nil else { throw Issue.state }
        print("PASS packaged WKWebView + Swift + HTTPS", args[5], args[8], actions, pkg.version, pkg.build, pkg.digest, "no install")
    }
}
