// Test executable only. Never use the user's source preferences or system trust.
@MainActor private let fixtureOrigin = ProcessInfo.processInfo.environment["FOVEA_TEST_ORIGIN"]!
@MainActor private let fixtureTLS: LocalTLS = {
    let url = URL(string: fixtureOrigin)!
    precondition(url.scheme == "https" && url.host == "127.0.0.1")
    let der = URL(fileURLWithPath: ProcessInfo.processInfo.environment["FOVEA_TEST_TLS"]!)
    return try! LocalTLS(der, url.port!)
}()

@MainActor private var decisions: Int32 = 0

@_cdecl("fovea_test_decisions")
@MainActor public func testDecisions() -> Int32 { decisions }

// Exercise the real review checks and alert content. Only the modal answer
// is simulated, on a window that can reach only the fixture's update socket.
@MainActor private func fixtureResponse(_ alert: NSAlert, _ package: UpdatePackage) -> NSApplication.ModalResponse {
    let env = ProcessInfo.processInfo.environment
    precondition(alert.buttons.count == 3 && alert.buttons[0].keyEquivalent == "\r")
    precondition(alert.informativeText.contains("候选版"))
    precondition(alert.informativeText.contains(package.digest))
    precondition(package.digest == env["FOVEA_TEST_HASH"] && String(package.build) == env["FOVEA_TEST_BUILD"])
    precondition(decisions < 2)
    decisions += 1
    return decisions == 1 ? .alertFirstButtonReturn : .alertSecondButtonReturn
}
