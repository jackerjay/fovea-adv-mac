import AppKit

// Private, one-use confirmation pipe. WKWebView receives a display copy, never the token.
final class Firmware {
    typealias Model = [String: Any]
    private var process: Process?
    private var input: FileHandle?
    private var token: String?
    private var activity: NSObjectProtocol?
    private var stage: String { model["stage"] as? String ?? "" }
    private(set) var model: Model = ["stage": "idle"]
    var onChange: ((Model) -> Void)?
    var busy: Bool { process != nil }
    var writing: Bool { activity != nil }
    private var confirmation: NSAlert?

    private func publish(_ next: Model) {
        model = next
        onChange?(model)
    }

    func inspect(first: Bool) {
        guard !busy, confirmation == nil else { return }
        let child = Process(), commands = Pipe(), stream = Pipe()
        child.executableURL = Bundle.main.resourceURL!
            .appendingPathComponent("FoveaDeviceService/FoveaDeviceService")
        child.arguments = [first ? "--firmware-first" : "--firmware-ui"]
        child.standardInput = commands
        child.standardOutput = stream
        child.standardError = FileHandle.nullDevice
        publish(["stage": "inspect"])
        do { try child.run() } catch {
            publish(["stage": "error", "reason": "helper"])
            return
        }
        process = child
        input = commands.fileHandleForWriting
        DispatchQueue.global(qos: .userInitiated).async {
            var buffer = Data()
            while true {
                let chunk = stream.fileHandleForReading.availableData
                if chunk.isEmpty { break }
                buffer.append(chunk)
                while let end = buffer.firstIndex(of: 10) {
                    let line = buffer[..<end]
                    buffer.removeSubrange(...end)
                    guard let data = try? JSONSerialization.jsonObject(with: line) as? Model,
                          data["stage"] is String else { continue }
                    DispatchQueue.main.async {
                        if self.process === child { self.receive(data) }
                    }
                }
            }
            DispatchQueue.main.async {
                if self.process === child {
                    let failedAt = self.stage
                    self.finish()
                    self.publish(["stage": "error", "reason": "helper", "failedAt": failedAt])
                }
            }
        }
    }

    private func receive(_ next: Model) {
        var view = next
        token = view.removeValue(forKey: "token") as? String
        if ["verified", "error", "cancelled"].contains(next["stage"] as? String ?? "") {
            finish()
        }
        publish(view)
    }

    private func finish() {
        try? input?.close()
        input = nil
        token = nil
        process = nil
        if let sheet = confirmation?.window, let parent = sheet.sheetParent {
            parent.endSheet(sheet, returnCode: .abort)
        }
        confirmation = nil
        if let activity { ProcessInfo.processInfo.endActivity(activity) }
        activity = nil
    }

    func cancel() {
        guard !writing, busy else { return }
        finish() // EOF cancels review. A probe already in progress can only read.
        publish(["stage": "cancelled"])
    }

    func confirm(_ action: String, english: Bool, window: NSWindow) {
        guard confirmation == nil, !writing, stage == "review", let token, let input,
              let options = model["options"] as? [Model],
              let plan = options.first(where: { $0["action"] as? String == action }),
              let target = plan["target"] as? String, let parts = plan["parts"] as? [Model],
              let port = model["port"] as? String, let chip = model["chip"] as? String,
              let message = try? JSONEncoder().encode(["token": token, "action": action]) else { return }

        func t(_ cn: String, _ en: String) -> String { english ? en : cn }
        let alert = NSAlert()
        alert.alertStyle = .warning
        let title = ["install": t("首次安装", "Install"), "update": t("强制重刷应用分区", "Reflash application partition"),
                     "rollback": t("回退至 R2", "Roll back to R2"), "restore": t("恢复原厂", "Restore factory demo")]
        guard let label = title[action] else { return }
        alert.messageText = label + " · " + target
        let unknown = model["source"] as? String == "unknown"
        let origin = model["current"] as? String ?? (unknown ? t("镜像未知或损坏", "Unknown or damaged image") : t("上次写入中断", "Interrupted write"))
        let slot = model["slot"] as? String ?? "app0"
        let warning = ["rollback", "update"].contains(action)
            ? t("强制覆盖 \(slot)，原程序将丢失。保留配对和配置分区。", "Overwrite \(slot) and discard its program. Keep pairing and settings partitions.")
            : t("覆盖引导、分区表和应用。配对和个人设置可能丢失。", "Replaces the bootloader, partition table and app. You may lose pairing and settings.")
        let addresses = parts.compactMap { $0["range"] as? String }.joined(separator: "  ")
        let sha = parts.last?["sha"] as? String ?? ""
        alert.informativeText = """
        Cardputer ADV · ESP32-S3 · 8 MB · \(chip)
        \(port)
        \(origin) → \(target)
        \(addresses)
        \(t("目标镜像", "Target image")) SHA-256
        \(sha.prefix(32))
        \(sha.suffix(32))

        \(warning)
        \(t("请核对实物为 Cardputer ADV。写入期间不要拔线或断电。", "Check that this is a Cardputer ADV. Keep USB and power connected."))
        """
        alert.addButton(withTitle: t("取消", "Cancel"))
        let accept = alert.addButton(withTitle: t("已核对 ADV，开始写入", "Confirmed ADV, start writing"))
        accept.hasDestructiveAction = true
        confirmation = alert
        alert.beginSheetModal(for: window) { [weak self] answer in
            guard let self, self.token == token, self.stage == "review" else { return }
            self.confirmation = nil
            guard answer == .alertSecondButtonReturn,
                  NSApp.isActive, window.isVisible, !window.isMiniaturized else { self.cancel(); return }
            self.token = nil
            self.activity = ProcessInfo.processInfo.beginActivity(options: [.userInitiated, .idleSystemSleepDisabled],
                                                                  reason: "Fovea ADV USB firmware write")
            self.publish(["stage": "recheck"])
            do {
                try input.write(contentsOf: message + Data([10]))
            } catch {
                self.finish()
                self.publish(["stage": "error", "reason": "helper", "failedAt": "recheck"])
            }
        }
    }
}
