// Appended to the disposable tray extension only. Exercise its own status
// item, popover and Swift-to-Rust callback without global input or AX access.
@_cdecl("fovea_test_tray")
@MainActor public func testTray(_ home: Int32, _ generation: Int64, _ revision: Int64) {
    guard let host, let button = host.item?.button, button.window != nil else {
        print("FAIL missing test status item")
        exit(2)
    }
    button.performClick(nil)
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.20) {
        let panels = NSApp.windows.filter(\.isVisible).compactMap {
            $0.contentViewController as? NSHostingController<VoiceTray>
        }
        guard panels.count == 1, let panel = panels.first,
              panel.view.bounds.size == VoiceTray.size, panel.rootView.state == host.state
        else {
            print("FAIL closed-window tray did not open with the current state")
            exit(2)
        }
        let live = ProcessInfo.processInfo.environment["ADV_OBSERVER_HOME"] != nil
        if live {
            guard generation > 0, revision >= 0, host.state.generation == Int(generation),
                  host.state.revision == Int(revision), host.state.readOnly, !host.state.canToggle else {
                print("FAIL live tray session, revision or read-only state")
                exit(2)
            }
        } else {
            guard host.state.historyStatus == (host.state.english ? "Writing to SD" : "正在写入 SD 卡") else {
                print("FAIL closed-window tray did not receive the new card state")
                exit(2)
            }
            print("PASS test status item opened with the new card state while the main window was closed")
        }
        panel.rootView.action(home == 1 ? .home : .settings)
        guard panel.view.window?.isVisible != true else {
            print("FAIL tray did not dismiss after navigation")
            exit(2)
        }
        if live { print(home == 1 ? "PASS live tray home" : "PASS live tray settings") }
    }
}
