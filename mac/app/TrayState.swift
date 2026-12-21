import Foundation

// Config v1 (Desk.hpp). The tray shows confirmed values, never an editor draft.
struct TrayProfile: Equatable {
    let mode: Int
    let source: Int
    let keys: [String]

    init?(_ encoded: String?) {
        guard let encoded, let bytes = Data(base64Encoded: encoded),
              bytes.count == 464, bytes[0] == 1, bytes[1] < 2 else { return nil }
        mode = Int(bytes[1])
        let offset = 8 + 4 * mode
        source = Int(bytes[offset + 2])
        guard source <= 2, bytes[offset + 3] == 0xd2 else { return nil }
        let key = Int(bytes[offset]), mods = Int(bytes[offset + 1])
        switch (key, mods) {
        case (0, 0) where mode == 0: keys = []
        case (0, 16): keys = ["Right Ctrl"]
        case (0, 64): keys = ["Right Option"]
        case (104...115, 0): keys = ["F\(key - 91)"]
        default:
            guard mods <= 15, mods & 13 != 0, (4...39).contains(key) || key == 44 else { return nil }
            let letters = Array("ABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890")
            let names = ["Ctrl", "Shift", "Opt", "Cmd"]
            keys = names.indices.filter { mods & (1 << $0) != 0 }.map { names[$0] }
                + [key == 44 ? "Space" : String(letters[key - 4])]
        }
    }

    var trigger: String { ["G0", "Fn + Space", "G0 / Fn + Space"][source] }
}

struct TrayState: Equatable {
    let readOnly: Bool
    let showServiceSettings: Bool
    let english: Bool
    let summary: String
    let bridge: String
    let enabled: Bool
    let canToggle: Bool
    let audioReady: Bool
    let history: Bool
    let historyStatus: String
    let profile: TrayProfile?
    let canEdit: Bool
    let modeSaving: Bool
    let modeHint: String?
    let ready: Bool
    let canTalk: Bool
    let updating: Bool
    let active: Bool
    let prompt: String
    let hint: String
    let generation: Int?
    let revision: Int?

