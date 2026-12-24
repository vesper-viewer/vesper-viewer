// SPDX-License-Identifier: MPL-2.0

import CryptoKit
import Foundation

struct Credentials {
    var username = ""
    var password = ""
}

struct SavedSession {
    var avatar = "synthetic avatar"
    var accepted = true
}

@MainActor
final class Keychain {
    struct Locked: Error {}
    var saved: Credentials? = Credentials(username: "Test", password: " synthetic ")
    var signedOut = false
    var locked = false
    var session: SavedSession?
    func load() throws -> (login: Credentials, signedOut: Bool, session: SavedSession?)? {
        if locked { throw Locked() }
        return saved.map { ($0, signedOut, session) }
    }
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
        switch phase {
        case .signingOut: true
        case .signedIn: link == .reconnecting
        default: isConnecting
        }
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
        returning.connectionLost(.interrupted("Lost"))
        precondition(returning.link == .interrupted("Lost"))
        fixture.vendor = UUID()
        returning.isActive = true
        await finish(returning)
        guard case .signedIn = returning.phase else { fatalError("Expected new login") }
        precondition(fixture.requests == 2 && returning.link == .online)
        await recoverOnlyFromTemporaryFailures(returning, fixture, keychain)
        fixture.failures = [Refused()]
        returning.connectionLost(.interrupted("Lost"))
        await finish(returning)
        guard case .failed = returning.phase else { fatalError("Expected a refused login") }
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
        precondition(fixture.requests == 6 && offline.canSubmit && offline.usesSavedPassword)
        offline.credentials.username = "Other"
        precondition(!offline.canSubmit)
        offline.credentials.username = "Test"
        fixture.vendor = UUID()
        offline.submit()
        await finish(offline)
        guard case .signedIn = offline.phase else { fatalError("Expected one-tap login") }
        precondition(fixture.requests == 7 && !keychain.signedOut)
        keychain.locked = true
        offline.signOut()
        await finish(offline)
        guard case .failed(let warning) = offline.phase else { fatalError("Expected a warning") }
        precondition(warning.contains("may log in") && fixture.logouts == 2)

