import Foundation
import CryptoKit

@main struct DesktopChannelTest {
    static func main() async throws {
        if CommandLine.arguments.contains("--online") {
            // Explicit smoke test. Retrieve the latest public asset, never install it.
            let release = try await DesktopRelease.check()
            let data = try await release.download(current: 1) { _ in }
            try saveTest(release, data)
            print("PASS GitHub", release.filename, data.count, release.digest)
            return
        }
        let sample = Data("sample disk image".utf8)
        let digest = SHA256.hash(data: sample).map { String(format: "%02x", $0) }.joined()
        func entry(_ n: Int, _ arch: String = "arm64", draft: Bool = false) -> [String: Any] {
            let file = "Fovea-ADV-0.5.0-\(n)-preview-standard-\(arch).dmg"
            let tag = "v0.5.0-preview.\(n)"
            return ["draft":draft, "tag_name":tag, "assets":[[
                "name":file, "size":sample.count, "state":"uploaded", "digest":"sha256:" + digest,
                "browser_download_url":"https://github.com/jackerjay/fovea-adv-mac/releases/download/\(tag)/\(file)"
            ]]]
        }
        func select(_ items: [[String:Any]]) throws -> DesktopRelease {
            try DesktopRelease.latest(JSONSerialization.data(withJSONObject: items), arch:"arm64")
        }
        let release = try select([entry(310, draft:true),entry(190,"x86_64"),entry(52),entry(51)])
        precondition(release.build == 52 && release.version == "0.5.0")
        for (key, wrong) in [("browser_download_url","https://example.org/x"),
                             ("digest","sha256:bad"),("state","open"),("size",Int.max)] as [(String,Any)] {
            var record = entry(54)
            var assets = record["assets"] as! [[String:Any]]
            assets[0][key] = wrong
            record["assets"] = assets
            precondition((try? select([record])) == nil)
        }
        for url in ["file:///tmp/bad", "https://release-assets.githubusercontent.com.evil.org",
                    "https://credentials@release-assets.githubusercontent.com", "http://release-assets.githubusercontent.com"] {
            precondition(!DesktopRelease.allowedAsset(URL(string:url)!))
        }
        precondition(DesktopRelease.allowedAsset(URL(string:"https://release-assets.githubusercontent.com/example")!))
        precondition((try? release.verify(Data(repeating:0, count:sample.count))) == nil)
        do {
            _ = try await release.download(current:52) { _ in }
            fatalError("Offered same build")
        } catch DesktopRelease.Failure.metadata {}
        try saveTest(release, sample)
        print("PASS version order, draft, architecture, URL, size, digest, quarantine and exclusive save")
    }
    static func saveTest(_ release: DesktopRelease, _ data: Data) throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at:dir,withIntermediateDirectories:false)
        defer { try? FileManager.default.removeItem(at:dir) }
        let file = dir.appendingPathComponent(release.filename)
        try release.save(data, to:file)
        precondition((try? Data(contentsOf:file)) == data)
        let properties = try (file as NSURL).resourceValues(forKeys:[.quarantinePropertiesKey])
        precondition(properties[.quarantinePropertiesKey] is [String:Any])
        precondition((try? release.save(data, to:file)) == nil)
        precondition((try? Data(contentsOf:file)) == data)
    }
}
