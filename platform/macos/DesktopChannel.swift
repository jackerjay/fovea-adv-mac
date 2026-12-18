import AppKit
import CoreServices
import CryptoKit
import Foundation

// Preview releases do not appear in GitHub's /latest endpoint. Use the public
// feed, with no token, cookies, machine ID, or device data in the request.
struct DesktopRelease: Equatable, Sendable {
    static let repository = "https://github.com/jackerjay/fovea-adv-mac"
    static let index = URL(string: "https://api.github.com/repos/jackerjay/fovea-adv-mac/releases?per_page=30")!
    enum Failure: Error { case metadata, network, limit, integrity, rate, destination }
    let version: String
    let build: Int
    let filename: String
    let url: URL
    let size: Int
    let digest: String

    private struct Entry: Decodable {
        struct Asset: Decodable {
            let name, state, browser_download_url: String
            let size: Int
            let digest: String?
        }
        let tag_name: String
        let draft: Bool
        let assets: [Asset]
    }

    // Build numbers are monotonic across releases of this bundle identifier.
    // Match the tag, product, package variant and architecture before comparing.
    static func latest(_ bytes: Data, arch: String) throws -> Self {
        guard bytes.count <= 1_048_576,
              let entries = try? JSONDecoder().decode([Entry].self, from: bytes) else { throw Failure.metadata }
        var best: Self?
        for entry in entries where !entry.draft && entry.tag_name.hasPrefix("v") {
            let fields = entry.tag_name.dropFirst().components(separatedBy: "-preview.")
            guard fields.count == 2, let n = Int32(fields[1]), n > 0, String(n) == fields[1] else { continue }
            let v = fields[0], numbers = v.split(separator: ".").compactMap { UInt16($0) }
            guard numbers.count == 3, numbers.map(String.init).joined(separator: ".") == v else { continue }
            let prefix = "Fovea-ADV-\(v)-\(n)-preview-standard-\(arch)"
            // Build 50 shipped as an archive. Future previews must have a DMG.
            let file = prefix + (n == 50 && v == "0.5.0" ? ".zip" : ".dmg")
            let matches = entry.assets.filter { $0.name == file }
            if matches.isEmpty { continue }
            let link = "\(repository)/releases/download/\(entry.tag_name)/\(file)"
            guard matches.count == 1, let asset = matches.first, asset.state == "uploaded",
                  asset.browser_download_url == link, let url = URL(string: link),
                  (1...128 * 1024 * 1024).contains(asset.size),
                  let hash = asset.digest, hash.hasPrefix("sha256:"), hash.utf8.count == 71,
                  hash.dropFirst(7).utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) })
            else { throw Failure.metadata }
            let release = Self(version: v, build: Int(n), filename: file, url: url,
                               size: asset.size, digest: String(hash.dropFirst(7)))
            if let best, best.build == release.build, best != release { throw Failure.metadata }
            if release.build > (best?.build ?? 0) { best = release }
        }
        guard let best else { throw Failure.metadata }
        return best
    }

    private final class Redirects: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
        let asset: Bool
        init(asset: Bool) { self.asset = asset }
        func urlSession(_ session: URLSession, task: URLSessionTask,
                        willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                        completionHandler: @escaping (URLRequest?) -> Void) {
            let allowed = asset && response.url?.host == "github.com" &&
                request.url.map(DesktopRelease.allowedAsset) == true
            completionHandler(allowed ? request : nil)
        }
    }
    static func allowedAsset(_ url: URL) -> Bool {
        url.scheme == "https" && url.host == "release-assets.githubusercontent.com" &&
            url.port == nil && url.user == nil && url.password == nil && url.fragment == nil
    }
    private static func get(_ url: URL, exact: Int? = nil,
                            progress: @Sendable (Int) -> Void = { _ in }) async throws -> Data {
        let config = URLSessionConfiguration.ephemeral
        config.urlCache = nil
        config.urlCredentialStorage = nil
        config.httpCookieStorage = nil
        config.timeoutIntervalForRequest = 20
        config.timeoutIntervalForResource = 180
        let session = URLSession(configuration: config, delegate: Redirects(asset: exact != nil), delegateQueue: nil)
        defer { session.invalidateAndCancel() }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
        request.setValue("Fovea-ADV-Mac", forHTTPHeaderField: "User-Agent")
        request.setValue("identity", forHTTPHeaderField: "Accept-Encoding")
        let (stream, response) = try await session.bytes(for: request)
        guard let http = response as? HTTPURLResponse else { throw Failure.network }
        if [403, 429].contains(http.statusCode) { throw Failure.rate }
        guard http.statusCode == 200, let final = http.url,
              final == url || (exact != nil && allowedAsset(final)) else { throw Failure.network }
        let limit = exact ?? 1_048_576
        guard http.expectedContentLength <= limit else { throw Failure.limit }
        var data = Data()
        var last = 0
        for try await byte in stream {
            guard data.count < limit else { throw Failure.limit }
            data.append(byte)
            if data.count % 65536 == 0 {
                try Task.checkCancellation()
                let percent = min(99, data.count * 100 / limit)
                if percent > last { progress(percent); last = percent }
            }
        }
        try Task.checkCancellation()
        guard !data.isEmpty, exact == nil || data.count == exact else { throw Failure.integrity }
        return data
    }

    static func check() async throws -> Self {
        #if arch(arm64)
        let cpu = "arm64"
        #else
        let cpu = "x86_64"
        #endif
        return try latest(await get(index), arch: cpu)
    }
    func verify(_ data: Data) throws {
        guard data.count == size, SHA256.hash(data: data).map({ String(format:"%02x", $0) }).joined() == digest
        else { throw Failure.integrity }
    }
    func download(current: Int, progress: @escaping @Sendable (Int) -> Void) async throws -> Data {
        guard current > 0, build > current else { throw Failure.metadata }
        let data = try await Self.get(url, exact: size, progress: progress)
        try verify(data)
        return data
    }
    // Never run a downloaded app or silently replace the installed copy.
    func save(_ data: Data, to output: URL) throws {
        guard output.isFileURL, output.pathExtension.lowercased() == url.pathExtension else { throw Failure.destination }
        try verify(data)
        let fm = FileManager.default
        let temp = try fm.url(for: .itemReplacementDirectory, in: .userDomainMask,
                              appropriateFor: output, create: true)
        defer { try? fm.removeItem(at: temp) }
        let staged = temp.appendingPathComponent(filename)
        try data.write(to: staged, options: .withoutOverwriting)
        let info: [String: Any] = [
            kLSQuarantineTypeKey as String: kLSQuarantineTypeWebDownload,
            kLSQuarantineDataURLKey as String: url
        ]
        try (staged as NSURL).setResourceValue(info, forKey: .quarantinePropertiesKey)
        try verify(Data(contentsOf: staged))
        try fm.moveItem(at: staged, to: output)
    }
}

