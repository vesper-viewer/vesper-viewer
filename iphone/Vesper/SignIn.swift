// SPDX-License-Identifier: MPL-2.0

import Foundation
import Observation

@MainActor @Observable
final class SignIn {
    typealias Logout = @MainActor () async -> Void
    typealias Login = @MainActor (Credentials) async throws -> Logout

    enum Phase {
        case unavailable, starting, ready, connecting, cancelling, failed(String)
        case signedIn(Logout, warning: String?)
        case signingOut
    }

    var credentials = Credentials()
    private(set) var phase: Phase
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
        Task {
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
                await logout()
                phase = .ready
                return
            }
            credentials = Credentials()
            do {
                try keychain.save(submitted)
                phase = .signedIn(logout, warning: nil)
            } catch {
                phase = .signedIn(logout, warning: "Couldn’t save your login on this iPhone.")
            }
        }
    }

    func signOut() {
        guard case .signedIn(let logout, _) = phase else { return }
        do {
            try keychain.remove()
        } catch {
            phase = .signedIn(logout, warning: "Couldn’t remove your saved login. Try signing out again.")
            return
        }
        phase = .signingOut
        Task {
            await logout()
            phase = .ready
        }
    }
}
