// SPDX-License-Identifier: MPL-2.0

import CryptoKit
import Foundation

struct Credentials {
    var username = ""
    var password = ""
}

@MainActor
final class Keychain {
    struct Locked: Error {}
    var saved: Credentials? = Credentials(username: "Test", password: " synthetic ")
    var signedOut = false
    var locked = false
    func load() throws -> (login: Credentials, signedOut: Bool)? { saved.map { ($0, signedOut) } }
    func save(_ credentials: Credentials) throws { (saved, signedOut) = (credentials, false) }
    func signOut() throws -> String? {
        if locked { throw Locked() }
        signedOut = true
        return saved?.username
    }
    func remove() throws { saved = nil }
}

private extension SignIn {
    var isBusy: Bool {
        if case .signingOut = phase { true } else { isConnecting }
    }
}

@main @MainActor
struct CheckLogin {
    static func main() async {
        let keychain = Keychain()
        let fixture = Environment()
        let signIn = SignIn(keychain: keychain, login: fixture.login)
        signIn.start()
        await finish(signIn)
        guard case .failed(let message) = signIn.phase else { fatalError("Expected a retry") }
        precondition(message.contains("try again"))
        precondition(keychain.saved?.password == " synthetic " && fixture.requests == 0)

        let returning = SignIn(keychain: keychain, login: fixture.login)
        fixture.vendor = UUID()
        returning.start()
        await finish(returning)
        guard case .signedIn = returning.phase else { fatalError("Expected saved login") }
        returning.start()
        returning.start()
        precondition(fixture.requests == 1 && fixture.logouts == 0)
        returning.connectionLost()
        fixture.vendor = UUID()
        returning.start()
        await finish(returning)
        guard case .signedIn = returning.phase else { fatalError("Expected new login") }
        precondition(fixture.requests == 2)
        returning.connectionLost()
        fixture.vendor = nil
        returning.start()
        await finish(returning)
        guard case .failed = returning.phase else { fatalError("Expected failed reconnect") }
        precondition(returning.canForget && keychain.saved != nil)
        fixture.vendor = UUID()
        returning.submit()
        await finish(returning)
        returning.signOut()
        await finish(returning)
        precondition(keychain.saved?.password == " synthetic " && fixture.logouts == 1)
        precondition(returning.credentials.username == "Test" && returning.credentials.password.isEmpty)

        let offline = SignIn(keychain: keychain, login: fixture.login)
        offline.start()
        await finish(offline)
        guard case .ready = offline.phase else { fatalError("Expected to stay offline") }
        precondition(fixture.requests == 3 && offline.canSubmit && offline.usesSavedPassword)
        offline.credentials.username = "Other"
        precondition(!offline.canSubmit)
        offline.credentials.username = "Test"
        fixture.vendor = UUID()
        offline.submit()
        await finish(offline)
        guard case .signedIn = offline.phase else { fatalError("Expected one-tap login") }
        precondition(fixture.requests == 4 && !keychain.signedOut)
        keychain.locked = true
        offline.signOut()
        await finish(offline)
        guard case .failed(let warning) = offline.phase else { fatalError("Expected a warning") }
        precondition(warning.contains("may log in") && fixture.logouts == 2)

        keychain.locked = false
        fixture.vendor = UUID()
        offline.submit()
        await finish(offline)
        offline.connectionLost()
        fixture.vendor = nil
        offline.start()
        await finish(offline)
        offline.forget()
        await finish(offline)
        precondition(keychain.saved == nil && fixture.logouts == 3)
        precondition(!offline.canForget && offline.credentials.username.isEmpty)
        print("Identifier changes, requests, sign-out, one-tap login and forgetting passed.")
    }

    static func finish(_ signIn: SignIn) async {
        while signIn.isBusy { await Task.yield() }
    }

    @MainActor
    final class Environment {
        var vendor: UUID?
        var requests = 0
        var logouts = 0
        private var previous: [UInt8]?

        func login(_ credentials: Credentials) async throws -> SignIn.Logout {
            precondition(credentials.username == "Test" && credentials.password == " synthetic ")
            let id0 = try loginIdentifier(vendor)
            guard let vendor else { fatalError("Missing identifier accepted") }
            precondition(id0.count == 16 && id0 != previous)
            let input = "org.vesper-viewer.Vesper:id0:v1:" + vendor.uuidString.lowercased()
            let hex = SHA256.hash(data: Data(input.utf8)).map { String(format: "%02x", $0) }.joined()
            let expected = String(hex.prefix(32))
            precondition(vesper_check_id0(id0, expected))
            if let previous { precondition(!vesper_check_id0(previous, expected)) }
            previous = id0
            requests += 1
            return { _ in self.logouts += 1 }
        }
    }
}
