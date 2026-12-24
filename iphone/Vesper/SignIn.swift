// SPDX-License-Identifier: MPL-2.0

import Foundation
import Observation

/// Losing the connection leaves the account signed in.
struct Disconnected: LocalizedError {
    let link: SignIn.Link
    var errorDescription: String? { link.message }
}

@MainActor @Observable
final class SignIn {
    enum Exit { case cancelled, signOut }
    typealias Logout = @MainActor (Exit) async -> Void
    typealias Login = @MainActor (Credentials, _ reconnecting: Bool) async throws -> Logout

    /// The network side of a signed-in account.
    enum Link: Equatable {
        case online, reconnecting
        case interrupted(String)
        case ended(String)

        var message: String? {
            switch self {
            case .online, .reconnecting: nil
            case .interrupted(let message), .ended(let message): message
            }
        }
    }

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
    private(set) var link = Link.online
    var isActive = false {
        didSet {
            guard isActive, !oldValue else { return }
            if case .starting = phase { start() } else { recover() }
        }
    }
    private var recoverAgain = false
    private var savedAccount: String?
    private var closeSession: Logout?
    private let keychain: Keychain
    private let login: Login?
    private let resume: (@MainActor (SavedSession) -> Logout?)?
    private let saveLogin: (@MainActor (Credentials) throws -> Void)?
    private let cancelLogin: (@MainActor () -> Void)?

    #if !COVE_DEVICE
    init() {
        keychain = Keychain()
        login = nil
        resume = nil
        saveLogin = nil
        cancelLogin = nil
        phase = .unavailable
    }
    #endif

    init(keychain: Keychain, login: @escaping Login,
         resume: (@MainActor (SavedSession) -> Logout?)? = nil,
         saveLogin: (@MainActor (Credentials) throws -> Void)? = nil,
         cancelLogin: (@MainActor () -> Void)? = nil) {
        self.saveLogin = saveLogin
        self.keychain = keychain
        self.login = login
        self.resume = resume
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
            if saved.signedOut {
                phase = .ready
            } else if let session = saved.session, session.accepted, let logout = resume?(session) {
                closeSession = logout
                phase = .signedIn(warning: nil)
                reconnect(saved.login)
            } else {
                connect(saved.login)
            }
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
        switch phase {
        case .connecting: break
        case .signedIn where link == .reconnecting: break
        default: return
        }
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
                logout = try await login(submitted, false)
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
            accept(submitted, logout)
        }
    }

    private func accept(_ submitted: Credentials, _ logout: @escaping Logout) {
        closeSession = logout
        credentials = Credentials()
        link = .online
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

    private func reconnect(_ saved: Credentials) {
        guard let login else { return }
        link = .reconnecting
        recoverAgain = false
        Task {
            guard case .signedIn = phase else { return }
            do {
                let logout = try await login(saved, true)
                switch phase {
                case .signedIn: accept(saved, logout)
                case .cancelling:
                    await logout(.cancelled)
                    phase = .ready
                default: break
                }
            } catch {
                switch phase {
                case .signedIn: failed(error)
                case .cancelling: phase = .ready
                default: break
                }
            }
        }
    }

    private func failed(_ error: Error) {
        guard let lost = error as? Disconnected else {
            offer(savedAccount)
            phase = .failed(error.localizedDescription)
            return
        }
        link = lost.link
        if recoverAgain { recover() }
    }

    func connectionLost(_ link: Link) {
        guard case .signedIn = phase else { return }
        self.link = link
        recover()
    }

    /// Try once more after losing the connection, returning to the app or regaining the network.
    func recover() {
        guard isActive, savedAccount != nil else { return }
        switch link {
        case .interrupted: retry()
        case .reconnecting: recoverAgain = true
        case .online, .ended: break
        }
    }

    func retry() {
        guard case .signedIn = phase, link.message != nil else { return }
        do {
            guard savedAccount != nil, let saved = try keychain.load() else {
                phase = .failed("Log in again to reconnect.")
                return
            }
            reconnect(saved.login)
        } catch {
            link = .interrupted("Couldn’t read your saved login. Unlock your iPhone and try again.")
        }
    }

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
