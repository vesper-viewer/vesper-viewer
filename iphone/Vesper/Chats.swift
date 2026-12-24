// SPDX-License-Identifier: MPL-2.0

import CoreGraphics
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
    let resolved: Bool

    static func precedes(_ lhs: Friend, _ rhs: Friend) -> Bool {
        if lhs.online != rhs.online { return lhs.online }
        if lhs.resolved != rhs.resolved { return lhs.resolved }
        let order = lhs.person.name.localizedCaseInsensitiveCompare(rhs.person.name)
        return order == .orderedSame ? lhs.person.id < rhs.person.id : order == .orderedAscending
    }
}

struct Message: Decodable, Identifiable {
    let id: UInt64
    enum Source: String, Decodable {
        case sample, avatar, object, system, pending, acknowledged, unconfirmed, failed
    }
    let source: Source
    let sender: Person?
    let text: String
    let timestamp: TimeInterval
    let retry: UInt64?

    var delivery: String {
        switch source {
        case .pending: "Sending"
        case .acknowledged: "Received by region"
        case .unconfirmed: "Unconfirmed"
        case .failed: "Not sent"
        default: ""
        }
    }

    private var possessive: Bool {
        text.hasPrefix("/me's ") || text.hasPrefix("/me’s ")
    }

    var action: String? {
        guard text.hasPrefix("/me ") || possessive else { return nil }
        let rest = text.dropFirst(possessive ? 6 : 4).drop(while: { $0.isWhitespace })
        guard !rest.isEmpty else { return nil }
        if possessive {
            let owner = sender.map { "\($0.name)’s" } ?? "Your"
            return "\(owner) \(rest)"
        }
        return String(rest)
    }

    var previewPrefix: String {
        switch source {
        case .failed: "Not sent · "
        case .unconfirmed: "Unconfirmed · "
        case .system: "System · "
        case .object: "Object · "
        default: sender == nil && !(possessive && action != nil) ? "You · " : ""
        }
    }
}

struct Recent: Decodable {
    let peer: Person
    let last: Message
    let direct: Bool
    let unread: Int
}

struct Conversation: Decodable {
    let peer: Person?
    let messages: [Message]
    let earlier: Bool
    var draft: String
    var reading: UInt64?
    var error: String?
    let typing: [Person]
}

