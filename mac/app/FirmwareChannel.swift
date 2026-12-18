import Foundation
import CryptoKit

// The directory and track come from native settings. No URL, key or command
// from the response is used for navigation or device access.
struct FirmwareChannel {
    static let githubDirectory = "https://raw.githubusercontent.com/jackerjay/fovea-adv-firmware/refs/heads/codex/updates"
    enum Failure: Error { case source, response, oversized, manifest, replay, package }
    enum Track: String { case tested, preview }

    let directory: URL
    let track: Track
    let key: URL

    init(source: String, track: Track, key: URL) throws {
        guard source.utf8.count <= 1024, let url = URL(string: source, encodingInvalidCharacters: false),
              url.scheme == "https", let host = url.host, !host.isEmpty,
              url.user == nil, url.password == nil, url.query == nil, url.fragment == nil,
              (1...65535).contains(url.port ?? 443),
              url.path(percentEncoded: true).utf8.allSatisfy({ byte in
                  (48...57).contains(byte) || (65...90).contains(byte) || (97...122).contains(byte)
                      || [45, 46, 47, 95, 126].contains(byte)
              }), !url.pathComponents.contains(".."), !url.pathComponents.contains(".")
        else { throw Failure.source }
        self.directory = url
        self.track = track
        self.key = key
    }

    private static func sha(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    // Exact envelope produced by firmware/channel.py. Re-encoding also excludes
    // duplicate JSON keys, unknown fields and ambiguous numeric representations.
    struct Release: Codable, Equatable {
        let board, channel, keyID, layout, licenseSHA256, notesSHA256: String
        let package, packageSHA256, sha256, version, zipSHA256: String
        let build, schema, size, zipSize, protocolVersion: Int
        enum CodingKeys: String, CodingKey {
            case board, channel, keyID, layout, licenseSHA256, notesSHA256, package,
                 packageSHA256, sha256, version, zipSHA256, build, schema, size, zipSize
            case protocolVersion = "protocol"
        }

        fileprivate var valid: Bool {
            let numbers = version.split(separator: ".", omittingEmptySubsequences: false).compactMap { UInt8($0) }
            return numbers.count == 3 && numbers.map(String.init).joined(separator: ".") == version &&
                package == "Fovea-ADV-\(version).fadv" && board == "Cardputer-ADV" && layout == "default_8MB" &&
                schema == 1 && protocolVersion == 1 && (1...Int(UInt32.max)).contains(build) &&
                (257...0x330000).contains(size) && (1...0x400000).contains(zipSize) &&
                [licenseSHA256, notesSHA256, packageSHA256, sha256, zipSHA256].allSatisfy {
                    $0.utf8.count == 64 && $0.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
                }
        }

        // One high-water mark per signer and track, including across source changes.
        func remember(in defaults: UserDefaults) throws {
            let name = "firmwareRelease.\(keyID).\(channel)"
            if let prior = defaults.dictionary(forKey: name), let last = prior["build"] as? Int {
                guard build > last || (build == last && prior["digest"] as? String == packageSHA256)
                else { throw Failure.replay }
                if build == last { return }
            }
            defaults.set(["build": build, "digest": packageSHA256], forKey: name)
        }
    }
    private struct Envelope: Codable { let signature: String; let signed: Release }

    func verify(_ bytes: Data) throws -> Release {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        let der = try Data(contentsOf: key)
        let signer = try P256.Signing.PublicKey(derRepresentation: der)
        guard bytes.count <= 16384, let env = try? JSONDecoder().decode(Envelope.self, from: bytes),
              try encoder.encode(env) + Data([10]) == bytes, env.signed.valid,
              env.signed.channel == track.rawValue, env.signed.keyID == Self.sha(der).prefix(16),
              let signature = Data(base64Encoded: env.signature), signature.base64EncodedString() == env.signature,
              let sig = try? P256.Signing.ECDSASignature(derRepresentation: signature),
              signer.isValidSignature(sig, for: try Data("Fovea ADV firmware channel v1\0".utf8) + encoder.encode(env.signed))
        else { throw Failure.manifest }
        return env.signed
    }

    // Deliberately no redirect following, cookies, URL credentials or persistent cache.
    class SameURL: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
        func urlSession(_ session: URLSession, task: URLSessionTask,
                        willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                        completionHandler: @escaping (URLRequest?) -> Void) { completionHandler(nil) }
    }

    static func session(delegate: SameURL = SameURL()) -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.httpCookieStorage = nil
        config.httpShouldSetCookies = false
        config.urlCredentialStorage = nil
        config.urlCache = nil
        config.timeoutIntervalForRequest = 15
        config.timeoutIntervalForResource = 90
        return URLSession(configuration: config, delegate: delegate, delegateQueue: nil)
    }

    private func get(_ url: URL, session: URLSession, limit: Int, exact: Bool = false,
                     progress: @Sendable (Int) -> Void = { _ in }) async throws -> Data {
        try Task.checkCancellation()
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
        request.setValue("identity", forHTTPHeaderField: "Accept-Encoding")
        let (stream, response) = try await session.bytes(for: request)
        var complete = false
        defer { if !complete { stream.task.cancel() } }
        guard let http = response as? HTTPURLResponse, http.statusCode == 200,
              http.url == url, (http.value(forHTTPHeaderField: "Content-Encoding") ?? "identity").lowercased() == "identity"
        else { throw Failure.response }
        let size = http.expectedContentLength
        guard size <= limit, !exact || size < 0 || size == limit else { throw Failure.oversized }
        var data = Data()
        data.reserveCapacity(limit)
        for try await byte in stream {
            guard data.count < limit else { throw Failure.oversized }
            data.append(byte)
            if data.count % 32768 == 0 {
                try Task.checkCancellation()
                progress(min(99, data.count * 100 / limit))
            }
        }
        try Task.checkCancellation()
        guard !data.isEmpty, !exact || data.count == limit, size < 0 || size == data.count
        else { throw Failure.response }
        complete = true
        return data
    }

    func check(session: URLSession) async throws -> Release {
        let url = directory.appendingPathComponent(track.rawValue + ".json")
        return try verify(await get(url, session: session, limit: 16384))
    }

    func download(_ release: Release, current: Int, session: URLSession,
                  progress: @Sendable (Int) -> Void) async throws -> UpdatePackage {
        guard release.valid, release.channel == track.rawValue else { throw Failure.manifest }
        guard current > 0, release.build > current else { throw UpdatePackage.Invalid.older }
        let folder = "firmware-v\(release.version)-\(release.build)"
        let url = directory.appendingPathComponent(folder).appendingPathComponent(release.package)
        let bytes = try await get(url, session: session, limit: release.size + 128, exact: true, progress: progress)
        guard Self.sha(bytes) == release.packageSHA256,
              let pkg = try? UpdatePackage(bytes: bytes, key: key, current: current),
              pkg.version == release.version, pkg.build == release.build,
              Self.sha(pkg.data.dropFirst(128)) == release.sha256 else { throw Failure.package }
        return pkg
    }
}