@MainActor final class DesktopChannel {
    private let build: Int
    private let publish: ([String: Any]) -> Void
    private var work: Task<Void, Never>?
    private var ticket = 0
    private var latest: DesktopRelease?
    private var downloaded: Data?
    private var stage = "idle"
    private var progress = 0

    init(build: Int, publish: @escaping ([String: Any]) -> Void) {
        self.build = build
        self.publish = publish
        present()
    }
    private func present() {
        var model: [String: Any] = ["product":"mac", "stage":stage, "progress":progress]
        if let latest {
            model["build"] = latest.build
            model["version"] = latest.version
            model["bytes"] = latest.size
        }
        publish(model)
    }
    func cancel() {
        guard work != nil || downloaded != nil else { return }
        ticket += 1
        work?.cancel()
        work = nil
        downloaded = nil
        stage = (latest?.build ?? 0) > build ? "found" : "idle"
        present()
    }
    func start(download: Bool) {
        guard work == nil, build > 0 else { return }
        if download {
            guard let latest, latest.build > build, stage == "found" else { return }
        } else { latest = nil }
        ticket += 1
        let token = ticket
        let choice = latest
        downloaded = nil
        stage = download ? "downloading" : "checking"
        progress = 0
        work = Task {
            do {
                if let choice {
                    let bytes = try await choice.download(current: build) { [weak self = self] value in
                        Task { @MainActor in
                            guard let self, token == self.ticket, self.stage == "downloading",
                                  value > self.progress else { return }
                            self.progress = value
                            self.present()
                        }
                    }
                    guard ticket == token else { return }
                    downloaded = bytes
                    progress = 100
                    stage = "verified"
                } else {
                    let release = try await DesktopRelease.check()
                    guard ticket == token else { return }
                    latest = release
                    stage = release.build > build ? "found" : release.build == build ? "current" : "ahead"
                }
            } catch {
                guard ticket == token else { return }
                switch error {
                case DesktopRelease.Failure.rate: stage = "rate"
                case DesktopRelease.Failure.network, is URLError: stage = "network"
                default: stage = "invalid"
                }
            }
            work = nil
            present()
        }
        present()
    }
    func save(english: Bool) {
        guard work == nil, let latest, let data = downloaded, ["verified","saveError"].contains(stage) else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = latest.filename
        panel.message = english ? "Save the verified download under a new name. Quit the app before replacing it." :
            "保存校验通过的安装包，请使用新文件名。替换应用前先退出当前版本。"
        let token = ticket
        guard panel.runModal() == .OK, token == ticket else { return }
        do {
            guard let url = panel.url else { throw DesktopRelease.Failure.destination }
            try latest.save(data, to: url)
            downloaded = nil
            stage = "saved"
            NSWorkspace.shared.activateFileViewerSelecting([url])
        } catch { stage = "saveError" }
        present()
    }
}
