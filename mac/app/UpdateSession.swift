import Foundation
import AppKit

/// An installation is tied to the same authenticated USB device, slot and
/// connection that supplied the version. A name alone is never sufficient.
struct UpdateTarget: Equatable {
    let generation, build: Int
    let name, tag: String
    let slot: String?
    let approval: Data?

    init?(_ state: [String: Any]) {
        if let stage = (state["update"] as? [String: Any])?["stage"] as? String,
           ["confirm","write","verify","restart"].contains(stage) { return nil }
        guard state["phase"] as? String == "online", state["verified"] as? Bool == true,
              state["binding"] as? String == "local",
              let generation = state["generation"] as? Int,
              let build = state["firmwareBuild"] as? Int, build > 0,
              let tag = state["tag"] as? String, !tag.isEmpty,
              let name = state["name"] as? String, !name.isEmpty,
              let desk = state["desk"] as? [String: Any], desk["wired"] as? Bool == true,
              desk["direct"] as? Bool == true,
              desk["wifiBusy"] as? Bool != true, desk["privateScreen"] as? Bool != true,
              ["ready","saved"].contains(desk["sync"] as? String ?? ""),
              (desk["recording"] as? Int ?? 0) == 0,
              !["speaking","draining","pausing"].contains((state["voice"] as? [String: Any])?["stage"] as? String ?? "")
        else { return nil }
        // The pinned migration receiver predates STATE slot reporting.
        // It still verifies the inactive slot on-device. Never guess app0.
        let slot = desk["slot"] as? String
        let legacy = build == 2026121605 && state["firmware"] as? String == "0.4.2"
                     && (desk["slot"] == nil || desk["slot"] is NSNull)
        guard legacy || slot == "app0" || slot == "app1" else { return nil }
        self.generation = generation
        self.build = build
        self.name = name
        self.tag = tag
        self.slot = slot
        if desk["updateProtocol"] as? String == "U1",
           let digest = state["nativeApproval"] as? [UInt8], digest.count == 32 {
            self.approval = Data(digest)
        } else {
            self.approval = nil
        }
    }
}

// Never stages data, sends a device command or shows a web-provided URL.
// Only the native confirmation handler may consume a verified download.
@MainActor final class UpdateSession {
    private let defaults: UserDefaults
    private let key: URL
    private let makeSession: () -> URLSession
    private let render: ([String: Any]) -> Void
    private var transfer: Task<Void, Never>?
    private var epoch = 0
    private var target: UpdateTarget?
    private var release: FirmwareChannel.Release?
    private var package: UpdatePackage?
    private var progress = 0
    private(set) var stage = "idle"
    var busy: Bool { transfer != nil }
    var source: String { defaults.string(forKey: "firmwareSource") ?? FirmwareChannel.githubDirectory }
    var track: FirmwareChannel.Track {
        FirmwareChannel.Track(rawValue: defaults.string(forKey: "firmwareTrack") ?? "") ?? .tested
    }

    init(key: URL, defaults: UserDefaults = .standard,
         makeSession: @escaping () -> URLSession = { FirmwareChannel.session() },
         render: @escaping ([String: Any]) -> Void) {
        self.key = key
        self.defaults = defaults
        self.makeSession = makeSession
        self.render = render
    }

    func configure(_ directory: String, _ channel: FirmwareChannel.Track) throws {
        if !directory.isEmpty { _ = try FirmwareChannel(source: directory, track: channel, key: key) }
        defaults.set(directory, forKey: "firmwareSource")
        defaults.set(channel.rawValue, forKey: "firmwareTrack")
        cancel()
    }

    func present() {
        var state: [String: Any] = ["stage": stage, "track": track.rawValue, "configured": !source.isEmpty,
                                    "github": source == FirmwareChannel.githubDirectory,
                                    "progress": progress]
        if let release {
            state["version"] = release.version
            state["build"] = release.build
            state["bytes"] = release.size + 128
        }
        render(state)
    }

    func cancel() {
        epoch += 1
        transfer?.cancel()
        transfer = nil
        package = nil
        target = nil
        release = nil
        progress = 0
        stage = "idle"
        present()
    }

    func reconcile(_ current: UpdateTarget?) {
        if target != current && (target != nil || stage == "listed" || stage == "checking") { cancel() }
    }

    func verified(for current: UpdateTarget) -> UpdatePackage? {
        guard stage == "verified", target == current, package?.digest == release?.packageSHA256
        else { return nil }
        return package
    }

