import Foundation
import Security

// Test target only. Restrict the in-memory test anchor to the local fixture
// listener; no Keychain modification or production trust override.
final class LocalTLS: FirmwareChannel.SameURL, @unchecked Sendable {
    let certificate: SecCertificate
    let port: Int
    init(_ url: URL, _ port: Int) throws {
        certificate = SecCertificateCreateWithData(nil, try Data(contentsOf: url) as CFData)!
        self.port = port
    }
    @objc func urlSession(_ session: URLSession, task: URLSessionTask, didReceive challenge: URLAuthenticationChallenge,
                          completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
        urlSession(session, didReceive: challenge, completionHandler: completionHandler)
    }
    @objc func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge,
                    completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
        let space = challenge.protectionSpace
        var issue: CFError?
        guard space.host == "127.0.0.1", space.port == port, let trust = space.serverTrust,
              SecTrustSetAnchorCertificates(trust, [certificate] as CFArray) == errSecSuccess,
              SecTrustSetAnchorCertificatesOnly(trust, true) == errSecSuccess,
              SecTrustEvaluateWithError(trust, &issue) else {
            FileHandle.standardError.write(Data("fixture TLS: \(String(describing: issue))\n".utf8))
            completionHandler(.cancelAuthenticationChallenge, nil)
            return
        }
        completionHandler(.useCredential, URLCredential(trust: trust))
    }
}
