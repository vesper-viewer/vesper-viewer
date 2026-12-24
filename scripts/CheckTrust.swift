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
        let unmarked = Data([0xff]) + Data(#"{"password":" synthetic ","remember":true}"#.utf8)
        let older = try SavedLogin.decode(unmarked)
        precondition(!legacy.signedOut && !older.signedOut && older.password == legacy.password)
        precondition(older.avatar == nil)
        let reached = try SavedLogin.decode(SavedLogin(password: legacy.password, avatar: "synthetic").encoded())
        precondition(reached.avatar == "synthetic")
        var paused = loaded
        paused.signedOut = true
        let kept = try SavedLogin.decode(paused.encoded())
        precondition(kept.signedOut && kept.password == legacy.password)
        precondition(kept.trust?.value == trust.value && kept.trust?.issued == issued)
        print("Legacy login, account, device, original expiry, opt-out and sign-out passed.")
    }
}
