import AppKit
import SwiftUI

// Tauri owns NSApplication and its delegate. This extension only owns its item.
// All entry points are called on the AppKit thread. Strings are borrowed for
// one call and never retained. The callback carries enum values, not JS.
public typealias SelectPage = @convention(c) (Int32, Int32, Int64, Int64) -> Void

@MainActor
private final class TrayHost: NSObject {
    let art: TrayArt
    let select: SelectPage
    var item: NSStatusItem?
    var state = TrayState(["phase":"stopped"], english: false, blocked: false, readOnly: true, serviceSettings: true)
    lazy var panel = TrayPopover(art: art) { [weak self] action, state in
        self?.navigate(action, state)
    }

    init(art: TrayArt, select: @escaping SelectPage) {
        self.art = art
        self.select = select
    }

    func setVisible(_ visible: Bool) {
        if !visible {
            panel.close()
            if let item { NSStatusBar.system.removeStatusItem(item) }
            item = nil
        } else if item == nil {
            let status = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
            status.button?.image = art.statusImage
            status.button?.imageScaling = .scaleNone
            status.button?.setAccessibilityLabel("Fovea ADV")
            status.button?.setAccessibilityValue(state.summary)
            status.button?.toolTip = "Fovea ADV · " + state.summary
            status.button?.target = self
            status.button?.action = #selector(clicked(_:))
            status.button?.sendAction(on: [.leftMouseUp, .rightMouseUp])
            item = status
        }
    }

