import AppKit
import SwiftUI

// Opt-in WindowServer test. A transient status item, no App delegate, no
// services, user preferences, global events, Bluetooth or microphone access.
@MainActor private final class Click: NSObject {
    var open: (() -> Void)?
    @objc func press(_ button: NSStatusBarButton) { open?() }
}

@main struct SystemTrayTest {
    @MainActor static func main() {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) {
            do { try check(); exit(0) } catch {
                print("System tray test failed", error)
                exit(1)
            }
        }
        app.run()
    }
    @MainActor static func check() throws {
        let app = NSApplication.shared
        let ui = URL(fileURLWithPath: CommandLine.arguments[1])
        guard let art = TrayArt(ui: ui) else { throw Issue.resources }
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        var actions = [TrayAction]()
        let tray = TrayPopover(art: art) { action, _ in actions.append(action) }
        defer {
            tray.close()
            NSStatusBar.system.removeStatusItem(item)
        }
        guard let button = item.button else { throw Issue.button }
        button.image = art.statusImage
        button.imageScaling = .scaleNone
        button.toolTip = "Fovea ADV · Menu test"
        let click = Click()
        button.target = click
        button.action = #selector(Click.press(_:))
        button.setAccessibilityLabel("Fovea ADV · Menu test")
        button.sendAction(on: [.leftMouseUp, .rightMouseUp])
        let now = Date().timeIntervalSince1970
        let offline = TrayState(["phase": "searching"], english: false, blocked: false, now: now)
        func history(_ card: String) -> TrayState {
            TrayState(["phase": "online", "name": "DOT-TEST", "generation": 1, "verified": true,
                "battery": 86, "batteryAt": now, "binding": "local", "voiceReady": true,
                "history": ["protocol":"H1","enabled":true,"card":card],
                "voice": ["audio": "ready", "stage": "ready"]], english: true, blocked: false, now: now)
        }
        let ready = history("ready")
        func wait(_ seconds: TimeInterval) {
            let deadline = Date(timeIntervalSinceNow: seconds)
            while Date() < deadline {
                if let event = app.nextEvent(matching: .any, until: min(deadline, Date(timeIntervalSinceNow: 0.02)),
                                             inMode: .default, dequeue: true) {
                    app.sendEvent(event)
                }
                app.updateWindows()
            }
        }
        func panel() -> NSHostingController<VoiceTray>? {
            app.windows.filter { $0.isVisible }.compactMap {
                $0.contentViewController as? NSHostingController<VoiceTray>
            }.first
        }
        wait(1.2)
        guard item.isVisible, !button.bounds.isEmpty else { throw Issue.button }
        guard let anchor = button.window else { throw Issue.button }
        let initial = Set(app.windows.filter(\.isVisible).map(ObjectIdentifier.init))
        var expected: NSScreen?
        var fallback = false
        click.open = {
            fallback = anchor.frame.isEmpty
            let pointer = NSEvent.mouseLocation
            expected = fallback ? NSScreen.screens.first { $0.frame.contains(pointer) } : anchor.screen
            tray.toggle(from: button, state: offline)
        }
        button.performClick(nil)
        wait(0.22)
        guard let expected, button.window === anchor,
              let view = panel(), view.rootView.state == offline,
              let popup = view.view.window, popup.screen == expected,
              expected.frame.contains(popup.frame),
              view.view.bounds.size == VoiceTray.size else {
            for w in app.windows where w.isVisible {
                print("Visible test window", type(of: w), String(describing: w.contentViewController), w.frame.size)
            }
            throw Issue.open
        }
        let position = popup.frame
        if fallback {
            let top = min(expected.visibleFrame.maxY, expected.frame.maxY - NSStatusBar.system.thickness)
            guard abs(position.maxY - top) <= 12 else { throw Issue.placement }
        }
        tray.refresh(ready)
        wait(0.12)
        guard panel() === view, view.rootView.state == ready, popup.frame == position else { throw Issue.refresh }
        let foreground = NSWorkspace.shared.frontmostApplication?.processIdentifier
        for mode in [0, 1] {
            var data = Data([1, UInt8(1 - mode), 12, 0, 7, 0, 0, 0, 0, 0, 0, 210, 25, 5, 0, 210])
            data.append(Data(repeating: 255, count: 448))
            let state = TrayState(["phase":"online", "binding":"local", "verified":true, "generation":1,
                "voice":["audio":"ready","stage":"ready"], "modeControl":true,
                "desk":["config":data.base64EncodedString(),"sync":"ready","recording":0,"revision":7]],
                english:false, blocked:false)
            tray.refresh(state)
            guard view.rootView.state.canEdit else {throw Issue.refresh}
            view.rootView.action(.profile(mode))
            wait(0.08)
            guard actions.last == .profile(mode), panel() === view, popup.frame == position,
                  NSWorkspace.shared.frontmostApplication?.processIdentifier == foreground else { throw Issue.refresh }
        }
        print("PASS both native voice actions keep the same popover and foreground application")
        for (card, label) in [("sending","Writing to SD"),("saved","SD copy verified"),("full","Mac · SD stopped"),("cable","On Mac")] {
            tray.refresh(history(card))
            wait(0.08)
            guard panel() === view, view.rootView.state.historyStatus == label,
                  popup.frame == position, button.window === anchor else { throw Issue.refresh }
        }
        print("PASS SD-only changes refresh the open panel in place without a main window")
        click.open = { tray.toggle(from: button, state: ready) }
        button.performClick(nil)
        wait(0.1)
        guard panel() == nil, button.window === anchor,
              app.windows.allSatisfy({ !$0.isVisible || initial.contains(ObjectIdentifier($0)) }) else {
            throw Issue.close
        }
        if fallback {
            print("PASS zero-height status host: original button, clicked display, below menu bar, anchor removed")
        } else {
            print("PASS system menu anchor")
        }
        print("PASS NSStatusBarButton and NSPopover", VoiceTray.size, "state and language refresh, stable frame, second click closes")
        // Move only this test's disposable button. Never move the pointer or
        // post input to the session. Use real display coordinates and popovers.
        guard CommandLine.arguments.contains("--displays") else { return }
        let size = button.bounds.size
        button.removeFromSuperview()
        var checked = 0
        for screen in NSScreen.screens {
            let visible = screen.visibleFrame
            let rect = NSRect(x: visible.maxX - size.width - 36, y: visible.maxY - size.height,
                              width: size.width, height: size.height)
            let holder = NSPanel(contentRect: rect, styleMask: [.borderless, .nonactivatingPanel],
                                 backing: .buffered, defer: false)
            holder.isReleasedWhenClosed = false
            holder.ignoresMouseEvents = true
            holder.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
            holder.level = .floating
            holder.contentView?.addSubview(button)
            button.frame = NSRect(origin: .zero, size: size)
            holder.orderFrontRegardless()
            defer { button.removeFromSuperview(); holder.orderOut(nil) }
            wait(0.1)
            guard button.window === holder, holder.screen == screen, holder.occlusionState.contains(.visible),
                  TrayPlacement.fallback(for: button) == nil else { throw Issue.placement }
            button.performClick(nil)
            wait(0.18)
            guard let test = panel(), test.rootView.state == ready,
                  let window = test.view.window, window.screen == screen,
                  window.occlusionState.contains(.visible), screen.frame.contains(window.frame)
            else { throw Issue.placement }
            let original = window.frame
            tray.refresh(offline)
            wait(0.08)
            guard test.rootView.state == offline, window.frame == original else { throw Issue.refresh }
            button.performClick(nil)
            wait(0.08)
            guard panel() == nil else { throw Issue.close }
            checked += 1
        }
        guard checked > 0 else { throw Issue.placement }
        print("PASS visible AppKit popovers on \(checked) displays using temporary anchors, stable refresh and close")
    }
    enum Issue: Error { case resources, button, open, placement, refresh, close }
}
