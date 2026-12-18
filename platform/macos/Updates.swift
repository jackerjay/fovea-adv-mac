import AppKit
import Foundation
import UniformTypeIdentifiers

// No path, source, binary data or staging token crosses the WebView boundary.
// The native review and the physical Enter on the ADV are separate decisions.
public typealias ChannelPublish = @convention(c) (UnsafePointer<UInt8>, Int) -> Void
public typealias CheckPackage = @convention(c) (UnsafePointer<UInt8>, Int, UInt32) -> Int32
public typealias SubmitPackage = @convention(c) (UnsafePointer<UInt8>, Int, UnsafePointer<UInt8>) -> Int32

@MainActor final class PreviewUpdates {
    let key: URL
    let feed: UpdateSession
    private(set) var target: UpdateTarget?
    private let verify: (Data, Int) -> Bool
    private let submit: @Sendable (Data, Data) -> Bool
    private(set) var submitting = false
    private var epoch = 0
    private var modal = false
    private var english = false

    init(key: URL, defaults: UserDefaults = .standard,
         makeSession: @escaping () -> URLSession = { FirmwareChannel.session() },
         verify: @escaping (Data, Int) -> Bool,
         submit: @escaping @Sendable (Data, Data) -> Bool = { _,_ in false },
         render: @escaping ([String:Any]) -> Void) {
        self.key = key
        self.verify = verify
        self.submit = submit
        feed = UpdateSession(key: key, defaults: defaults, makeSession: makeSession, render: render)
        feed.present()
    }
    func reconcile(_ value: UpdateTarget?, english: Bool) {
        self.english = english
        if target != value { epoch += 1 }
        target = value
        feed.reconcile(value)
    }
    func validate(_ url: URL, for approved: UpdateTarget) throws -> UpdatePackage {
        guard approved == target else { throw UpdatePackage.Invalid.package }
        let pkg = try UpdatePackage(url: url, key: key, current: approved.build)
        guard verify(pkg.data, approved.build) else { throw UpdatePackage.Invalid.package }
        return pkg
    }
    func export(_ url: URL, for approved: UpdateTarget) throws {
        guard target == approved, let pkg = feed.verified(for: approved),
              url.isFileURL, url.pathExtension.lowercased() == "fadv",
              verify(pkg.data, approved.build) else { throw UpdatePackage.Invalid.package }
        // No replacement of a file the user may already rely on.
        try pkg.data.write(to: url, options: .withoutOverwriting)
        guard try Data(contentsOf: url) == pkg.data else { throw UpdatePackage.Invalid.package }
    }
    private func t(_ zh:String,_ en:String) -> String { english ? en : zh }
    private func notice(_ title:String,_ detail:String) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.runModal()
    }
    // The approved package stays in memory across the dialog. Never reopen
    // a file or download a second copy after the user has reviewed its hash.
    @discardableResult func review(_ pkg: UpdatePackage, for current: UpdateTarget, online: Bool,
                                   decision: () -> NSApplication.ModalResponse) -> Bool {
        guard !submitting, let approval = current.approval, current == target,
              !online || feed.verified(for: current)?.digest == pkg.digest,
              verify(pkg.data, current.build) else { return false }
        let start = epoch
        let response = decision()
        guard start == epoch, current == target, !submitting,
              !online || feed.verified(for: current)?.digest == pkg.digest else { return false }
        if online && response == .alertThirdButtonReturn { save(current); return false }
        guard response == .alertSecondButtonReturn else { return false }
        submitting = true
        feed.cancel()
        let bytes = pkg.data
        Task { [submit] in
            let accepted = await Task.detached { submit(bytes, approval) }.value
            submitting = false
            if !accepted && start == epoch && NSApp?.isActive == true {
                notice(t("未收到设备服务确认","No acknowledgement from the device service"),
                       t("请检查 USB 连接和 ADV 屏幕，核对更新状态后再试。","Check USB, the ADV screen and update status before retrying."))
            }
        }
        return true
    }
    private func confirm(_ pkg: UpdatePackage, for current: UpdateTarget, online: Bool) {
        guard let owner = NSApp.keyWindow, owner.isVisible, !owner.isMiniaturized, NSApp.isActive else {return}
        review(pkg, for: current, online: online) {
            let alert = NSAlert()
            alert.messageText = t("将 \(current.name) 更新到 v\(pkg.version)？","Update \(current.name) to v\(pkg.version)?")
            let track = !online ? t("本地签名包","Local signed package") :
                feed.track == .preview ? t("候选版，尚未实机验证","Preview, not yet tested on hardware") : t("发布版","Release")
            alert.informativeText = "\(track) · \(current.build) → \(pkg.build)\nSHA-256  \(pkg.digest)\n\n" +
                t("仅写备用分区。请保持 USB 连接。下一步需在 ADV 上按 Enter 确认，按 Esc 取消。重启会短暂中断键盘和语音。",
                  "Only the inactive slot will change. Keep USB connected. Press Enter on the ADV to confirm or Esc to cancel. Restart briefly interrupts typing and voice.")
            alert.addButton(withTitle: t("取消","Cancel")).keyEquivalent = "\r"
            alert.addButton(withTitle: t("在 ADV 上确认","Continue on ADV"))
            if online { alert.addButton(withTitle: t("另存更新包…","Save package…")) }
            let response = alert.runModal()
            guard NSApp.isActive, owner.isVisible, !owner.isMiniaturized, owner.isKeyWindow else {return .abort}
            return response
        }
    }
    private func local(_ current: UpdateTarget) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.resolvesAliases = false
        if let type = UTType(filenameExtension:"fadv") { panel.allowedContentTypes = [type] }
        panel.message = current.approval == nil ? t("校验本地签名包，不写入设备", "Verify a signed package without installing") :
            t("选择签名包，校验通过后确认更新。","Choose a signed package to verify and review.")
        guard panel.runModal() == .OK, let url=panel.url, target == current else { return }
        do {
            let pkg = try validate(url, for: current)
            if current.approval != nil { confirm(pkg, for: current, online: false); return }
            notice(t("签名校验通过", "Signature verified"),
                   "Fovea ADV \(pkg.version) · \(pkg.build)\nSHA-256  \(pkg.digest)\n\n" +
                   t("仅校验，未写入设备。","Verification only. No changes to the ADV."))
        } catch UpdatePackage.Invalid.older {
            notice(t("版本没有更新","No upgrade available"),t("请选择比当前构建更新的固件。","Choose a newer firmware build."))
        } catch {
            notice(t("更新包未通过校验","Verification failed"),t("请核对签名、设备型号和文件完整性。","Check the signature, board and package contents."))
        }
    }
    private func save(_ current: UpdateTarget) {
        guard let pkg = feed.verified(for: current) else {return}
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "Fovea-ADV-\(pkg.version).fadv"
        if let type = UTType(filenameExtension:"fadv") { panel.allowedContentTypes = [type] }
        panel.message = t("另存已验签的固件，请使用新文件名。","Save the verified firmware under a new name.")
        guard panel.runModal() == .OK, let url=panel.url, current == target else { return }
        do {
            try export(url,for:current)
            notice(t("已保存并核对文件","Saved and checked"),url.lastPathComponent + "\nSHA-256  " + pkg.digest)
        } catch {
            notice(t("未能保存固件","Firmware could not be saved"),t("请选择新文件名并确认设备仍在线。","Use a new file name and check the ADV is still connected."))
        }
    }
    func command(_ op: Int32) {
        if op == 10 || op == 11 { desktopChannel?.cancel() }
        if op == 10 { return }
        if op == 0 || op == 11 { epoch += 1; feed.cancel(); return }
        guard !modal, !submitting, NSApp.isActive, let window = NSApp.keyWindow,
              window.isVisible, !window.isMiniaturized else { return }
        modal = true
        defer { modal = false }
        switch op {
        case 7: desktopChannel?.start(download: false); return
        case 8: desktopChannel?.start(download: true); return
        case 9: desktopChannel?.save(english: english); return
        default: break
        }
        guard !feed.busy else { return }
        if op == 1 { feed.promptForSource(english: english); return }
        if op == 2 { feed.check(target); return }
        guard let approved = target else { return }
        switch op {
        case 3: feed.download(approved)
        case 4: local(approved)
        case 5: save(approved)
        case 6:
            if let pkg = feed.verified(for: approved) { confirm(pkg, for: approved, online: true) }
        default: return
        }
    }
}
@MainActor private var desktopChannel: DesktopChannel?
@MainActor private var updates: PreviewUpdates?

