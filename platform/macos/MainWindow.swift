import AppKit

// Use points, not backing pixels. Keep a small margin unless it would squeeze
// the compact layout. A smaller display still takes precedence over that layout.
func fittedWindowSize(preferred: NSSize, visible: NSSize) -> NSSize {
    func fit(_ ideal: CGFloat, _ available: CGFloat, _ compact: CGFloat) -> CGFloat {
        min(ideal, floor(available), max(compact, floor(available) - 32))
    }
    return NSSize(width: fit(preferred.width, visible.width, 940),
                  height: fit(preferred.height, visible.height, 640))
}

@MainActor
private final class MainWindow: NSObject {
    weak var window: NSWindow?
    let preferred: NSSize

    init(_ window: NSWindow, preferred: NSSize) {
        self.window = window
        self.preferred = preferred
        super.init()
        window.collectionBehavior.subtract([.fullScreenPrimary, .fullScreenAuxiliary, .fullScreenAllowsTiling])
        window.collectionBehavior.formUnion([.fullScreenNone, .fullScreenDisallowsTiling])
        window.standardWindowButton(.zoomButton)?.isEnabled = false
        fit()
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(fit), name: NSWindow.didChangeScreenNotification, object: window)
        center.addObserver(self, selector: #selector(fit), name: NSApplication.didChangeScreenParametersNotification, object: nil)
        center.addObserver(self, selector: #selector(menuChanged(_:)), name: NSMenu.didAddItemNotification, object: nil)
        scheduleMenuUpdate()
    }

    // AppKit inserts extra commands after Tauri installs a menu. Keep native
    // targets and shortcuts, and leave the contents of system submenus alone.
    var english = false
    private var pending = false
    @objc private func menuChanged(_ notification: Notification) {
        guard let menu = notification.object as? NSMenu, menu.supermenu === NSApp.mainMenu else { return }
        scheduleMenuUpdate()
    }

    func scheduleMenuUpdate() {
        guard !pending else { return }
        pending = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.pending = false
            let labels = [
                ("全部关闭", "Close All"), ("全部最小化", "Minimize All"),
                ("退出并保留窗口", "Quit and Keep Windows"), ("退出并关闭所有窗口", "Quit and Close All Windows"),
                ("自动填充", "AutoFill"), ("开始听写…", "Start Dictation…"), ("表情与符号", "Emoji & Symbols")
            ]
            for group in NSApp.mainMenu?.items ?? [] {
                for item in group.submenu?.items ?? [] {
                    if item.action == #selector(NSWindow.toggleFullScreen(_:)) {
                        item.isHidden = true
                        item.keyEquivalent = ""
                    } else if let pair = labels.first(where: { item.title == $0.0 || item.title == $0.1 }) {
                        item.title = self.english ? pair.1 : pair.0
                    }
                }
            }
        }
    }

    @objc private func fit() {
        guard let window, let screen = window.screen ?? NSScreen.main else { return }
        let area = screen.visibleFrame
        let size = fittedWindowSize(preferred: preferred, visible: area.size)
        let old = window.frame
        if window.minSize != size || window.maxSize != size {
            window.minSize = .zero
            window.maxSize = size
            window.minSize = size
        }
        guard old.size != size else { return }
        // Preserve the user's position on a display change. Never snap the
        // window to the centre during an ordinary title-bar drag.
        let x = min(max(area.minX, old.midX - size.width / 2), area.maxX - size.width)
        let y = min(max(area.minY, old.midY - size.height / 2), area.maxY - size.height)
        window.setFrame(NSRect(origin: NSPoint(x: x.rounded(), y: y.rounded()), size: size), display: true)
    }
}

@MainActor private var mainWindow: MainWindow?

@_cdecl("fovea_menu_language")
@MainActor public func menuLanguage(_ english: Int32) {
    mainWindow?.english = english != 0
    mainWindow?.scheduleMenuUpdate()
}

@_cdecl("fovea_window_attach")
@MainActor public func attachWindow(_ raw: UnsafeMutableRawPointer, _ width: Double, _ height: Double) {
    let window = Unmanaged<NSWindow>.fromOpaque(raw).takeUnretainedValue()
    mainWindow = MainWindow(window, preferred: NSSize(width: width, height: height))
}
