import Foundation
import AppKit

@main struct ChannelTest {
    @MainActor static func main() async throws {
        let args = CommandLine.arguments
        let base = args[1], key = URL(fileURLWithPath: args[2])
        let cert = URL(fileURLWithPath: args[3])
        let delegate = try LocalTLS(cert, URL(string: base)!.port!)
        let session = FirmwareChannel.session(delegate: delegate)
        let plain = FirmwareChannel.session()
        defer { session.invalidateAndCancel(); plain.invalidateAndCancel() }
        func channel(_ route: String, _ track: FirmwareChannel.Track = .preview) throws -> FirmwareChannel {
            try FirmwareChannel(source: base + "/" + route, track: track, key: key)
        }
        for bad in ["http://127.0.0.1", "file:///tmp", "https://user:x@host", base + "/a/../b",
                    base + "/%2e%2e/a", base + "?token=abc", base + "#page", base + "/a\\b"] {
            precondition((try? FirmwareChannel(source: bad, track: .tested, key: key)) == nil, "Accepted \(bad)")
        }
        let preview = try channel("ok")
        do {
            _ = try await preview.check(session: plain)
            fatalError("Untrusted TLS accepted")
        } catch let error as URLError {
            precondition([.serverCertificateUntrusted,.secureConnectionFailed,.serverCertificateHasUnknownRoot].contains(error.code))
        }
        let tested = try await channel("ok", .tested).check(session: session)
        let release = try await preview.check(session: session)
        precondition(release.build > tested.build)
        let domain = "com.fovea.adv.test." + UUID().uuidString
        let defaults = UserDefaults(suiteName: domain)!
        defer { defaults.removePersistentDomain(forName: domain) }
        try release.remember(in: defaults)
        try release.remember(in: defaults)
        let index = "firmwareRelease.\(release.keyID).preview"
        for build in [release.build, release.build + 1] {
            defaults.set(["build": build, "digest": "different"], forKey: index)
            precondition((try? release.remember(in: defaults)) == nil)
        }
        for route in ["missing","redirect","large","chunked","duplicate","modified","wrong-track","encoded"] {
            do {
                _ = try await channel(route).check(session: session)
                fatalError("Invalid metadata accepted: \(route)")
            } catch is FirmwareChannel.Failure {
            } catch let error as URLError where route == "encoded" && error.code == .cannotDecodeRawData {}
        }
        let pkg = try await preview.download(release, current: tested.build, session: session) { _ in }
        precondition(pkg.build == release.build && pkg.digest == release.packageSHA256)
        for current in [0, release.build, release.build + 1] {
            do {
                _ = try await channel("forbidden").download(release, current: current, session: session) { _ in }
                fatalError("Old release accepted")
            } catch UpdatePackage.Invalid.older {}
        }
        for route in ["short", "tamper", "redirect","chunked-package"] {
            do {
                _ = try await channel(route).download(release, current: tested.build, session: session) { _ in }
                fatalError("Invalid package accepted: \(route)")
            } catch is FirmwareChannel.Failure {}
        }
        do {
            _ = try await Task {
                try await channel("slow").download(release, current: tested.build, session: session) { _ in
                    withUnsafeCurrentTask { $0?.cancel() }
                }
            }.value
            fatalError("Cancelled package accepted")
        } catch is CancellationError {} catch let error as URLError { precondition(error.code == .cancelled) }
        let device: [String: Any] = ["phase": "online", "name": "DOT-TEST", "tag": "M-TEST", "generation": 11,
                                    "binding": "local", "verified": true, "firmwareBuild": tested.build]
        let desk: [String: Any] = ["slot": "app1", "sync": "ready", "wired": true, "direct": true, "recording": 0]
        func target(_ change: [String: Any] = [:], _ deskChange: [String: Any] = [:]) -> UpdateTarget? {
            var state = device.merging(change) { _, new in new }
            state["desk"] = desk.merging(deskChange) { _, new in new }
            return UpdateTarget(state)
        }
        let legacy = target()!
        precondition(legacy.approval == nil)
        let token = Data(0..<32)
        let approval = try JSONSerialization.jsonObject(with: JSONEncoder().encode(Array(token)))
        let current = target(["nativeApproval": approval], ["updateProtocol":"U1"])!
        precondition(current.approval == token)
        precondition(target(["update":["stage":"restart"]]) == nil)
        let pinned: [String: Any] = ["firmware": "0.4.2", "firmwareBuild": 2026121605]
        let noSlot: [String: Any] = ["slot": NSNull()]
        let old = target(pinned, noSlot)
        precondition(old != nil && old?.slot == nil)
        precondition(target(["firmware": "0.4.3", "firmwareBuild": 2026121606], noSlot) == nil)
        precondition(target(["firmware": "0.4.2", "firmwareBuild": 2026121606], noSlot) == nil)
        precondition(target(pinned, ["slot":"unknown"]) == nil)
        precondition(target(pinned, ["slot":NSNull(),"wired":false]) == nil)
        print("PASS 0.4.2 migration without slot and strict slot checks on later builds")
        for changed in [target(["generation": 12]), target(["firmwareBuild": release.build]),
                        target(["tag": "another"]), target([:], ["slot": "app0"])] {
            precondition(changed != nil && changed != current)
        }
        for unavailable in [target(["binding": "other"]), target(["verified": false]), target(["phase": "offline"]),
                            target(["voice": ["stage": "draining"]]), target([:], ["sync": "saving"]),
                            target([:], ["privateScreen": true]), target([:], ["wifiBusy": true]),
                            target([:], ["recording": 1]), target([:], ["direct": false]), target([:], ["wired": false])] {
            precondition(unavailable == nil)
        }
        defaults.removePersistentDomain(forName: domain)
        var shown: [String] = [], lastProgress = 0
        let bridge = PreviewUpdates(key: key, defaults: defaults,
            makeSession: { FirmwareChannel.session(delegate: delegate) },
            verify: { bytes, build in bytes == pkg.data && build == tested.build },
            submit: { [bytes = pkg.data] image, approved in
                precondition(bytes == image && approved == token)
                return true
            }) { model in
            shown.append(model["stage"] as! String)
            precondition(model["url"] == nil && model["source"] == nil && model["data"] == nil)
            if shown.last == "downloading" { lastProgress = model["progress"] as! Int }
        }
        bridge.reconcile(current, english: true)
        let feed = bridge.feed
        func awaitStage(_ name: String) async throws {
            for _ in 0...500 {
                if feed.stage == name { return }
                if !feed.busy { break }
                try await Task.sleep(nanoseconds: 10_000_000)
            }
            fatalError("Waiting for \(name), got \(feed.stage)")
        }
        precondition(feed.source == FirmwareChannel.githubDirectory && feed.track == .tested)
        precondition(feed.source.hasPrefix("https://raw.githubusercontent.com/jackerjay/fovea-adv-firmware/"))
        let github = try FirmwareChannel(source: feed.source, track: .tested, key: key)
        precondition(github.directory.appendingPathComponent("tested.json").absoluteString == feed.source + "/tested.json")
        try feed.configure("", .tested)
        precondition(feed.source == "" && feed.track == .tested)
        try feed.configure(base + "/flow", .tested)
        bridge.reconcile(nil, english: true)
        feed.check(nil)
        try await awaitStage("listed")
        feed.download(current)
        precondition(!feed.busy && feed.verified(for: current) == nil)
        bridge.reconcile(current, english: true)
        precondition(feed.stage == "idle")
        feed.check(current)
        try await awaitStage("current")
        feed.download(current)
        precondition(!feed.busy && feed.verified(for: current) == nil)
        try feed.configure(base + "/flow", .preview)
        feed.check(current)
        try await awaitStage("found")
        precondition(!feed.busy && feed.verified(for: current) == nil)
        feed.download(current)
        try await awaitStage("verified")
        precondition(feed.verified(for: current)?.digest == pkg.digest)
        let saved = cert.deletingLastPathComponent().appendingPathComponent("verified.fadv")
        try bridge.export(saved, for: current)
        let checked = try bridge.validate(saved, for: current)
        precondition(checked.digest == pkg.digest)
        precondition((try? bridge.export(saved, for: current)) == nil)
        let wrongType = saved.deletingPathExtension().appendingPathExtension("bin")
        precondition((try? bridge.export(wrongType, for: current)) == nil)
        precondition(!bridge.review(checked, for: current, online: true) { .alertFirstButtonReturn })
        precondition(bridge.review(checked, for: current, online: true) { .alertSecondButtonReturn })
        precondition(!bridge.review(checked, for: current, online: false) { fatalError("Duplicate submission") })
        while bridge.submitting { try await Task.sleep(nanoseconds: 1_000_000) }
        precondition(feed.stage == "idle")
        precondition(!bridge.review(checked, for: current, online: true) { fatalError("Stale download") })
        precondition(!bridge.review(checked, for: current, online: false) {
            bridge.reconcile(legacy, english: true)
            bridge.reconcile(current, english: true)
            return .alertSecondButtonReturn
        })
        bridge.reconcile(legacy, english:true)
        precondition(!bridge.review(checked, for: legacy, online: false) { fatalError("Old owner") })
        bridge.reconcile(current, english:true)
        precondition(bridge.review(checked, for: current, online: false) { .alertSecondButtonReturn })
        while bridge.submitting { try await Task.sleep(nanoseconds: 1_000_000) }
        print("PASS simulated native confirmation of online and local packages, cancel, duplicate, old service and changed target")
        let newTarget = target(["generation": 12])!
        precondition(feed.verified(for: newTarget) == nil)
        bridge.reconcile(newTarget, english: true)
        precondition((try? bridge.validate(saved, for: current)) == nil)
        precondition((try? bridge.export(saved, for: current)) == nil)
        bridge.reconcile(current, english: true)
        print("PASS Tauri native module: verified export, readback, local validation, no overwrite, target change")
        precondition(feed.stage == "idle" && feed.verified(for: current) == nil)
        try feed.configure(base + "/slow", .preview)
        feed.check(current)
        try await awaitStage("found")
        feed.download(current)
        for _ in 0..<200 {
            if lastProgress > 0 { break }
            try await Task.sleep(nanoseconds: 5_000_000)
        }
        precondition(lastProgress > 0 && feed.busy)
        bridge.reconcile(nil, english: false)
        try await Task.sleep(nanoseconds: 80_000_000)
        precondition(!feed.busy && shown.last == "idle" && feed.verified(for: current) == nil)
        print("PASS check → found → explicit download → review, disconnect, device change, busy guards")
        print("PASS HTTPS: tested \(tested.version) → preview \(release.version) / \(pkg.build), \(pkg.data.count) bytes, SHA-256 \(pkg.digest)")
        print("PASS TLS, source, channel, size, signature, replay, redirect, stream bounds, cancellation. No staging.")
    }
}