    @objc func clicked(_ sender: NSStatusBarButton) {
        let event = NSApp.currentEvent
        guard event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true else {
            panel.toggle(from: sender, state: state)
            return
        }
        panel.close()
        let menu = NSMenu()
        let open = menu.addItem(withTitle: state.english ? "Open preview" : "打开预览",
                                action: #selector(openWindow), keyEquivalent: "")
        open.target = self
        menu.addItem(.separator())
        menu.addItem(withTitle: state.english ? "Quit preview" : "退出预览",
                     action: #selector(NSApplication.terminate(_:)), keyEquivalent: "")
        TrayPlacement.show(menu, from: sender)
    }

    @objc func openWindow() { navigate(.home, state) }

    func navigate(_ action: TrayAction, _ previous: TrayState) {
        let page: Int32, mode: Int32
        switch action {
        case .home: (page, mode) = (0,-1)
        case .settings: (page, mode) = (1,-1)
        case .voice: (page, mode) = (2,-1)
        case .shortcut: (page, mode) = (3,-1)
        case .history: (page, mode) = (4,-1)
        case let .profile(value):
            guard previous.canEdit, state.canEdit, previous.generation == state.generation,
                  previous.revision == state.revision, previous.profile == state.profile,
                  value == 0 || value == 1, value != state.profile?.mode else { return }
            (page, mode) = (5,Int32(value))
        case let .bridge(enable):
            guard previous.canToggle, previous.enabled != enable else {return}
            (page, mode) = (6,enable ? 1 : 0)
        }
        select(page, mode, Int64(previous.generation ?? -1), Int64(previous.revision ?? -1))
    }
}

@MainActor private var host: TrayHost?

@_cdecl("fovea_mac_setup")
@MainActor public func setup(_ callback: @escaping SelectPage, _ visible: Int32) -> Int32 {
    guard let ui = Bundle.main.resourceURL?.appendingPathComponent("ui"),
          let art = TrayArt(ui: ui) else { return 0 }
    host = TrayHost(art: art, select: callback)
    host?.setVisible(visible != 0)
    return 1
}

@_cdecl("fovea_mac_visible")
@MainActor public func setVisible(_ visible: Int32) { host?.setVisible(visible != 0) }

@_cdecl("fovea_mac_update")
@MainActor public func update(_ bytes: UnsafePointer<UInt8>, _ length: Int, _ en: Int32) -> Int32 {
    guard let host, length > 0, length <= 65536,
          let model = try? JSONSerialization.jsonObject(with: Data(bytes: bytes, count: length)) as? [String: Any]
    else { return -1 }
    reconcileUpdates(model, en != 0)
    let state = TrayState(model, english: en != 0, blocked: false,
                          readOnly: model["bridgeControl"] as? Bool != true, serviceSettings: true)
    if state.summary != host.state.summary {
        host.item?.button?.setAccessibilityValue(state.summary)
        host.item?.button?.toolTip = "Fovea ADV · " + state.summary
    }
    host.state = state
    host.panel.refresh(state)
    // For integration tests, exercise the same native state as the actual panel.
    return (state.ready ? 1 : 0) | (state.profile != nil ? 2 : 0) | (state.canToggle ? 4 : 0)
}

@_cdecl("fovea_mac_bluetooth")
@MainActor public func bluetooth() {
    if let url = URL(string: "x-apple.systempreferences:com.apple.BluetoothSettings") {
        NSWorkspace.shared.open(url)
    }
}

@_cdecl("fovea_mac_project")
@MainActor public func openProject(_ destination: Int32) {
    guard NSApp.isActive, NSApp.keyWindow?.isVisible == true else { return }
    let routes = ["fovea-adv-mac", "fovea-adv-firmware", "fovea-adv-mac/blob/codex/main/outputs/ADV-Theme-Credits.md"]
    guard routes.indices.contains(Int(destination)),
          let url = URL(string: "https://github.com/jackerjay/" + routes[Int(destination)]) else { return }
    NSWorkspace.shared.open(url)
}

// The audio driver's external destination is fixed here. The WebView cannot supply a
// driver, command, URL, device name or list of aggregate members.
@_cdecl("fovea_audio_prompt")
@MainActor public func audioPrompt(_ kind: Int32, _ english: Int32) -> Int32 {
    guard NSApp.isActive, let owner = NSApp.keyWindow, owner.isVisible, !owner.isMiniaturized,
          NSApp.modalWindow == nil else { return 0 }
    if kind == -2 {
        guard let url = URL(string: "https://existential.audio/blackhole/") else { return 0 }
        return NSWorkspace.shared.open(url) ? 1 : 0
    }
    guard kind == -3 else { return 0 }
    let alert = NSAlert()
    alert.messageText = english != 0 ? "Create ADV 2ch?" : "创建 ADV 2ch？"
    alert.informativeText = english != 0
        ? "BlackHole 2ch will be the only member. Your other microphones and system defaults will stay unchanged."
        : "只将 BlackHole 2ch 加入聚集设备。保留现有麦克风和系统默认输入、输出。"
    alert.addButton(withTitle: english != 0 ? "Cancel" : "取消").keyEquivalent = "\r"
    alert.addButton(withTitle: english != 0 ? "Create" : "创建")
    guard alert.runModal() == .alertSecondButtonReturn, NSApp.isActive, owner.isKeyWindow,
          owner.isVisible, !owner.isMiniaturized else { return 0 }
    return 1
}

// The only clipboard write is text fetched by the host from a validated row ID.
@_cdecl("fovea_history_action")
@MainActor public func historyAction(_ kind: Int32, _ bytes: UnsafePointer<UInt8>, _ size: Int, _ english: Int32) -> Int32 {
    guard NSApp.isActive, let owner = NSApp.keyWindow, owner.isVisible, !owner.isMiniaturized,
          NSApp.modalWindow == nil, (1...65536).contains(size),
          let value = String(bytes: UnsafeBufferPointer(start: bytes, count: size), encoding: .utf8)
    else { return 0 }
    func t(_ zh: String, _ en: String) -> String { english != 0 ? en : zh }
    let alert = NSAlert()
    let action: String
    switch kind {
    case 1:
        let languages = ["zh_CN":"简体中文", "zh_TW":"繁體中文", "en_US":"English (US)", "en_GB":"English (UK)"]
        guard let name = languages[value] else { return 0 }
        alert.messageText = t("用\(name)在 Mac 上保存听写记录？", "Save history on this Mac in \(name)?")
        alert.informativeText = t(
            "仅转写已匹配 ADV 的语音，保留最终文字、时间、时长、设备和模式。音频只在内存处理。文字可能与 Typeless 不同。关闭窗口后仍会记录，直到你关闭记录或重启设备服务。",
            "Your Mac transcribes the paired ADV and saves text, time, duration, device and mode. Audio stays in memory. Text may differ from Typeless. Closing the window keeps history on until you switch it off or restart the service.")
        action = t("开启记录", "Enable history")
    case 2:
        alert.messageText = t("删除这条听写记录？", "Delete this dictation?")
        alert.informativeText = t("仅删除这台 Mac 上的记录，无法撤销。SD 卡上的副本会保留。", "This permanently removes the Mac entry. Any SD card copy stays on the card.")
        action = t("删除", "Delete")
    case 3:
        guard let count = UInt64(value), count > 0 else { return 0 }
        alert.messageText = t("清空这台 Mac 上的 \(count) 条记录？", "Clear all \(count) entries on this Mac?")
        alert.informativeText = t("将丢弃正在转写的内容并停止复制。SD 卡上的已有副本会保留。此操作无法撤销。", "Pending transcriptions will be discarded and copying will stop. Existing SD card copies are kept. This cannot be undone.")
        action = t("清空", "Clear all")
    case 4:
        NSPasteboard.general.clearContents()
        return NSPasteboard.general.setString(value, forType: .string) ? 1 : 0
    case 5:
        guard value.range(of: "^DOT-[0-9A-Fa-f]{6}$", options: .regularExpression) != nil else { return 0 }
        alert.messageText = t("将新听写复制到 \(value) 的 SD 卡？", "Copy new dictations to the SD card in \(value)?")
        alert.informativeText = t(
            "ADV 将检查卡片能否写入，再把新听写的最终文字以未加密的 TXT 文件保存到 FOVEA 文件夹。持卡人可阅读。不会复制旧记录或录音。关闭窗口后仍会复制。断开 USB、换卡或停止记录后需重新开启。删除 Mac 记录会保留卡上副本。",
            "ADV will test the card and save new transcripts as unencrypted TXT files in FOVEA. Anyone with the card can read them. No past entries or audio are copied. Copying continues with the window closed. Enable it again after a USB disconnect, card change or stopping history. Deleting Mac entries keeps the copies.")
        action = t("检查并开启", "Check and enable")
    default: return 0
    }
    alert.addButton(withTitle: t("取消", "Cancel")).keyEquivalent = "\r"
    alert.addButton(withTitle: action)
    guard alert.runModal() == .alertSecondButtonReturn, NSApp.isActive, owner.isKeyWindow,
          owner.isVisible, !owner.isMiniaturized else { return 0 }
    return 1
}

@_cdecl("fovea_codex_prompt")
@MainActor public func codexPrompt(_ kind: Int32, _ bytes: UnsafePointer<UInt8>, _ size: Int, _ english: Int32) -> Int32 {
    guard NSApp.isActive, let owner = NSApp.keyWindow, owner.isVisible, !owner.isMiniaturized,
          NSApp.modalWindow == nil, (1...4096).contains(size),
          let path = String(bytes: UnsafeBufferPointer(start: bytes, count: size), encoding: .utf8)
    else { return 0 }
    func t(_ zh: String, _ en: String) -> String { english != 0 ? en : zh }
    let alert = NSAlert()
    let action: String
    switch kind {
    case 1:
        alert.messageText = t("接入 Codex？", "Connect Codex?")
        action = t("接入", "Connect")
    case 2:
        alert.messageText = t("移除 Fovea ADV 的 Codex 接入？", "Disconnect Fovea ADV from Codex?")
        action = t("移除", "Disconnect")
    case 3:
        alert.messageText = t("将 Codex 接入从 Python 迁移至预览版？", "Switch the Python integration to this preview?")
        action = t("迁移", "Switch")
    default: return 0
    }
    let impact = kind == 2 ? t("移除六个 Fovea ADV 事件，停止接收新动态。", "Remove all six Fovea ADV events and stop receiving new activity.") :
        t("六类事件将调用本应用内的 FoveaService。默认只发送状态和工具类别。请回到 Codex 审核新 Hook。",
          "Six events will call FoveaService in this app. By default only status and tool categories are sent. Review the new hooks in Codex.")
    alert.informativeText = impact + "\n\n" + t("已有配置会备份到同目录下的 .fovea-adv-backups。保留其他 Hook。", "The existing file will be backed up under .fovea-adv-backups in the same directory. Other hooks are preserved.") + "\n" + path
    alert.addButton(withTitle: t("取消", "Cancel")).keyEquivalent = "\r"
    alert.addButton(withTitle: action)
    guard alert.runModal() == .alertSecondButtonReturn, NSApp.isActive, owner.isKeyWindow,
          owner.isVisible, !owner.isMiniaturized else { return 0 }
    return 1
}

@_cdecl("fovea_excerpt_prompt")
@MainActor public func excerptPrompt(_ english: Int32) -> Int32 {
    guard NSApp.isActive, let owner = NSApp.keyWindow, owner.isVisible, !owner.isMiniaturized,
          NSApp.modalWindow == nil else { return 0 }
    let alert = NSAlert()
    alert.messageText = english != 0 ? "Show Codex reply excerpts?" : "显示 Codex 回复摘录？"
    alert.informativeText = english != 0
        ? "The start of future final replies may appear on this Mac and the connected ADV. Up to 64 characters or 83 bytes. Excerpts may contain private information. They are kept in memory and cleared on disconnect or when you turn this off."
        : "今后完成的回复开头会显示在这台 Mac 和当前 ADV 上，最多 64 个字符或 83 字节，可能包含隐私信息。摘录仅存于内存，断线或关闭时清除。"
    alert.addButton(withTitle: english != 0 ? "Cancel" : "取消").keyEquivalent = "\r"
    alert.addButton(withTitle: english != 0 ? "Show excerpts" : "开启摘录")
    guard alert.runModal() == .alertSecondButtonReturn, NSApp.isActive, owner.isKeyWindow,
          owner.isVisible, !owner.isMiniaturized else { return 0 }
    return 1
}
