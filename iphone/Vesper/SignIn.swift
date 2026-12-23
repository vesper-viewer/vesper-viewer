// SPDX-License-Identifier: MPL-2.0

import Foundation
import Observation

@MainActor @Observable
final class SignIn {
    enum Exit { case background, cancelled, signOut }
    typealias Logout = @MainActor (Exit) async -> Void
    typealias Login = @MainActor (Credentials) async throws -> Logout

    enum Phase {
        case unavailable, starting, ready, connecting, cancelling, failed(String)
        case signedIn(Logout, warning: String?)
        case goingOffline, signingOut
    }

    var credentials = Credentials()
    private(set) var phase: Phase
    private var operation: Task<Void, Never>?
    private var active = false
    private var savedLogin = false
    private let keychain: Keychain
    private let login: Login?
    private let cancelLogin: (@MainActor () -> Void)?

    init(keychain: Keychain = Keychain(), login: Login?, cancelLogin: (@MainActor () -> Void)? = nil) {
        self.keychain = keychain
        self.login = login
        self.cancelLogin = cancelLogin
        phase = login == nil ? .unavailable : .starting
    }

    var isConnecting: Bool {
        switch phase {
        case .connecting, .cancelling: true
        default: false
        }
    }

    var canSubmit: Bool {
        switch phase {
        case .ready, .failed:
            !credentials.username.allSatisfy(\.isWhitespace) && !credentials.password.isEmpty
        default: false
        }
    }

    func start() {
        guard case .starting = phase else { return }
        do {
            guard let saved = try keychain.load() else {
                phase = .ready
                return
            }
            credentials.username = saved.username
            connect(saved)
        } catch {
            phase = .failed("Couldn’t read your saved login. Log in again.")
        }
    }

    func submit() {
        guard canSubmit else { return }
        connect(credentials)
    }

    func cancel() {
        guard case .connecting = phase else { return }
        phase = .cancelling
        credentials = Credentials()
        cancelLogin?()
    }

    private func connect(_ submitted: Credentials) {
        guard let login else { return }
        phase = .connecting
        operation = Task {
            guard case .connecting = phase else {
                phase = .ready
                return
            }
            let logout: Logout
            do {
                logout = try await login(submitted)
            } catch {
                if case .cancelling = phase {
                    phase = .ready
                } else {
                    phase = .failed(error.localizedDescription)
                }
                return
            }
            if case .cancelling = phase {
                await logout(.cancelled)
                phase = .ready
                return
            }
            credentials = Credentials()
            do {
                try keychain.save(submitted)
                savedLogin = true
                phase = .signedIn(logout, warning: nil)
            } catch {
                savedLogin = false
                phase = .signedIn(logout, warning: "Couldn’t save your login on this iPhone.")
            }
        }
    }

    #if COVE_PROOF
    func setActive(_ active: Bool) {
        self.active = active
        if active { start() }
    }

    func background() -> Task<Void, Never>? {
        active = false
        switch phase {
        case .signedIn(let logout, _):
            phase = .goingOffline
            operation = Task {
                await logout(.background)
                // A quick return can arrive before the region finishes closing.
                phase = savedLogin ? .starting : .ready
                if active { start() }
            }
        case .connecting:
            cancel()
        case .goingOffline, .cancelling, .signingOut:
            break
        default:
            return nil
        }
        return operation
    }
    #endif

    func signOut() {
        guard case .signedIn(let logout, _) = phase else { return }
        do {
            try keychain.remove()
        } catch {
            phase = .signedIn(logout, warning: "Couldn’t remove your saved login. Try signing out again.")
            return
        }
        phase = .signingOut
        operation = Task {
            await logout(.signOut)
            phase = .ready
        }
    }
}
