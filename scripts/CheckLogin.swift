// SPDX-License-Identifier: MPL-2.0

import CryptoKit
import Foundation

struct Credentials {
    var username = ""
    var password = ""
}

@MainActor
final class Keychain {
    var saved: Credentials? = Credentials(username: "Test", password: " synthetic ")
    func load() throws -> Credentials? { saved }
    func save(_ credentials: Credentials) throws { saved = credentials }
    func remove() throws { saved = nil }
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
        precondition(returning.canSignOut && keychain.saved != nil)
        returning.signOut()
        while case .signingOut = returning.phase { await Task.yield() }
        precondition(keychain.saved == nil && fixture.logouts == 1)
        precondition(!returning.canSignOut && returning.credentials.username.isEmpty)
        print("Unavailable, changed identifier, saved login, both requests and sign-out passed.")
    }

    static func finish(_ signIn: SignIn) async {
        while signIn.isConnecting { await Task.yield() }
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
