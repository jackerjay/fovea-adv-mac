// Explicit online smoke test. No device, service, user defaults or installer.
import Foundation

@main struct GitHubChannelTest {
    static func main() async throws {
        guard CommandLine.arguments.count == 2, let current = Int(CommandLine.arguments[1]) else {
            throw FirmwareChannel.Failure.source
        }
        let source = FirmwareChannel.githubDirectory
        let key = URL(fileURLWithPath: "core/src/release.der")
        let client = try FirmwareChannel(source: source, track: .tested, key: key)
        let session = FirmwareChannel.session()
        defer { session.invalidateAndCancel() }
        let release = try await client.check(session: session)
        let package = try await client.download(release, current: current, session: session) { _ in }
        print("Verified", package.version, package.build, package.data.count, "bytes", release.packageSHA256)
        do {
            _ = try await client.download(release, current: package.build, session: session) { _ in }
            throw FirmwareChannel.Failure.replay
        } catch UpdatePackage.Invalid.older {
            print("Same build correctly rejected")
        }
    }
}
