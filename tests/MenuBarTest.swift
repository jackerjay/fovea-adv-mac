import AppKit
import SwiftUI

// Exercise the actual native component, with no status item, service or device writes.
// Pass an optional folder for 2x screenshots, then an optional sanitized live snapshot.
@main
struct MenuBarTest {
    static func config(mode: UInt8 = 1, key: UInt8 = 25, mods: UInt8 = 5, source: UInt8 = 0) -> String {
        var raw = Data([1, mode, 12, 0, 7, 0, 0, 0, 0, 0, 0, 210, key, mods, source, 210])
        raw.append(Data(repeating: 255, count: 448))
        return raw.base64EncodedString()
    }

    @MainActor static func capture<V: View>(_ view: V, size: CGSize, url: URL) {
        let rect = NSRect(origin: .zero, size: size)
        let window = NSWindow(contentRect: rect, styleMask: .borderless, backing: .buffered, defer: false)
        window.isOpaque = false
        window.backgroundColor = .clear
        let host = NSHostingView(rootView: view)
        host.frame = rect
        window.contentView = host
        window.contentView?.layoutSubtreeIfNeeded()
        window.displayIfNeeded()
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.08))
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(2 * size.width),
            pixelsHigh: Int(2 * size.height), bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
            isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        bitmap.size = size
        host.cacheDisplay(in: rect, to: bitmap)
        try! bitmap.representation(using: .png, properties: [:])!.write(to: url)
    }

    @MainActor static func main() throws {
        let args = CommandLine.arguments
        _ = NSApplication.shared
        let ui = URL(fileURLWithPath: args[1])
        let art = TrayArt(ui: ui)!
        precondition(art.statusImage.size == NSSize(width: 60, height: 19))
        let left = NSRect(x: -1920, y: -300, width: 1920, height: 1080)
        let inset = NSRect(x: -1860, y: -300, width: 1860, height: 1048)
        precondition(TrayPlacement.point(mouseX: -1900, frame: left, visible: inset,
                                        thickness: 22) == NSPoint(x: -1859, y: 747))
        precondition(TrayPlacement.point(mouseX: 0, frame: left, visible: left,
                                        thickness: 22) == NSPoint(x: -1, y: 757))
        let stopped = TrayState(["phase":"stopped"], english: false, blocked: false,
                                readOnly: true, serviceSettings: true)
        let stoppedEn = TrayState(["phase":"stopped"], english: true, blocked: false,
                                  readOnly: true, serviceSettings: true)
        precondition(stopped.showServiceSettings && !stopped.canToggle && stopped.prompt == "设置设备服务")
        precondition(stoppedEn.prompt == "Set up device service" && !stoppedEn.canEdit)
        precondition(!TrayState(["phase":"stopped"], english: true, blocked: false).showServiceSettings)
        precondition(!TrayState(["phase":"searching"], english: true, blocked: false, serviceSettings: true).showServiceSettings)
        print("PASS stopped service navigation and menu placement on offset and inset displays")
        let now = 1000.0
        var sample: [String: Any] = [
            "phase": "online", "name": "DOT-31A7D2", "battery": 86, "batteryAt": now, "verified": true,
            "binding": "local", "voiceReady": false, "generation": 9, "mtu": 247,
            "voice": ["audio": "missingDriver", "stage": "idle"],
            "desk": ["config": config(), "sync": "ready", "revision": 7, "recording": 0]]
        func model(_ en: Bool = false, blocked: Bool = false) -> TrayState {
            TrayState(sample, english: en, blocked: blocked, now: now)
        }
        let missing = model()
        precondition(missing.summary == "缺少驱动 · DOT-31A7D2 · 86%" && !missing.canToggle && !missing.ready)
        precondition(missing.profile?.keys == ["Ctrl", "Opt", "V"] && missing.profile?.source == 0)
        precondition(TrayProfile(config(mode: 0))?.keys == [] && TrayProfile("bad") == nil)
        precondition(TrayProfile(config(key: 110, mods: 0))?.keys == ["F19"])
        precondition(TrayProfile(config(key: 0, mods: 64))?.keys == ["Right Option"])
        precondition(TrayProfile(config(key: 0, mods: 16))?.keys == ["Right Ctrl"])
        precondition(TrayProfile(config(key: 0, mods: 0)) == nil && TrayProfile(config(source: 3)) == nil)
        precondition(TrayProfile(config(key: 39, mods: 1))?.keys == ["Ctrl", "0"])
        sample["voice"] = ["audio": "ready", "stage": "idle"]
        precondition(model().canToggle && !model().enabled && !model().ready)
        sample["mtu"] = nil
        sample["voice"] = ["protocol":"V1", "capacity":false, "audio":"ready", "stage":"idle"]
        precondition(!model().canToggle)
        sample["voice"] = ["protocol":"V1", "capacity":true, "audio":"ready", "stage":"idle"]
        let paused = model()
        precondition(paused.canToggle && !paused.enabled && !paused.ready)
        sample["voice"] = ["protocol":"V1", "capacity":true, "audio":"ready", "stage":"idle", "error":"output"]
        let outputFailure = model()
        precondition(!outputFailure.canTalk && outputFailure.canToggle && outputFailure.prompt == "无法启动音频输出")
        sample["voice"] = ["protocol":"V1", "capacity":true, "audio":"ready", "stage":"idle", "error":"stream"]
        precondition(model(true).prompt == "Audio output stopped")
        sample["voice"] = ["protocol":"V1", "capacity":false, "audio":"ready", "stage":"idle", "error":"mtu"]
        precondition(!model().canToggle && model().prompt == "蓝牙数据包太小")
        sample["mtu"] = 247
        sample["voiceReady"] = true
        precondition(!model().canToggle && !model().ready)
        sample["voice"] = ["audio": "ready", "stage": "ready"]
        let ready = model()
        precondition(ready.ready && ready.enabled && ready.canToggle && ready.canEdit)
        sample["modeControl"] = true
        precondition(model().canEdit)
        sample["modeControl"] = false
        sample["modeStatus"] = "editing"
        precondition(!model().canEdit && model(true).modeHint == "Unsaved changes in the main window")
        sample["modeStatus"] = "saving"
        let saving = model()
        precondition(!saving.canEdit && !saving.canToggle && saving.modeSaving && saving.profile?.mode == 1)
        sample["modeControl"] = true
        sample["modeStatus"] = "busy"
        precondition(model().canEdit && model().profile?.mode == 1 && model().modeHint!.contains("重试"))
        sample["modeStatus"] = nil
        sample["modeControl"] = nil
        sample["stale"] = true
        precondition(!model().canEdit)
        sample["stale"] = false
        print("PASS tray mode guards, pending, retry, unsaved draft and stale device")
        func withCard(_ card: String, _ en: Bool = false) -> TrayState {
            var input = sample
            input["history"] = ["protocol":"H1","enabled":true,"card":card]
            return TrayState(input, english: en, blocked: false, now: now)
        }
        precondition(ready.historyStatus == "已关闭")
        for card in ["cable","off","unsupported","unknown"] {
            precondition(withCard(card).historyStatus == "保存到 Mac" && withCard(card,true).historyStatus == "On Mac")
        }
        for (card, cn, en) in [("checking","正在检查 SD 卡","Checking SD card"), ("ready","Mac 和 SD 卡","Mac and SD card"),
                                ("sending","正在写入 SD 卡","Writing to SD"), ("saved","SD 副本已校验","SD copy verified")] {
            precondition(withCard(card).historyStatus == cn && withCard(card,true).historyStatus == en)
        }
        for card in ["missing","readOnly","changed","full","failed","busy","interrupted"] {
            precondition(withCard(card).historyStatus == "Mac · SD 复制已停" && withCard(card,true).historyStatus == "Mac · SD stopped")
        }
        let sending = withCard("sending"), cardStopped = withCard("full", true)
        precondition(sending != withCard("ready") && sending != withCard("saved"))
        sample["history"] = ["enabled": true, "card": "sending"]
        precondition(model(true).historyStatus == "On Mac")
        sample["history"] = ["protocol":"H1","enabled":false,"card":"saved"]
        precondition(model(true).historyStatus == "Off")
        sample["history"] = nil
        print("PASS H1 history status, all C1 states, unknown, legacy, disabled and bilingual labels")
        let savedDesk = sample["desk"]
        sample["desk"] = ["config":config(),"shortcutRoute":"unavailable","keyboard":"USB","wired":false]
        let blockedShortcut = model()
        precondition(blockedShortcut.ready && !blockedShortcut.canTalk && blockedShortcut.canToggle)
        precondition(blockedShortcut.hint.contains("蓝牙键盘") && model(true).prompt == "Check the shortcut")
        sample["desk"] = ["config":config(mode:0),"shortcutRoute":"audioOnly"]
        precondition(model().canTalk && model(true).hint.contains("Audio only"))
        sample["desk"] = ["config":config(),"shortcutRoute":"BLE"]
        precondition(model().canTalk && model(true).hint == "Shortcut via Bluetooth")
        sample["desk"] = savedDesk
        print("PASS bridge readiness, shortcut availability and audio failure retry")
        precondition(!model(blocked: true).canToggle && !model(blocked: true).canEdit)
        sample["update"] = ["stage":"write","percent":42]
        let updating = TrayState(sample, english: false, blocked: false, readOnly: true, now: now)
        precondition(!updating.canToggle && !updating.canEdit && !updating.ready && updating.prompt == "写入备用分区 · 42%")
        sample["update"] = ["stage":"restart"]
        precondition(model(true).prompt == "Waiting for restart")
        sample["update"] = nil
        sample["voice"] = ["audio": "ready", "stage": "speaking"]
        let active = model()
        precondition(active.prompt == "正在收音" && active.active && !active.canEdit)
        sample["voice"] = ["audio": "ready", "stage": "draining"]
        precondition(model().prompt == "正在收尾")
        sample["voice"] = ["audio": "ready", "stage": "ready"]
        sample["desk"] = ["config": config(key: 44, mods: 15, source: 2), "sync": "ready", "revision": 7, "recording": 0]
        sample["history"] = ["enabled": true]
        let long = model(true)
        precondition(long.profile?.keys == ["Ctrl", "Shift", "Opt", "Cmd", "Space"] && long.history)
        sample["batteryAt"] = now - 47
        precondition(!model().summary.contains("%"))
        sample["phase"] = "searching"
        let offline = model()
        precondition(!offline.canEdit && !offline.canToggle && offline.profile == nil && !offline.summary.contains("DOT-"))
        print("PASS menu states, source, shortcut, battery age, bridge and update guards")
        guard args.count >= 3 else { return }
        let dir = URL(fileURLWithPath: args[2])
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        func save(_ name: String, _ state: TrayState) {
            let panel = VoiceTray(state: state, art: art, action: { _ in })
            capture(panel.clipShape(RoundedRectangle(cornerRadius: 18)), size: VoiceTray.size,
                    url: dir.appendingPathComponent(name + ".png"))
        }
        save("output-failure", outputFailure)
        save("card-sending", sending)
        save("card-stopped-en", cardStopped)
        save("shortcut", blockedShortcut)
        let preview = TrayState([
            "phase":"online", "name":"DOT-31A7D2", "battery":86, "batteryAt":now,
            "binding":"local", "verified":true, "voiceReady":true, "generation":9,
            "voice":["audio":"ready","stage":"ready"],
            "desk":["config":config(),"sync":"ready","revision":7,"recording":0]
        ], english: false, blocked: false, readOnly: true, now: now)
        precondition(preview.ready && !preview.canToggle && !preview.canEdit)
        save("saving", saving)
        save("preview", preview)
        save("stopped", stopped)
        save("stopped-en", stoppedEn)
        save("paused", paused)
        save("updating", updating)
        save("missing", missing); save("ready", ready); save("active", active)
        save("long", long); save("offline", offline)
        if args.count > 3 {
            let data = try Data(contentsOf: URL(fileURLWithPath: args[3]))
            let model = try JSONSerialization.jsonObject(with: data) as! [String: Any]
            save("observed", TrayState(model, english: false, blocked: false, now: model["sampleAt"] as! Double))
        }
        capture(Image(nsImage: art.statusImage), size: art.statusImage.size,
                url: dir.appendingPathComponent("badge.png"))
    }
}
