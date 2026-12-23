// SPDX-License-Identifier: MPL-2.0

import Foundation
import Security

struct Credentials {
    var username = ""
    var password = ""
}

struct Keychain {
    var service = "org.vesper-viewer.login"

    private var item: [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service]
    }

    func load() throws -> Credentials? {
        let query = item.merging([kSecReturnAttributes: true, kSecReturnData: true]) { $1 }
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        try check(status)
        guard let found = result as? [CFString: Any],
              let username = found[kSecAttrAccount] as? String,
              let data = found[kSecValueData] as? Data,
              let password = String(data: data, encoding: .utf8)
        else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(errSecDecode)) }
        return Credentials(username: username, password: password)
    }

    func save(_ credentials: Credentials) throws {
        let values: [CFString: Any] = [
            kSecAttrAccount: credentials.username,
            kSecValueData: Data(credentials.password.utf8),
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
