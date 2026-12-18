import AppKit

private struct ROMReview: Decodable {
    struct Plan: Decodable {
        struct Part: Decodable {
            let range: String
            let size: Int
            let sha: String
        }
        let action: String
        let target: String
        let parts: [Part]
    }
    let port: String
    let slot: String
    let source: String
    let current: String?
    let chip: String
    let mode: String
    let plan: Plan
}

@MainActor private var recoveryActivity: NSObjectProtocol?

@_cdecl("fovea_recovery_finished")
@MainActor public func recoveryFinished() {
    if let activity = recoveryActivity {
        ProcessInfo.processInfo.endActivity(activity)
        recoveryActivity = nil
    }
}

@_cdecl("fovea_recovery_prompt")
@MainActor public func recoveryPrompt(_ bytes: UnsafePointer<UInt8>, _ count: Int,
                                      _ english: Int32, _ seconds: Double) -> Int32 {
    guard NSApp.isActive, let owner = NSApp.keyWindow, owner.isVisible, !owner.isMiniaturized,
          NSApp.modalWindow == nil, recoveryActivity == nil, seconds > 0, seconds <= 120,
          (1...8192).contains(count),
          let review = try? JSONDecoder().decode(ROMReview.self, from: Data(bytes: bytes, count: count)),
          (1...4).contains(review.plan.parts.count) else { return 0 }
    func t(_ zh: String, _ en: String) -> String { english == 0 ? zh : en }
    let alert = NSAlert()
    alert.alertStyle = .critical
    let risk: String, button: String
    let appRisk = t("强制覆盖 \(review.slot)，当前程序将丢失。保留配对和键位。",
                    "This replaces \(review.slot). The current program will be lost. Pairing and keymaps are retained.")
    switch (review.mode, review.plan.action) {
    case ("first", "install"):
        alert.messageText = t("首次安装 Fovea ADV？", "Install Fovea ADV for the first time?")
        risk = t("写入引导、分区表、启动数据和应用。原厂设置可能丢失。",
                 "Replaces the bootloader, partition table, boot selection and app. Factory settings may be lost.")
        button = t("首次安装", "Install")
    case ("first", "update"):
        alert.messageText = t("迁移旧版固件？", "Migrate the previous firmware?")
        risk = appRisk
        button = t("迁移固件", "Migrate")
    case ("rescue", "update"):
        alert.messageText = t("强制重刷应用分区？", "Reflash the app slot?")
        risk = appRisk + t("目标版本可能较旧。", " The target may be an older version.")
        button = t("重刷分区", "Reflash")
    case ("rescue", "rollback"):
        alert.messageText = t("回退到 R2？", "Roll back to R2?")
        risk = appRisk + t("R2 不支持 USB 日常更新。", " R2 lacks direct USB updates.")
        button = t("回退 R2", "Roll back")
    case ("rescue", "restore"):
        alert.messageText = t("恢复 M5Stack 原厂系统？", "Restore the M5Stack factory demo?")
        risk = t("会覆盖原有配对、键位和个人设置，此操作无法撤销。",
                 "This overwrites pairing, keymaps and personal settings. This cannot be undone.")
        button = t("恢复原厂", "Restore factory demo")
    default: return 0
    }
    let source = review.current ?? (review.source == "unknown"
        ? t("未知或损坏的镜像", "Unknown or damaged image")
        : t("上次写入中断", "Interrupted write"))
    alert.informativeText = [
        "Cardputer ADV · ESP32-S3 · 8 MB · " + review.chip,
        review.port,
        t("当前  ", "Current  ") + source,
        t("目标  ", "Target  ") + review.plan.target,
        "",
        risk,
        t("请保持供电和 USB 连接，直到读回校验完成。", "Keep power and USB connected until readback completes.")
    ].joined(separator: "\n")
    let details = review.plan.parts.map { part in
        "\(part.range)  ·  \(part.size) B\n\(part.sha)"
    }.joined(separator: "\n\n")
    let label = NSTextField(wrappingLabelWithString: "SHA-256\n" + details)
    label.font = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
    label.isSelectable = true
    label.preferredMaxLayoutWidth = 450
    label.frame = NSRect(x: 0, y: 0, width: 450, height: label.fittingSize.height)
    alert.accessoryView = label
    alert.addButton(withTitle: t("取消", "Cancel")).keyEquivalent = "\r"
    alert.addButton(withTitle: button).hasDestructiveAction = true
    // Mouse focus and the Rust deadline are rechecked again before committing.
    let timer = Timer(timeInterval: seconds, repeats: false) { [weak alert] _ in
        MainActor.assumeIsolated {
            if let alert, NSApp.modalWindow === alert.window { NSApp.abortModal() }
        }
    }
    RunLoop.main.add(timer, forMode: .modalPanel)
    defer { timer.invalidate() }
    guard alert.runModal() == .alertSecondButtonReturn,
          NSApp.isActive, owner.isKeyWindow, owner.isVisible, !owner.isMiniaturized else { return 0 }
    recoveryActivity = ProcessInfo.processInfo.beginActivity(
        options: [.idleSystemSleepDisabled, .userInitiated], reason: "Fovea ADV firmware write and readback")
    return 1
}
