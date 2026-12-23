// SPDX-License-Identifier: MPL-2.0

import Foundation

@main
struct CheckTrust {
    static func main() throws {
        let device = Data([1])
        let issued = Date(timeIntervalSince1970: 12345)
        let legacy = try SavedLogin.decode(Data(" synthetic ".utf8))
        precondition(legacy.password == " synthetic " && legacy.remember && legacy.trust == nil)
        let trust = DeviceTrust(value: UUID().uuidString, device: device, issued: issued)
        let saved = SavedLogin(password: legacy.password, trust: trust)
        let loaded = try SavedLogin.decode(saved.encoded())
        let day = 86400.0
        func grant(_ age: Double, account: String = "Ada", binding: Data = Data([1])) -> DeviceTrust? {
            loaded.options(owner: "Ada", account: account, device: binding, now: issued.addingTimeInterval(age)).1
        }
        precondition(grant(-1) == nil && grant(0)?.value == trust.value)
        precondition(grant(30 * day - 1)?.issued == issued && grant(30 * day) == nil)
        precondition(grant(day, account: "Ben") == nil && grant(day, binding: Data([2])) == nil)
        let disabled = SavedLogin(password: legacy.password, remember: false, trust: trust)
        let restored = try SavedLogin.decode(disabled.encoded())
        precondition(!restored.remember && restored.trust == nil)
        print("Legacy login, account, device, original expiry and opt-out passed.")
    }
}
