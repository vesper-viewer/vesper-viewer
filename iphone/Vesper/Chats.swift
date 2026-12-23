// SPDX-License-Identifier: MPL-2.0

import Foundation
import Observation
import OSLog

struct Person: Decodable, Identifiable {
    let id: String
    let name: String

    var shortName: String {
        name.split(separator: " ").first.map(String.init) ?? name
    }
}

struct Friend: Decodable {
    let person: Person
    let online: Bool
}

struct Message: Decodable, Identifiable {
    let id: UInt64
    enum Source: String, Decodable {
        case sample, avatar, object, system, pending, acknowledged, unconfirmed
    }
    let source: Source
    let sender: Person?
    let text: String
    let timestamp: TimeInterval

    var preview: String {
        switch source {
        case .pending: "Sending · \(text)"
        case .unconfirmed: "Unconfirmed · \(text)"
        case .system: "System · \(text)"
        case .object: "Object · \(text)"
        default: sender == nil ? "You · \(text)" : text
        }
    }
}

struct Recent: Decodable {
    let peer: Person
    let last: Message
    let unread: Int
}

struct Conversation: Decodable {
    let peer: Person?
    let messages: [Message]
    var draft: String
    var error: String?
    let typing: [Person]
}

struct Connection: Decodable {
    let friendsAvailable: Bool
    let offlineUnconfirmed: Bool
    let region: String?
    let closed: Bool
    let warning: String?
    let profile: Profile?
}

struct Profile: Decodable {
    enum Status: String, Decodable { case loading, ready, unavailable }
    let id: String
    let status: Status
    let about: String?
    let bornOn: String?
}

struct Snapshot: Decodable {
    let connection: Connection?
    let friends: [Friend]
    let recent: [Recent]
    var active: Conversation?
}

@MainActor @Observable
final class Chats {
    private let store = vesper_create()
    private(set) var snapshot: Snapshot?

    init() {
        refresh()
    }

    isolated deinit {
        vesper_destroy(store)
    }

    private func refresh() {
        let json = String(cString: vesper_snapshot(store))
        do {
            snapshot = try JSONDecoder().decode(Snapshot.self, from: Data(json.utf8))
        } catch {
            Logger().error("Invalid chat snapshot: \(error)")
            snapshot = nil
        }
    }

    func open(_ peer: Person) {
        vesper_im(store, peer.id, peer.name)
        refresh()
    }

    func nearby() {
        vesper_nearby(store)
        refresh()
    }

    func close() {
        vesper_close(store)
        refresh()
    }

    func edit(_ draft: String) {
        draft.utf8CString.withUnsafeBytes { bytes in
            vesper_edit(store, bytes.bindMemory(to: UInt8.self).baseAddress!, bytes.count - 1)
        }
        snapshot?.active?.draft = draft
        snapshot?.active?.error = nil
    }

    #if COVE_PROOF
    private(set) var needsCode = false

    func connect(_ credentials: Credentials, https: Bool) async throws {
        guard !credentials.username.utf8.contains(0), !credentials.password.utf8.contains(0),
              vesper_login(store, credentials.username, credentials.password, https) else {
            throw LocalFailure("Enter a local username and password.")
        }
        refresh()
        while let connection = snapshot?.connection {
            if connection.closed {
                throw LocalFailure(connection.warning ?? "The local session ended.")
            }
            if connection.region != nil { return }
            await poll()
            needsCode = vesper_needs_code(store)
        }
        throw LocalFailure("Couldn’t read the local session.")
    }

    func verify(_ code: String) {
        if vesper_verify(store, code) { needsCode = false }
    }

    func cancelLogin() {
        vesper_logout(store)
        needsCode = false
    }

    func startInbox() {
        vesper_start_inbox(store)
        refresh()
    }

    func poll() async {
        try? await Task.sleep(for: .milliseconds(100))
        if vesper_poll(store) { refresh() }
    }

    func profile(_ message: Message?) {
        vesper_profile(store, message?.id ?? 0)
        refresh()
    }

    func send() {
        vesper_send(store)
        refresh()
    }

    func logout() async -> String? {
        vesper_logout(store)
        while snapshot?.connection?.closed == false {
            await poll()
        }
        return snapshot?.connection?.warning
    }

    convenience init(sample: String) {
        self.init()
        if sample == "empty" { return }
        if sample == "unavailable" {
            snapshot = nil
            return
        }
        vesper_sample(store, Int64(Date.now.timeIntervalSince1970), sample == "roster")
        refresh()
    }

    func previewReply() {
        vesper_preview_reply(store, Int64(Date.now.timeIntervalSince1970))
        refresh()
    }
    #endif
}
