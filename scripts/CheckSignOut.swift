// SPDX-License-Identifier: MPL-2.0

import Foundation

struct LoginFailure: Error {
    init(_ message: String) {}
}

struct LoginAttempt {
    let device = Data()
    let remember = true
    let usedTrust = false
    let session: SavedSession? = nil
}

@MainActor
enum LoginService {
    case local(https: Bool)
    var keychain: Keychain { fatalError("This check never opens the Keychain") }

    func begin(_ store: OpaquePointer, _ credentials: Credentials, reconnecting: Bool) throws -> LoginAttempt {
        precondition(vesper_login(store, credentials.username, credentials.password, false, "", reconnecting))
        return LoginAttempt()
    }

    func resume(_ store: OpaquePointer, _ directory: String, _ saved: SavedSession) -> Bool { false }
}

@main @MainActor
struct CheckSignOut {
    static func main() async {
        let chats = Chats()
        let account = Credentials(username: "Ada Resident", password: "synthetic")
        let login = Task { try? await chats.connect(account, service: .local(https: false), reconnecting: true) }
        while !chats.isOpen { await Task.yield() }
        // No server is running. Let the login fail before anything polls for the result.
        block()
        let late = Task {
            try await Task.sleep(for: .seconds(5))
            fatalError("Signing out never finished")
        }
        _ = await chats.signOut()
        await login.value
        late.cancel()
        print("Signing out finished after a login that had already failed.")
    }

    private static func block() { sleep(1) }
}