        keychain.locked = false
        fixture.vendor = UUID()
        offline.submit()
        await finish(offline)
        fixture.failures = [Refused()]
        offline.isActive = true
        offline.connectionLost(.interrupted("Lost"))
        await finish(offline)
        offline.forget()
        await finish(offline)
        precondition(keychain.saved == nil && fixture.logouts == 3)
        precondition(!offline.canForget && offline.credentials.username.isEmpty)
        await reopenBeforeConnecting()
        await stayOfflineAfterSignOut()
        await hideChatsUntilAccepted()
        print("Identifier changes, requests, sign-out, one-tap login, forgetting, recovery, offline launch and withheld chats passed.")
    }

    struct Refused: Error {}

    static func recoverOnlyFromTemporaryFailures(
        _ signIn: SignIn, _ fixture: Environment, _ keychain: Keychain
    ) async {
        let down = Disconnected(link: .interrupted("Still down"))
        // One attempt per loss, then wait for a reason to try again.
        fixture.failures = [down, down, down]
        signIn.connectionLost(.interrupted("Lost"))
        await finish(signIn)
        precondition(fixture.failures.count == 2 && signIn.link == down.link)
        signIn.isActive = false
        signIn.recover()
        precondition(signIn.link == down.link)
        signIn.isActive = true
        await finish(signIn)
        precondition(fixture.failures.count == 1 && signIn.link == down.link)
        // The network can return while an attempt that already missed it is failing.
        signIn.retry()
        signIn.recover()
        fixture.vendor = UUID()
        await finish(signIn)
        precondition(fixture.failures.isEmpty && signIn.link == .online && fixture.requests == 3)
        fixture.vendor = nil
        signIn.connectionLost(.interrupted("Lost"))
        await finish(signIn)
        guard case .signedIn = signIn.phase, case .interrupted(let message) = signIn.link else {
            fatalError("Expected to stay signed in without an identifier")
        }
        precondition(message.contains("try again"))
        keychain.locked = true
        signIn.retry()
        guard case .signedIn = signIn.phase, case .interrupted = signIn.link else {
            fatalError("Expected to stay signed in with a locked Keychain")
        }
        keychain.locked = false
        // A login the service declines, or removal by the region, waits for the person.
        for (waiting, requests) in [("Declined", 4), ("Removed", 5)] {
            let ended = SignIn.Link.ended(waiting)
            if waiting == "Declined" {
                fixture.failures = [Disconnected(link: ended)]
                signIn.connectionLost(.interrupted("Lost"))
                signIn.recover()
                await finish(signIn)
                precondition(fixture.failures.isEmpty)
            } else {
                signIn.connectionLost(ended)
            }
            signIn.isActive = false
            signIn.isActive = true
            signIn.recover()
            for _ in 0..<10 { await Task.yield() }
            guard case .signedIn = signIn.phase, signIn.link == ended, fixture.requests == requests - 1 else {
                fatalError("Expected to wait after \(waiting)")
            }
            fixture.vendor = UUID()
            signIn.retry()
            await finish(signIn)
            precondition(signIn.link == .online && fixture.requests == requests && fixture.logouts == 0)
        }
    }

    static func reopenBeforeConnecting() async {
        for end in ["sign out", "cancel", "connect"] {
            let keychain = Keychain()
            keychain.session = SavedSession()
            let fixture = Environment()
            fixture.vendor = UUID()
            fixture.holding = true
            var opened = [String]()
            var closed = 0
            let signIn = SignIn(keychain: keychain, login: fixture.login, resume: { session in
                opened.append(session.avatar)
                return { _ in closed += 1 }
            }, cancelLogin: { fixture.failures = [Refused()] })
            signIn.isActive = true
            guard case .signedIn = signIn.phase, signIn.link == .reconnecting else {
                fatalError("Expected chats before a connection")
            }
            precondition(opened == ["synthetic avatar"] && fixture.requests == 0)
            await Task.yield()
            switch end {
            case "sign out": signIn.signOut()
            case "cancel": signIn.cancel()
            default: break
            }
            fixture.holding = false
            await finish(signIn)
            for _ in 0..<10 { await Task.yield() }
            switch end {
            case "sign out":
                guard case .ready = signIn.phase else { fatalError("Expected sign-out") }
                precondition(keychain.signedOut && closed == 1)
            case "cancel":
                guard case .ready = signIn.phase else { fatalError("Expected cancellation") }
                precondition(!keychain.signedOut && closed == 0)
            default:
                guard case .signedIn = signIn.phase else { fatalError("Expected a connection") }
                precondition(signIn.link == .online && fixture.requests == 1)
            }
        }
    }

    static func stayOfflineAfterSignOut() async {
        for link in [SignIn.Link.online, .reconnecting, .interrupted("Lost"), .ended("Removed")] {
            let keychain = Keychain()
            keychain.session = SavedSession()
            let fixture = Environment()
            fixture.vendor = UUID()
            var opened = 0
            func launch() -> SignIn {
                SignIn(keychain: keychain, login: fixture.login, resume: { _ in
                    opened += 1
                    return { _ in }
                })
            }
            let signIn = launch()
            signIn.isActive = true
            await finish(signIn)
            precondition(signIn.link == .online && fixture.requests == 1 && opened == 1)
            switch link {
            case .online: break
            case .reconnecting:
                fixture.holding = true
                signIn.connectionLost(.interrupted("Lost"))
                await Task.yield()
            case .interrupted:
                fixture.failures = [Disconnected(link: link)]
                signIn.connectionLost(link)
                await finish(signIn)
            case .ended: signIn.connectionLost(link)
            }
            precondition(signIn.link == link)
            signIn.signOut()
            fixture.failures = [Refused()]
            fixture.holding = false
            for _ in 0..<10 { await Task.yield() }
            fixture.failures = []

            func tryToRecover(_ signIn: SignIn) async {
                signIn.isActive = false
                signIn.isActive = true
                signIn.connectionLost(.interrupted("Late"))
                signIn.recover()
                signIn.retry()
                signIn.start()
                for _ in 0..<10 { await Task.yield() }
                guard case .ready = signIn.phase else { fatalError("Expected to stay signed out after \(link)") }
                precondition(fixture.requests == 1 && opened == 1 && keychain.signedOut)
            }
            await tryToRecover(signIn)
            let relaunched = launch()
            await tryToRecover(relaunched)
            fixture.vendor = UUID()
            relaunched.submit()
            await finish(relaunched)
            guard case .signedIn = relaunched.phase else { fatalError("Expected one-tap login") }
            precondition(fixture.requests == 2 && !keychain.signedOut)
        }
    }

    static func hideChatsUntilAccepted() async {
        // Either the saved login or the history file can hold the refusal.
        for accepted in [false, true] {
            let keychain = Keychain()
            keychain.session = SavedSession(accepted: accepted)
            let fixture = Environment()
            fixture.vendor = UUID()
            fixture.failures = [Disconnected(link: .interrupted("Offline"))]
            let signIn = SignIn(keychain: keychain, login: fixture.login, resume: { _ in
                precondition(accepted, "Opened chats the service has not accepted")
                return nil
            })
            signIn.isActive = true
            guard case .connecting = signIn.phase else { fatalError("Expected a login") }
            await finish(signIn)
            guard case .failed("Offline") = signIn.phase else { fatalError("Expected the login form") }
            precondition(signIn.canSubmit && signIn.usesSavedPassword)
            signIn.submit()
            await finish(signIn)
            guard case .signedIn = signIn.phase else { fatalError("Expected a login") }
            precondition(fixture.requests == 1)
        }
    }

    static func finish(_ signIn: SignIn) async {
        while signIn.isBusy { await Task.yield() }
    }

    @MainActor
    final class Environment {
        var vendor: UUID?
        var requests = 0
        var logouts = 0
        var holding = false
        var failures = [Error]()
        private var previous: [UInt8]?

        func login(_ credentials: Credentials, reconnecting: Bool) async throws -> SignIn.Logout {
            while holding { await Task.yield() }
            if !failures.isEmpty { throw failures.removeFirst() }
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
