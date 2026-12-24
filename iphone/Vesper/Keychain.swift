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

struct SavedLogin: Codable {
    let password: String
    let remember: Bool
    var trust: DeviceTrust?
    var signedOut = false
    /// The avatar this login last reached, which names its chats on this iPhone.
    let avatar: String?

    init(password: String, avatar: String? = nil, remember: Bool = true, trust: DeviceTrust? = nil) {
        self.password = password
        self.avatar = avatar
        self.remember = remember
        self.trust = remember ? trust : nil
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        password = try values.decode(String.self, forKey: .password)
        remember = try values.decode(Bool.self, forKey: .remember)
        trust = try values.decodeIfPresent(DeviceTrust.self, forKey: .trust)
        signedOut = try values.decodeIfPresent(Bool.self, forKey: .signedOut) ?? false
        avatar = try values.decodeIfPresent(String.self, forKey: .avatar)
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

    func load() throws -> (login: Credentials, signedOut: Bool, avatar: String?)? {
        guard let (username, saved) = try read() else { return nil }
        return (Credentials(username: username, password: saved.password), saved.signedOut, saved.avatar)
    }

    func signOut() throws -> String? {
        guard case (let username, var saved)? = try read() else { return nil }
        saved.signedOut = true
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
        guard case (let username, var saved)? = try read(), username.utf8.elementsEqual(account.utf8),
              saved.trust != nil else { return }
        saved.trust = nil
        try write(saved, for: username)
    }

    func save(_ credentials: Credentials, avatar: String? = nil, remember: Bool = true,
              trust: DeviceTrust? = nil) throws {
        try write(SavedLogin(password: credentials.password, avatar: avatar, remember: remember, trust: trust),
                  for: credentials.username)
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