@_cdecl("fovea_updates_start")
@MainActor public func startUpdates(_ publish: @escaping ChannelPublish, _ check: @escaping CheckPackage,
                                   _ submit: @escaping SubmitPackage) -> Int32 {
    guard let key = Bundle.main.resourceURL?.appendingPathComponent("release.der"),
          (try? Data(contentsOf:key).count) == 91 else {return 0}
    let send: ([String: Any]) -> Void = { model in
        guard let data = try? JSONSerialization.data(withJSONObject: model) else { return }
        data.withUnsafeBytes { publish($0.bindMemory(to: UInt8.self).baseAddress!, data.count) }
    }
    if let value = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String, let build = Int(value) {
        desktopChannel = DesktopChannel(build: build, publish: send)
    }
    updates = PreviewUpdates(key:key, verify: { bytes,current in
        guard let build=UInt32(exactly:current) else { return false }
        return bytes.withUnsafeBytes { check($0.bindMemory(to:UInt8.self).baseAddress!,bytes.count,build) == 1 }
    }, submit: { bytes, approval in
        guard approval.count == 32 else { return false }
        return approval.withUnsafeBytes { token in
            bytes.withUnsafeBytes { buf in
                submit(buf.bindMemory(to:UInt8.self).baseAddress!,bytes.count,token.bindMemory(to:UInt8.self).baseAddress!) == 1
            }
        }
    }, render: send)
    return 1
}
@_cdecl("fovea_updates_command")
@MainActor public func updateCommand(_ op:Int32) { updates?.command(op) }

@MainActor func reconcileUpdates(_ model: [String:Any], _ english: Bool) {
    updates?.reconcile(UpdateTarget(model),english:english)
}