    // Only the signed catalog is public. Download and installation still require
    // a specific verified USB session, including a new check after reconnection.
    func check(_ current: UpdateTarget?) {
        guard !busy, !source.isEmpty else { return }
        cancel()
        target = current
        start(nil, for: current)
    }

    func download(_ current: UpdateTarget) {
        guard !busy, stage == "found", current == target, let release else { return }
        start(release, for: current)
    }

    private func start(_ selection: FirmwareChannel.Release?, for current: UpdateTarget?) {
        let ticket = epoch
        stage = selection == nil ? "checking" : "downloading"
        progress = 0
        transfer = Task {
            let session = makeSession()
            defer { session.invalidateAndCancel() }
            do {
                let client = try FirmwareChannel(source: source, track: track, key: key)
                if let selection, let current {
                    let verified = try await client.download(selection, current: current.build, session: session) { [weak self] pct in
                        Task { @MainActor in self?.report(pct, ticket: ticket) }
                    }
                    guard epoch == ticket else { return }
                    package = verified
                    stage = "verified"
                    progress = 100
                } else {
                    let result = try await client.check(session: session)
                    guard epoch == ticket else { return }
                    try result.remember(in: defaults)
                    release = result
                    if let current {
                        stage = result.build > current.build ? "found" : result.build == current.build ? "current" : "ahead"
                    } else {
                        stage = "listed"
                    }
                }
            } catch {
                guard epoch == ticket else { return }
                switch error {
                case FirmwareChannel.Failure.manifest, FirmwareChannel.Failure.package: stage = "invalid"
                case FirmwareChannel.Failure.replay: stage = "replay"
                case FirmwareChannel.Failure.oversized: stage = "size"
                default: stage = "network"
                }
            }
            transfer = nil
            present()
        }
        present()
    }

    private func report(_ pct: Int, ticket: Int) {
        guard epoch == ticket, stage == "downloading", pct > progress else { return }
        progress = pct
        present()
    }
}

// The native field is the only place an update source can be entered. Shared
// by the installed AppKit window and the Tauri macOS extension.
extension UpdateSession {
    func promptForSource(english: Bool) {
        func t(_ zh: String, _ en: String) -> String { english ? en : zh }
        let dialog = NSAlert()
        dialog.messageText = t("固件更新源", "Firmware source")
        dialog.informativeText = t("默认从 GitHub 手动检查签名更新。可改用其他 HTTPS 目录，留空关闭在线检查。候选版可能尚未经过实机验证。",
                                   "Check GitHub manually for signed updates or use another HTTPS directory. Clear the field to disable online checks. Preview builds may be untested.")
        let address = NSTextField(string: source)
        address.placeholderString = "https://…/"
        address.setAccessibilityLabel(t("HTTPS 目录", "HTTPS directory"))
        address.lineBreakMode = .byTruncatingMiddle
        address.font = .systemFont(ofSize: 12)
        let tracks = NSPopUpButton()
        tracks.addItems(withTitles: [t("发布版", "Release"), t("候选版", "Preview")])
        tracks.selectItem(at: track == .tested ? 0 : 1)
        tracks.setAccessibilityLabel(t("更新渠道", "Update channel"))
        let form = NSStackView(views: [address, tracks])
        form.orientation = .vertical
        form.alignment = .leading
        form.spacing = 10
        address.widthAnchor.constraint(equalToConstant: 566).isActive = true
        form.frame.size = form.fittingSize
        dialog.accessoryView = form
        dialog.window.initialFirstResponder = address
        dialog.addButton(withTitle: t("保存", "Save"))
        dialog.addButton(withTitle: t("取消", "Cancel"))
        dialog.addButton(withTitle: t("恢复 GitHub 默认源", "Restore GitHub default"))
        let response = dialog.runModal()
        guard response == .alertFirstButtonReturn || response == .alertThirdButtonReturn else { return }
        do {
            if response == .alertThirdButtonReturn {
                try configure(FirmwareChannel.githubDirectory, .tested)
                return
            }
            try configure(address.stringValue.trimmingCharacters(in: .whitespacesAndNewlines),
                               tracks.indexOfSelectedItem == 0 ? .tested : .preview)
        } catch {
            let alert = NSAlert()
            alert.messageText = t("更新源未保存", "Source not saved")
            alert.informativeText = t("请输入 HTTPS 目录，去掉账号、密码、查询参数和片段。",
                                       "Use an HTTPS directory without credentials, query parameters or fragments.")
            alert.runModal()
        }
    }
}
