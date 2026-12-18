import Foundation

@main
struct Test {
    static func main() throws {
        let input = URL(fileURLWithPath: CommandLine.arguments[1])
        let key = URL(fileURLWithPath: CommandLine.arguments[2])
        let version = CommandLine.arguments[3]
        let target = Int(CommandLine.arguments[4])!
        let package = try UpdatePackage(url: input, key: key, current: target-1)
        let testURL = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".fadv")
        defer { try? FileManager.default.removeItem(at: testURL) }
        precondition(package.version == version && package.build == target)
        for i in [0, 8, 16, 52, 67, 127, 1024, package.data.count-1] {
            var changed = package.data
            changed[i] ^= 1
            try changed.write(to: testURL)
            if (try? UpdatePackage(url: testURL, key: key, current: 1)) != nil { fatalError("Tampering accepted") }
        }
        if (try? UpdatePackage(url: input, key: key, current: package.build)) != nil { fatalError("Replay accepted") }
        print("Native P-256 signature, payload, target, replay, 8 tamper cases OK", version, target)
    }
}
