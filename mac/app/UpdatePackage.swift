import Foundation
import CryptoKit

// A .fadv package contains one signed application. It cannot specify addresses
// or supply a partition table, bootloader, trust anchor or script.
struct UpdatePackage {
    enum Invalid: Error { case package, older }
    let data: Data
    let version: String
    let build: Int
    let digest: String

    init(url: URL, key: URL, current: Int) throws {
        let values = try url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey, .isSymbolicLinkKey])
        guard url.isFileURL, url.pathExtension.lowercased() == "fadv",
              values.isRegularFile == true, values.isSymbolicLink != true,
              let size = values.fileSize, (385...(0x330000 + 128)).contains(size) else { throw Invalid.package }
        let raw = try Data(contentsOf: url)
        guard raw.count == size else { throw Invalid.package }
        try self.init(bytes: raw, key: key, current: current)
    }

    init(bytes: Data, key: URL, current: Int) throws {
        try self.init(bytes: bytes, publicKey: Data(contentsOf: key), current: current)
    }

    init(bytes: Data, publicKey der: Data, current: Int) throws {
        let size = bytes.count
        guard (385...(0x330000 + 128)).contains(size) else { throw Invalid.package }
        let raw = Data(bytes)
        func number(_ pos: Int) -> Int {
            (0..<4).reduce(0) { $0 | (Int(raw[pos + $1]) << (8 * $1)) }
        }
        guard raw.prefix(8) == Data("FADV8M01".utf8),
              number(12) == size - 128, raw[51] == 0, (8...72).contains(raw[52]),
              raw[128] == 0xe9, raw[140] == 9, raw[141] == 0,
              Data(SHA256.hash(data: raw.dropFirst(128))) == raw[16..<48] else { throw Invalid.package }
        let end = 53 + Int(raw[52])
        let signer = try P256.Signing.PublicKey(derRepresentation: der)
        let sig = try P256.Signing.ECDSASignature(derRepresentation: raw[53..<end])
        let info = Data([1, 16, 1, 4]) + raw[48..<52] + raw[8..<12]
        let image = raw.dropFirst(128)
        guard raw[end..<128].allSatisfy({ $0 == 0 }), signer.isValidSignature(sig, for: raw.prefix(52)),
              raw[151] == 1, Data(SHA256.hash(data: image.dropLast(32))) == image.suffix(32),
              image.range(of: der) != nil, image.range(of: info) != nil else {
            throw Invalid.package
        }
        guard current > 0, number(8) > current else { throw Invalid.older }
        data = raw
        version = raw[48..<51].map { String($0) }.joined(separator: ".")
        build = number(8)
        digest = SHA256.hash(data: raw).map { String(format: "%02x", $0) }.joined()
    }

    func stage() throws {
        let dir = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Caches/com.fovea.adv")
        let values = try dir.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
        guard values.isDirectory == true, values.isSymbolicLink != true else { throw Invalid.package }
        try data.write(to: dir.appendingPathComponent("update-" + digest), options: .atomic)
    }
}
