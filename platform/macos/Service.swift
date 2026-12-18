import AppKit

@_cdecl("fovea_service_prompt")
@MainActor public func confirmService(_ action: Int32, _ english: Int32) -> Int32 {
    guard NSApp.isActive, let owner = NSApp.keyWindow, owner.isVisible,
          !owner.isMiniaturized, NSApp.modalWindow == nil else { return 0 }
    func t(_ zh: String, _ en: String) -> String { english == 0 ? zh : en }
    let alert = NSAlert()
    let button: String
    let connection = t("服务将通过蓝牙和 USB 连接已配对的 ADV。首次启动可能需要蓝牙授权。语音桥和听写记录默认关闭。",
                       "The service will connect to your paired ADV over Bluetooth and USB. macOS may ask for Bluetooth access. The voice bridge and dictation history start off.")
    switch action {
    case 1:
        alert.messageText = t("随应用启动设备服务？", "Start the device service with this app?")
        alert.informativeText = connection + "\n\n" + t("关窗后保持连接。退出应用时，服务会等当前操作结束后停止。",
                                                    "Closing the window keeps the connection. When you quit, the service stops after current work finishes.")
        button = t("启动服务", "Start service")
    case 2:
        alert.messageText = t("独立运行设备服务？", "Run the device service independently?")
        alert.informativeText = connection + "\n\n" + t("退出应用后仍会运行。重新打开此应用，在偏好设置中可停止服务。不会加入登录项。",
                                                    "It stays active after you quit. Reopen this app to stop it in Settings. No login item will be added.")
        button = t("独立运行", "Run independently")
    case 3, 4:
        alert.messageText = action == 4 ? t("停止独立服务？", "Stop the standalone service?") : t("停止设备服务？", "Stop the device service?")
        alert.informativeText = t("语音桥、画面回传和设备管理将断开。ADV 键盘可继续使用，配对、键位和已有记录会保留。",
                                  "This disconnects the voice bridge, live preview and device controls. The ADV keyboard will still work. Pairing, keymaps and saved history are kept.")
        button = t("停止服务", "Stop service")
    default: return 0
    }
    alert.addButton(withTitle: t("取消", "Cancel")).keyEquivalent = "\r"
    alert.addButton(withTitle: button)
    guard alert.runModal() == .alertSecondButtonReturn, NSApp.isActive,
          owner.isKeyWindow, owner.isVisible, !owner.isMiniaturized else { return 0 }
    return 1
}