    init(_ snapshot: [String: Any], english: Bool, blocked: Bool, readOnly: Bool = false,
         serviceSettings: Bool = false, now: TimeInterval = Date().timeIntervalSince1970) {
        func t(_ cn: String, _ en: String) -> String { english ? en : cn }
        self.readOnly = readOnly
        self.english = english
        let online = snapshot["phase"] as? String == "online"
        let local = online && snapshot["binding"] as? String == "local"
        let voice = snapshot["voice"] as? [String: Any] ?? [:]
        let desk = snapshot["desk"] as? [String: Any] ?? [:]
        let update = snapshot["update"] as? [String: Any]
        let phase = update?["stage"] as? String ?? ""
        updating = ["confirm","write","verify","restart"].contains(phase)
        let modeStatus = snapshot["modeStatus"] as? String
        modeSaving = modeStatus == "saving" || desk["sync"] as? String == "saving"
        switch modeStatus {
        case "editing": modeHint = t("主窗口有未保存的更改", "Unsaved changes in the main window")
        case "saving": modeHint = t("正在保存并核对语音模式…", "Saving and verifying voice mode…")
        case "busy": modeHint = t("设备正忙，请松开按键后重试", "Release the keys and try again")
        case "storage": modeHint = t("ADV 保存失败，请重试", "ADV could not save. Try again.")
        case "mtu": modeHint = t("蓝牙连接受限，请用 USB 重试", "Bluetooth packet too small. Try USB.")
        case "unknown", "conflict", "mismatch": modeHint = t("模式未确认，请重新读取设备", "Mode unconfirmed. Refresh the device.")
        case nil: modeHint = nil
        default: modeHint = t("未能切换模式，请检查连接", "Could not switch mode. Check connection.")
        }
        showServiceSettings = serviceSettings && snapshot["phase"] as? String == "stopped" && !blocked && !updating
        let blocked = blocked || updating
        let stage = voice["stage"] as? String ?? "idle"
        let audio = voice["audio"] as? String ?? ""
        let owns = local && ["ready", "speaking", "draining"].contains(stage)
        let other = online && snapshot["voiceReady"] as? Bool == true && !owns && stage != "pausing" && stage != "starting"
        generation = snapshot["generation"] as? Int
        revision = desk["revision"] as? Int
        audioReady = audio == "ready"
        let log = snapshot["history"] as? [String: Any]
        history = log?["enabled"] as? Bool == true
        // Only H1 reports a card grant. A Mac history preference alone says
        // nothing about copies on cards used in an earlier session.
        if !history {
            historyStatus = t("已关闭", "Off")
        } else {
            let card = log?["protocol"] as? String == "H1" ? log?["card"] as? String : nil
            switch card {
            case "checking": historyStatus = t("正在检查 SD 卡", "Checking SD card")
            case "ready": historyStatus = t("Mac 和 SD 卡", "Mac and SD card")
            case "sending": historyStatus = t("正在写入 SD 卡", "Writing to SD")
            case "saved": historyStatus = t("SD 副本已校验", "SD copy verified")
            case "missing", "readOnly", "changed", "full", "failed", "busy", "interrupted":
                historyStatus = t("Mac · SD 复制已停", "Mac · SD stopped")
            default: historyStatus = t("保存到 Mac", "On Mac")
            }
        }
        enabled = owns || stage == "reconnecting" || local && ["starting", "pausing"].contains(stage)
        let capable = voice["protocol"] as? String == "V1"
            ? voice["capacity"] as? Bool == true : (snapshot["mtu"] as? Int ?? 0) >= 99
        canToggle = !readOnly && !blocked && !modeSaving && !other && generation != nil && audioReady &&
            (owns || stage == "reconnecting" || (local && capable &&
             ["idle", "paired", "paused", "error"].contains(stage)))
        active = local && ["speaking", "draining", "pausing"].contains(stage)
        ready = !updating && local && audioReady && owns && snapshot["voiceReady"] as? Bool == true
        let route = desk["shortcutRoute"] as? String
        let routePending = route == "unavailable" || route == "checking"
        canTalk = ready && !routePending
        let failure = voice["protocol"] as? String == "V1" && audioReady && !enabled
            ? voice["error"] as? String : nil
        profile = local && snapshot["verified"] as? Bool == true ? TrayProfile(desk["config"] as? String) : nil
        let modeControl = snapshot["modeControl"] as? Bool ?? (!serviceSettings && !readOnly)
        canEdit = modeControl && !modeSaving && profile != nil && generation != nil && revision != nil &&
            !blocked && !active && snapshot["stale"] as? Bool != true &&
            desk["wifiBusy"] as? Bool != true && desk["privateScreen"] as? Bool != true &&
            ["ready", "idle", "paused"].contains(stage) &&
            ["ready", "saved", "busy", "storage", "mtu", "invalid"].contains(desk["sync"] as? String ?? "") &&
            desk["recording"] as? Int == 0

        let status: String
        if updating { status = t("正在更新固件", "Updating firmware") }
        else if !online {
            switch snapshot["phase"] as? String {
            case "authorizing": status = t("等待蓝牙授权", "Bluetooth permission pending")
            case "denied": status = t("没有蓝牙权限", "Bluetooth access denied")
            case "stopped": status = t("服务已停止", "Service stopped")
            default: status = t("等待设备连接", "Waiting for device")
            }
        } else if audio == "missingDriver" { status = t("缺少驱动", "Driver missing") }
        else if !audioReady { status = t("待设置麦克风", "Set up microphone") }
        else if !local { status = t("语音未匹配", "Not paired") }
        else if other { status = t("其他语音桥已连接", "Other bridge connected") }
        else if stage == "speaking" { status = t("正在收音", "Listening") }
        else if stage == "draining" { status = t("正在收尾", "Finishing") }
        else if ready && routePending { status = t("激活键未就绪", "Shortcut not ready") }
        else if failure == "output" || failure == "stream" { status = t("音频输出不可用", "Audio output unavailable") }
        else if ready { status = t("语音就绪", "Voice ready") }
        else { status = t("语音未就绪", "Voice not ready") }
        var parts = [status, online ? (snapshot["name"] as? String ?? "Fovea ADV") : "Fovea ADV"]
        if online, let battery = snapshot["battery"] as? Int, (0...100).contains(battery),
           snapshot["stale"] as? Bool != true, let stamp = snapshot["batteryAt"] as? Double,
           now - stamp <= 45 { parts.append("\(battery)%") }
        summary = parts.joined(separator: " · ")
        if updating { bridge = t("更新中", "Updating") }
        else if other { bridge = t("其他服务占用", "In use") }
        else if !online { bridge = t("未连接", "Offline") }
        else if !audioReady { bridge = t("未启动", "Off") }
        else if !local { bridge = t("待匹配", "Pairing needed") }
        else { bridge = ready ? t("已就绪", "Ready") : t("未就绪", "Not ready") }

        let trigger = profile?.trigger ?? t("语音键", "voice key")
        if updating {
            switch phase {
            case "confirm":
                prompt = t("等待机身确认","Waiting for ADV")
                hint = t("按 Enter 确认，按 Esc 取消","Press Enter to confirm or Esc to cancel")
            case "restart":
                prompt = t("等待重启","Waiting for restart")
                hint = t("正在核对版本和键位配置","Checking version and keymap")
            default:
                let value = (update?["percent"] as? Int).flatMap { (0...100).contains($0) ? " · \($0)%" : nil } ?? ""
                prompt = (phase == "write" ? t("写入备用分区","Writing inactive slot") : t("读回校验","Verifying flash")) + value
                hint = t("保持供电和 USB 连接","Keep USB and power connected")
            }
        } else if showServiceSettings {
            prompt = t("设置设备服务", "Set up device service")
            hint = t("在偏好设置中选择运行方式并启动", "Choose how to run the service in Settings")
        } else if stage == "speaking" && ready {
            prompt = t("正在收音", "Listening")
            hint = t("松开 \(trigger) 结束", "Release \(trigger) to finish")
        } else if active {
            prompt = t("正在收尾", "Finishing audio")
            hint = t("等待尾音确认", "Waiting for the final audio packet")
        } else if ready && routePending {
            prompt = t("检查激活键", "Check the shortcut")
            if route == "checking" { hint = t("正在核对激活键路径", "Checking shortcut route") }
            else if desk["keyboard"] as? String == "USB" && desk["wired"] as? Bool == false {
                hint = t("请重新连接 USB 或切回蓝牙键盘", "Reconnect USB or use Bluetooth keys")
            } else { hint = t("请检查键盘连接", "Check the keyboard connection") }
        } else if failure == "output" || failure == "stream" {
            prompt = failure == "output" ? t("无法启动音频输出", "Audio output failed") : t("音频输出已中断", "Audio output stopped")
            hint = t("请检查 ADV 2ch，再启用语音", "Check ADV 2ch and enable voice again")
        } else if failure == "mtu" {
            prompt = t("蓝牙数据包太小", "Bluetooth packet too small")
            hint = t("请重新连接 ADV，MTU 至少需要 99 B", "Reconnect the ADV. Minimum MTU is 99 B")
        } else {
            prompt = t("按住 \(trigger) 说话", "Hold \(trigger) to talk")
            switch audio {
            case "missingDriver": hint = t("未检测到 BlackHole 2ch", "BlackHole 2ch not detected")
            case "missingChannel": hint = t("请先创建 ADV 2ch", "Create ADV 2ch first")
            case "conflict": hint = t("请检查虚拟麦克风配置", "Check the audio configuration")
            case "unavailable": hint = t("无法检测音频设备", "Audio devices unavailable")
            default:
                if !local || other { hint = status }
                else if blocked { hint = t("等待固件操作完成", "Wait for firmware operations to finish") }
                else if ready && route == "audioOnly" { hint = t("仅音频，不发送激活键", "Audio only, no shortcut") }
                else if ready && route == "USB" { hint = t("激活键通过 USB 发送", "Shortcut via USB") }
                else if ready && route == "BLE" { hint = t("激活键通过蓝牙发送", "Shortcut via Bluetooth") }
                else if ready { hint = t("使用机身按键，松开结束", "Use the ADV key and release to finish") }
                else if stage == "starting" { hint = t("正在启用语音桥", "Starting voice bridge") }
                else if stage == "error" { hint = t("请在语音输入中检查连接", "Check the connection in Voice input") }
                else if canToggle { hint = t("请先开启语音桥", "Enable the voice bridge first") }
                else { hint = t("等待语音就绪", "Waiting for voice") }
            }
        }
    }
}
