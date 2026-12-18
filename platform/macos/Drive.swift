import AppKit

// Credentials and local file URLs stay in native code. The WebView only
// receives a transfer count or a sanitized result from the device.
@_cdecl("fovea_drive_panel")
@MainActor public func drivePanel(_ action: Int32, _ english: Int32, _ label: UnsafePointer<CChar>,
                                  _ out: UnsafeMutablePointer<UInt8>, _ size: Int32) -> Int32 {
    guard NSApp.isActive, let owner = NSApp.keyWindow, owner.isVisible,
          !owner.isMiniaturized, NSApp.modalWindow == nil else { return 0 }
    let name = String(cString: label)
    func t(_ zh: String, _ en: String) -> String { english == 0 ? zh : en }
    func copy(_ value: String) -> Int32 {
        guard !value.isEmpty, value.utf8.count <= Int(size), owner.isVisible, !owner.isMiniaturized else { return 0 }
        for (i, b) in value.utf8.enumerated() { out[i] = b }
        return Int32(value.utf8.count)
    }
    if action == 10 {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.message = t("导入到 ADV 的 SD 卡", "Import to the ADV SD card") + "  /" + name
        panel.prompt = t("导入", "Import")
        guard panel.runModal() == .OK, let url = panel.url, url.isFileURL else { return 0 }
        return copy(url.path)
    }
    if action == 11 {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = name
        panel.message = t("请选择新文件名，已有文件会保留。", "Choose a new name. Existing files will be kept.")
        panel.prompt = t("导出", "Export")
        guard panel.runModal() == .OK, let url = panel.url, url.isFileURL else { return 0 }
        return copy(url.path)
    }
    let alert = NSAlert()
    var password: NSSecureTextField?
    let button: String
    switch action {
    case 1:
        alert.messageText = t("让 ADV 加入网络", "Connect ADV to Wi-Fi")
        alert.informativeText = name + "\n\n" + t("连接成功后密码保存在 ADV。更换网络后需重新开启自动下载。",
                                                   "ADV saves the password after connecting. Enable automatic downloads again if you change networks.")
        let field = NSSecureTextField(frame: NSRect(x: 0, y: 0, width: 304, height: 26))
        field.placeholderString = t("Wi-Fi 密码，8 至 63 个字符", "Wi-Fi password, 8 to 63 characters")
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        password = field
        button = t("连接并保存", "Connect and save")
    case 2:
        alert.messageText = t("忘记 ADV 上的网络？", "Forget Wi-Fi on ADV?")
        alert.informativeText = t("移除保存的网络、密码和更新源，同时关闭自动下载。", "Removes the network, password and update server. Automatic downloads will stop.")
        button = t("忘记网络", "Forget network")
    case 3:
        alert.messageText = t("从 SD 卡永久删除？", "Permanently delete from the SD card?")
        alert.informativeText = "/" + name + "\n\n" + t("无法撤销。仅能删除文件或空目录。", "Cannot be undone. Only files or empty folders can be deleted.")
        button = t("删除", "Delete")
    case 4:
        alert.messageText = t("允许 ADV 自动下载固件？", "Allow automatic firmware downloads?")
        alert.informativeText = "https://" + name + "\n\n" + t("设备空闲时会检查签名固件，下载到 SD 卡后等你在机身确认。", "While idle, ADV checks for signed firmware and downloads it to SD. Approve installation on the device.")
        button = t("允许下载", "Allow downloads")
    default: return 0
    }
    alert.addButton(withTitle: t("取消", "Cancel")).keyEquivalent = "\u{1b}"
    let confirm = alert.addButton(withTitle: button)
    if action == 1 { confirm.keyEquivalent = "\r" }
    if action == 3 || action == 2 { confirm.hasDestructiveAction = true }
    defer { password?.stringValue = "" }
    guard alert.runModal() == .alertSecondButtonReturn, NSApp.isActive, owner.isVisible else { return 0 }
    if let field = password { return copy(field.stringValue) }
    return 1
}