struct Connection: Decodable {
    enum End: String, Decodable { case interrupted, ended, refused }
    let avatar: String?
    let friendsAvailable: Bool
    let offlineUnconfirmed: Bool
    let region: String?
    let end: End?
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
    var friends: [Friend]
    let recent: [Recent]
    let unread: Int
    let more: Bool
    let historyWarning: String?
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
            var next = try JSONDecoder().decode(Snapshot.self, from: Data(json.utf8))
            next.friends.sort(by: Friend.precedes)
            snapshot = next
        } catch {
            Logger().error("Invalid chat snapshot")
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

    func earlier() {
        vesper_earlier(store)
        refresh()
    }

    func moreChats() {
        vesper_more_chats(store)
        refresh()
    }

    func close() {
        vesper_close(store)
        refresh()
    }

    func edit(_ draft: String, in conversation: Conversation) {
        guard current(conversation) != nil else { return }
        let saved = draft.utf8CString.withUnsafeBytes { bytes in
            vesper_edit(store, bytes.bindMemory(to: UInt8.self).baseAddress!, bytes.count - 1)
        }
        snapshot?.active?.draft = draft
        snapshot?.active?.error = nil
        warn(saved)
    }

    func read(to message: UInt64?, in conversation: Conversation) {
        guard let active = current(conversation), !active.messages.isEmpty else { return }
        let place = message == active.messages.last?.id ? nil : message
        guard place != active.reading else { return }
        let saved = vesper_reading(store, place ?? 0)
        snapshot?.active?.reading = place
        warn(saved)
    }

    /// A view can still report on its conversation after another one opens.
    private func current(_ conversation: Conversation) -> Conversation? {
        snapshot?.active.flatMap { $0.peer?.id == conversation.peer?.id ? $0 : nil }
    }

    private func warn(_ saved: Bool) {
        if !saved, snapshot?.historyWarning == nil { refresh() }
    }

    #if COVE_PROOF || COVE_DEVICE
    private(set) var needsCode = false
    var remember = true
    @ObservationIgnored private var saved: SavedSession?
    @ObservationIgnored private var attempt: LoginAttempt?

    var isOpen: Bool {
        guard let connection = snapshot?.connection else { return false }
        return connection.end == nil
    }

    /// How the connection ended, unless the service needs the person to log in.
    var lost: SignIn.Link? {
        guard let connection = snapshot?.connection else { return nil }
        let message = connection.warning ?? "The session ended."
        return switch connection.end {
        case .interrupted: .interrupted(message)
        case .ended: .ended(message)
        case .refused, nil: nil
        }
    }

    func resume(_ saved: SavedSession, service: LoginService) -> Bool {
        guard let directory = historyDirectory(), service.resume(store, directory, saved) else { return false }
        self.saved = saved
        refresh()
        return true
    }

    func connect(_ credentials: Credentials, service: LoginService, reconnecting: Bool) async throws {
        guard !credentials.username.utf8.contains(0), !credentials.password.utf8.contains(0) else {
            throw LoginFailure("Enter a username or first and last name, and a password.")
        }
        if !reconnecting { pictures = Pictures() }
        let attempt = try service.begin(store, credentials, reconnecting: reconnecting)
        self.attempt = attempt
        remember = attempt.remember
        refresh()
        while let connection = snapshot?.connection {
            if let lost { throw Disconnected(link: lost) }
            if connection.end != nil {
                try await withhold(credentials, service.keychain, keepingTrust: true)
                throw LoginFailure(connection.warning ?? "The session ended.")
            }
            if connection.region != nil { return }
            await poll()
            if !needsCode && vesper_needs_code(store) {
                try await withhold(credentials, service.keychain, keepingTrust: !attempt.usedTrust)
                needsCode = true
            }
        }
        throw LoginFailure("Couldn’t read the session.")
    }

    /// The service declined to let this login in as it stands. If the Keychain can't record that,
    /// the history file can.
    private func withhold(_ credentials: Credentials, _ keychain: Keychain, keepingTrust: Bool) async throws {
        do {
            #if COVE_PROOF
            if ProcessInfo.processInfo.environment["COVE_KEYCHAIN_UNAVAILABLE"] == "1" {
                throw LoginFailure("Synthetic Keychain failure")
            }
            #endif
            try keychain.withhold(keepingTrust: keepingTrust) { vesper_same_account($0, credentials.username) }
        } catch {
            var hidden = true
            if let saved = attempt?.session, saved.accepted {
                hidden = historyDirectory().map { vesper_withhold(store, $0, saved.avatar, saved.id.uuidString) } ?? false
            }
            _ = await logout()
            throw LoginFailure(hidden
                ? "Couldn’t update your saved login. Try logging in again."
                : "Couldn’t update your saved login. Vesper may show this account’s chats when you reopen it.")
        }
    }

    func save(_ credentials: Credentials, in keychain: Keychain) throws {
        guard let attempt else { throw LoginFailure("The session ended.") }
        self.attempt = nil
        var buffer = [UInt8](repeating: 0, count: 4097)
        let issued = buffer.withUnsafeMutableBufferPointer {
            vesper_take_trust(store, $0.baseAddress!, $0.count)
        }
        var grant: DeviceTrust?
        if remember && issued > 0 {
            let value = String(decoding: buffer.prefix { $0 != 0 }, as: UTF8.self)
            grant = DeviceTrust(value: value, device: attempt.device, issued: Date(timeIntervalSince1970: Double(issued)))
        } else if remember && attempt.usedTrust {
            grant = try keychain.options(for: credentials.username, device: attempt.device).1
        }
        saved = try keychain.save(credentials, avatar: snapshot?.connection?.avatar, known: attempt.session,
                                  remember: remember, trust: grant)
    }

    func verify(_ code: String) {
        if vesper_verify(store, code) { needsCode = false }
    }

    func cancelLogin() {
        vesper_logout(store)
        needsCode = false
    }

    func startInbox() {
        // Without a saved session, the next launch has nothing to restore.
        vesper_start_inbox(store, historyDirectory() ?? "", (saved?.id ?? UUID()).uuidString)
        refresh()
    }

    private func historyDirectory() -> String? {
        #if COVE_PROOF
        if ProcessInfo.processInfo.environment["COVE_HISTORY_UNAVAILABLE"] == "1" { return nil }
        #endif
        var folder = URL.applicationSupportDirectory.appending(path: "DirectMessages", directoryHint: .isDirectory)
        do {
            try FileManager.default.createDirectory(
                at: folder, withIntermediateDirectories: true,
                attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
            )
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try folder.setResourceValues(values)
            guard try folder.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup == true else {
                return nil
            }
            return folder.path(percentEncoded: false)
        } catch {
            return nil
        }
    }

    func clearHistory() {
        vesper_clear_history(store)
        refresh()
    }

    func poll() async {
        try? await Task.sleep(for: .milliseconds(100))
        if vesper_poll(store) { refresh() }
    }

    @ObservationIgnored private var nextTicket: UInt64 = 0

    private final class Pictures {
        let cache = NSCache<NSString, CGImage>()
        var loading = Set<String>()

        init() { cache.countLimit = 64 }
    }

    @ObservationIgnored private var pictures = Pictures()

    func picture(for id: String) async -> CGImage? {
        let session = pictures
        while session.loading.contains(id) {
            do { try await Task.sleep(for: .milliseconds(150)) }
            catch { return nil }
        }
        guard !Task.isCancelled, session === pictures else { return nil }
        if let image = session.cache.object(forKey: id as NSString) { return image }
        session.loading.insert(id)
        defer { session.loading.remove(id) }

        nextTicket += 1
        let ticket = nextTicket
        defer { vesper_forget_picture(store, ticket) }
        while !Task.isCancelled, session === pictures {
            let result = vesper_picture(store, id, ticket)
            if !result.pending {
                guard let bytes = result.bytes, (1...2_097_152).contains(result.length) else { return nil }
                let data = Data(bytes: bytes, count: result.length)
                guard let image = await ThumbnailDecoder.shared.decode(data),
                      !Task.isCancelled, session === pictures else { return nil }
                session.cache.setObject(image, forKey: id as NSString)
                return image
            }
            try? await Task.sleep(for: .milliseconds(150))
        }
        return nil
    }

    func profile(_ message: Message?) {
        vesper_profile(store, message?.id ?? 0)
        refresh()
    }

    func send() {
        vesper_send(store)
        refresh()
    }

    func retry(_ ticket: UInt64) {
        vesper_retry(store, ticket)
        refresh()
    }

    func logout() async -> String? {
        await close(vesper_logout)
    }

    func signOut() async -> String? {
        var cleared = true
        let notice = await close { cleared = vesper_sign_out($0) }
        if cleared { return notice }
        return [notice, "Couldn’t delete this session’s drafts and Nearby messages. They stay hidden until Vesper deletes them at your next login to this account."]
            .compactMap(\.self).joined(separator: "\n")
    }

    // A login still under way must finish before its late session can close.
    private func close(_ end: (OpaquePointer) -> Void) async -> String? {
        let entered = isOpen && snapshot?.connection?.region != nil
        end(store)
        // Signing out can take in the last event, which leaves nothing for a poll to report.
        refresh()
        needsCode = false
        while isOpen { await poll() }
        return entered ? snapshot?.connection?.warning : nil
    }

    #endif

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

    convenience init(history avatar: String, empty: Bool) {
        self.init()
        let saved = SavedSession(id: UUID(uuidString: avatar)!, avatar: avatar)
        guard resume(saved, service: .local(https: false)), !empty, snapshot?.recent.isEmpty == true else { return }
        vesper_sample_history(store, Int64(Date.now.timeIntervalSince1970))
        refresh()
    }

    func previewReply() {
        vesper_preview_reply(store, Int64(Date.now.timeIntervalSince1970))
        refresh()
    }

    /// Replies can land with the send, before its receipt, with or without typing first.
    /// These drafts stage one case each.
    func previewExchange(_ count: Int) async {
        let draft = snapshot?.active?.draft
        let (steps, gap): ([UInt8], Int) = switch draft {
        case "At once": ([0, 2, 5], 400)
        case "No answer": ([0, 4, 3, 5], 1500)
        case "Answer later": ([0, 5, 2], 4000)
        default: (count.isMultiple(of: 2) ? [0, 1, 2, 5] : [0, 2, 5], [0, 30, 80, 200][count / 2 % 4])
        }
        for step in steps {
            vesper_sample_exchange(store, Int64(Date.now.timeIntervalSince1970), step)
            if draft == "At once" && step == 0 { continue }
            refresh()
            try? await Task.sleep(for: .milliseconds(gap))
        }
    }
    #endif
}
