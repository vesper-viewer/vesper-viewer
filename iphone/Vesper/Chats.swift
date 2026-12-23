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
    let sender: Person?
    let text: String
    let timestamp: TimeInterval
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
}

struct Snapshot: Decodable {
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
    }

    #if COVE_PROOF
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
