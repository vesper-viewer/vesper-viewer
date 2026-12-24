// SPDX-License-Identifier: MPL-2.0

import Foundation
import Observation

@MainActor @Observable
final class SignIn {
    enum Exit { case cancelled, signOut }
    typealias Logout = @MainActor (Exit) async -> Void
    typealias Login = @MainActor (Credentials) async throws -> Logout

    enum Phase {
        #if !COVE_DEVICE
        case unavailable
        #endif
        case starting, ready, connecting, cancelling, failed(String)
        case signedIn(warning: String?)
        case signingOut
    }

    var credentials = Credentials()
    private(set) var phase: Phase
    private var savedAccount: String?
    private var closeSession: Logout?
    private let keychain: Keychain
    private let login: Login?
    private let saveLogin: (@MainActor (Credentials) throws -> Void)?
    private let cancelLogin: (@MainActor () -> Void)?

    #if !COVE_DEVICE
    init() {
        keychain = Keychain()
        login = nil
        saveLogin = nil
        cancelLogin = nil
        phase = .unavailable
    }
    #endif

    init(keychain: Keychain, login: @escaping Login,
         saveLogin: (@MainActor (Credentials) throws -> Void)? = nil,
         cancelLogin: (@MainActor () -> Void)? = nil) {
        self.saveLogin = saveLogin
        self.keychain = keychain
        self.login = login
        self.cancelLogin = cancelLogin
        phase = .starting
    }

    var isConnecting: Bool {
        switch phase {
        case .connecting, .cancelling: true
        default: false
        }
    }

    var usesSavedPassword: Bool {
        credentials.password.isEmpty && credentials.username == savedAccount
    }

    var canForget: Bool {
        switch phase {
        case .ready, .failed: savedAccount != nil
        default: false
        }
    }

    var canSubmit: Bool {
        switch phase {
        case .ready, .failed:
            usesSavedPassword
                || !credentials.username.allSatisfy(\.isWhitespace) && !credentials.password.isEmpty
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
            offer(saved.login.username)
            if saved.signedOut { phase = .ready }
            else { connect(saved.login) }
        } catch {
            phase = .failed("Couldn’t read your saved login. Log in again.")
        }
    }

    func submit() {
        guard canSubmit else { return }
        guard usesSavedPassword else {
            connect(credentials)
            return
        }
        guard let saved = try? keychain.load() else {
            phase = .failed("Couldn’t read your saved login. Log in again.")
            return
        }
        connect(saved.login)
    }

    private func offer(_ account: String?) {
        savedAccount = account
        credentials = Credentials(username: account ?? "")
    }

    func cancel() {
        guard case .connecting = phase else { return }
        phase = .cancelling
        offer(savedAccount)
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
                await logout(.cancelled)
                phase = .ready
                return
            }
            closeSession = logout
            credentials = Credentials()
            do {
                if let saveLogin { try saveLogin(submitted) }
                else { try keychain.save(submitted) }
                savedAccount = submitted.username
                phase = .signedIn(warning: nil)
            } catch {
                savedAccount = nil
                phase = .signedIn(warning: "Couldn’t save your login on this iPhone.")
            }
        }
    }

    #if COVE_PROOF || COVE_DEVICE
    func connectionLost() {
        guard case .signedIn = phase, savedAccount != nil else { return }
        phase = .starting
    }
    #endif

    func signOut() {
        guard case .signedIn = phase else { return }
        do {
            offer(try keychain.signOut())
            endSession(.ready)
        } catch {
            offer(savedAccount)
            endSession(.failed("Couldn’t update your saved login. Vesper may log in when you reopen it."))
        }
    }

    func forget() {
        guard canForget else { return }
        do {
            try keychain.remove()
        } catch {
            phase = .failed("Couldn’t forget your saved login. Try again.")
            return
        }
        offer(nil)
        endSession(.ready)
    }

    private func endSession(_ next: Phase) {
        phase = .signingOut
        Task {
            await closeSession?(.signOut)
            closeSession = nil
            phase = next
        }
    }
}
