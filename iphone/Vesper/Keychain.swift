// SPDX-License-Identifier: MPL-2.0

import Foundation
import Security

struct Credentials {
    var username = ""
    var password = ""
}

struct DeviceTrust: Codable {
    let value: String
    let device: Data
    let issued: Date

    func valid(for binding: Data, now: Date) -> Bool {
        let age = now.timeIntervalSince(issued)
        return device == binding && age >= 0 && age < 30 * 86400
    }
}

/// Where a login left off on this iPhone. Its drafts, Nearby and places can only be restored
/// with this ID, so signing out ends them even if they can't be deleted yet.
struct SavedSession: Codable {
    let id: UUID
    let avatar: String
    /// False once the service refuses the login or asks for a code, until it accepts one.
    var accepted = true

    /// The same avatar continues its session until sign-out. If the saved session can't be read,
    /// use the one known when the login started.
    static func reached(_ avatar: String, after saved: @autoclosure () throws -> Self?, known: Self? = nil) -> Self {
        var previous = known
        do { previous = try saved() } catch {}
        guard let previous, previous.avatar == avatar else { return Self(id: UUID(), avatar: avatar) }
        return Self(id: previous.id, avatar: avatar)
    }
}

struct SavedLogin: Codable {
    let password: String
    let remember: Bool
    var trust: DeviceTrust?
    private(set) var signedOut = false
    var session: SavedSession?

    init(password: String, session: SavedSession? = nil, remember: Bool = true, trust: DeviceTrust? = nil) {
        self.password = password
        self.session = session
        self.remember = remember
        self.trust = remember ? trust : nil
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        password = try values.decode(String.self, forKey: .password)
        remember = try values.decode(Bool.self, forKey: .remember)
        trust = try values.decodeIfPresent(DeviceTrust.self, forKey: .trust)
        signedOut = try values.decodeIfPresent(Bool.self, forKey: .signedOut) ?? false
        session = try values.decodeIfPresent(SavedSession.self, forKey: .session)
    }

    mutating func signOut() {
        signedOut = true
        session = nil
    }

    func options(owner: String, account: String, device: Data, now: Date) -> (Bool, DeviceTrust?) {
        guard owner.utf8.elementsEqual(account.utf8) else { return (true, nil) }
        guard remember, let trust, trust.valid(for: device, now: now) else { return (remember, nil) }
        return (true, trust)
    }

    // Old items hold a UTF-8 password. The prefix cannot begin a UTF-8 string.
    static func decode(_ data: Data) throws -> Self {
        if data.first == 0xff {
            return try JSONDecoder().decode(Self.self, from: data.dropFirst())
        }
        guard let password = String(data: data, encoding: .utf8) else {
            throw NSError(domain: NSOSStatusErrorDomain, code: Int(errSecDecode))
        }
        return SavedLogin(password: password)
    }

    func encoded() throws -> Data {
        try Data([0xff]) + JSONEncoder().encode(self)
    }
}

struct Keychain {
    var service = "org.vesper-viewer.login"

    private var item: [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service]
    }

    private func read() throws -> (String, SavedLogin)? {
        let query = item.merging([kSecReturnAttributes: true, kSecReturnData: true]) { $1 }
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        try check(status)
        guard let found = result as? [CFString: Any],
              let username = found[kSecAttrAccount] as? String,
              let data = found[kSecValueData] as? Data
        else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(errSecDecode)) }
        return (username, try SavedLogin.decode(data))
    }

    private func update(where matches: (String) -> Bool, _ change: (inout SavedLogin) -> Void) throws {
        guard case (let username, var saved)? = try read(), matches(username) else { return }
        change(&saved)
        try write(saved, for: username)
    }

    func load() throws -> (login: Credentials, signedOut: Bool, session: SavedSession?)? {
        guard let (username, saved) = try read() else { return nil }
        return (Credentials(username: username, password: saved.password), saved.signedOut, saved.session)
    }

    func signOut() throws -> String? {
        guard case (let username, var saved)? = try read() else { return nil }
        saved.signOut()
        try write(saved, for: username)
        return username
    }

    func options(for account: String, device: Data, now: Date = .now) throws -> (Bool, DeviceTrust?) {
        guard let (username, saved) = try read() else { return (true, nil) }
        let options = saved.options(owner: username, account: account, device: device, now: now)
        if saved.trust != nil && options.1 == nil { try invalidate(for: account) }
        return options
    }

    func invalidate(for account: String) throws {
        try update(where: { $0.utf8.elementsEqual(account.utf8) }) { $0.trust = nil }
    }

    func session(where matches: (String) -> Bool) throws -> SavedSession? {
        guard let (username, saved) = try read(), matches(username) else { return nil }
        return saved.session
    }

    /// Keep this login's chats closed on this iPhone until the service accepts it again.
    func withhold(keepingTrust: Bool, where matches: (String) -> Bool) throws {
        try update(where: matches) {
            $0.session?.accepted = false
            if !keepingTrust { $0.trust = nil }
        }
    }

    /// Returns the session its chats belong to.
    @discardableResult
    func save(_ credentials: Credentials, avatar: String? = nil, known: SavedSession? = nil, remember: Bool = true,
              trust: DeviceTrust? = nil) throws -> SavedSession? {
        let session = try avatar.map { SavedSession.reached($0, after: try read()?.1.session, known: known) }
        try write(SavedLogin(password: credentials.password, session: session, remember: remember, trust: trust),
                  for: credentials.username)
        return session
    }

    private func write(_ saved: SavedLogin, for username: String) throws {
        let values: [CFString: Any] = [
            kSecAttrAccount: username,
            kSecValueData: try saved.encoded(),
            kSecAttrAccessible: kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        ]
        let status = SecItemUpdate(item as CFDictionary, values as CFDictionary)
        if status == errSecItemNotFound {
            try check(SecItemAdd(item.merging(values) { $1 } as CFDictionary, nil))
        } else {
            try check(status)
        }
    }

    func remove() throws {
        let status = SecItemDelete(item as CFDictionary)
        if status != errSecItemNotFound { try check(status) }
    }

    private func check(_ status: OSStatus) throws {
        guard status == errSecSuccess else {
            throw NSError(domain: NSOSStatusErrorDomain, code: Int(status))
        }
    }
}
