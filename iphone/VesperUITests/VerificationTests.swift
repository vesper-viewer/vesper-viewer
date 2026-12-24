// SPDX-License-Identifier: MPL-2.0

import XCTest

@MainActor
final class VerificationTests: XCTestCase {
    private let app = XCUIApplication()
    private var username: XCUIElement { app.textFields["Username"] }
    private var code: XCUIElement { app.textFields["Verification code"] }
    private var remember: XCUIElement { app.switches["Remember this device for 30 days"] }
    private var verify: XCUIElement { app.buttons["Verify"] }
    private var reconnect: XCUIElement { app.buttons["Reconnect"] }
    private var reconnecting: XCUIElement { app.descendants(matching: .any)["reconnecting"] }

    private func launch() throws -> String {
        continueAfterFailure = false
        guard let password = ProcessInfo.processInfo.environment["COVE_MFA_PASSWORD"] else {
            throw XCTSkip("Requires the local HTTPS walkthrough.")
        }
        app.launchEnvironment["COVE_LOCAL"] = "https"
        app.launch()
        assertEmptyForm()
        return password
    }

    func testWrongCertificate() throws {
        let password = try launch()
        enter(password)
        let failure = app.staticTexts["Couldn’t connect. Check the local server and its certificate."]
        XCTAssertTrue(failure.waitForExistence(timeout: 75))
        XCTAssertFalse(code.exists)
        XCTAssertFalse(app.buttons["Sign out"].exists)
        capture("certificate-refused")
    }

    func testChallenge() async throws {
        let password = try launch()
        enter(password)
        waitForCode()
        XCTAssertEqual(remember.value as? String, "1")
        capture("verification")
        app.buttons["Cancel"].tap()
        assertEmptyForm()
        capture("verification-cancelled")

        enter(password)
        answer()
        let refused = app.staticTexts["Local login refused. Check your login details."]
        XCTAssertTrue(refused.waitForExistence(timeout: 75))
        XCTAssertFalse(code.exists)
        capture("verification-refused")

        app.buttons["Log in"].tap()
        answer()
        let repeated = app.staticTexts["Another code was requested. Log in again."]
        XCTAssertTrue(repeated.waitForExistence(timeout: 75))
        XCTAssertFalse(code.exists)
        capture("verification-repeated")

        app.terminate()
        app.launchEnvironment["COVE_HOLD_LOGIN"] = "1"
        app.launch()
        assertEmptyForm()
        enter(password)
        answer()
        let finish = app.buttons["Finish local login"]
        XCTAssertTrue(finish.waitForExistence(timeout: 75))
        app.buttons["Cancel"].tap()
        XCTAssertTrue(app.staticTexts["Cancelling login…"].waitForExistence(timeout: 5))
        finish.tap()
        assertEmptyForm()
        capture("late-cancel")

        app.terminate()
        app.launchEnvironment["COVE_HOLD_LOGIN"] = nil
        app.launch()
        assertEmptyForm()
        enter(password)
        answer(switchApps: true)
        XCTAssertTrue(app.buttons["Nearby"].waitForExistence(timeout: 75))
        let unknown = app.buttons.matching(NSPredicate(format: "label == 'Unknown'"))
        XCTAssertTrue(unknown.firstMatch.waitForExistence(timeout: 15))
        XCTAssertEqual(unknown.count, 4)
        let initialFirst = unknown.firstMatch.identifier
        capture("picture-unresolved")
        try await region("show-names")
        XCTAssertTrue(app.buttons["Zoë Moon"].waitForExistence(timeout: 15))
        XCTAssertEqual(app.buttons.matching(NSPredicate(format: "label == 'Bea Sea'")).count, 2)
        XCTAssertTrue(app.buttons["Unknown"].exists)
        XCTAssertFalse(app.buttons["unused"].exists)
        let twins = app.buttons.matching(NSPredicate(format: "label == 'Bea Sea'")).allElementsBoundByIndex
            .sorted { $0.identifier < $1.identifier }
        XCTAssertFalse(twins[0].identifier == initialFirst)
        XCTAssertLessThan(twins[0].frame.midX, twins[1].frame.midX)
        capture("picture-fallback")
        try await region("show-pictures")
        try await checkPicture(twins[0], orange: true)
        try await checkPicture(twins[1], orange: false)
        capture("verified")
        app.buttons["Nearby"].tap()
        let composer = app.descendants(matching: .any)["composer"]
        composer.tap()
        composer.typeText("Keep this draft")
        for _ in 0..<2 {
            switchApps()
            XCTAssertTrue(composer.waitForExistence(timeout: 5))
            XCTAssertEqual(composer.value as? String, "Keep this draft")
            XCTAssertFalse(code.exists)
        }
        capture("verified-return")
        app.buttons["Send"].tap()
        checkBubble("Keep this draft", "Received by region")
        app.buttons["Chats"].tap()
        let friend = app.buttons.matching(NSPredicate(format: "label == 'Bea Sea'")).firstMatch
        let recipient = String(friend.identifier.dropFirst("friend-".count))
        let otherID = twins.first { $0.identifier != "friend-" + recipient }!.identifier
        friend.tap()
        composer.tap()
        composer.typeText("Private test")
        try await region("pause-region")
        app.buttons["Send"].tap()
        checkBubble("Private test", "Sending")
        capture("im-pending")
        composer.tap()
        composer.typeText("Another IM")
        app.buttons["Nearby"].tap()
        composer.tap()
        composer.typeText("Public test")
        app.buttons["Send"].tap()
        checkBubble("Public test", "Sending")
        capture("nearby-pending")
        composer.tap()
        composer.typeText("After loss")
        XCTAssertTrue(reconnect.waitForExistence(timeout: 90))
        XCTAssertTrue(app.staticTexts["Couldn’t connect. Check the local server and its certificate."].exists)
        composer.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
        composer.typeText(", still here")
        XCTAssertEqual(composer.value as? String, "After loss, still here")
        XCTAssertFalse(app.buttons["Send"].isEnabled)
        XCTAssertFalse(app.buttons["Retry"].isEnabled)
        XCTAssertTrue(app.staticTexts["You, Keep this draft"].exists)
        capture("interrupted")
        switchApps()
        waitForCode()
        try await reopenOffline("challenge-reopened")
        app.buttons["Log in"].tap()
        answer()
        XCTAssertTrue(refused.waitForExistence(timeout: 75))
        XCTAssertFalse(composer.exists)
        XCTAssertTrue(app.buttons["Forget saved login"].exists)
        capture("reconnect-refused")
        try await reopenOffline("refusal-reopened")
        let field = app.secureTextFields["Password"]
        field.tap()
        field.typeText(password + "\n")
        waitForCode()
        setRemember(false)
        capture("opt-out")
        answer()
        XCTAssertTrue(composer.waitForExistence(timeout: 75))
        XCTAssertEqual(composer.value as? String, "After loss, still here")
        XCTAssertTrue(app.staticTexts["You, Keep this draft"].exists)
        capture("reconnected")
        checkRetry("Public test", draft: "After loss, still here", area: "nearby")
        app.buttons["Chats"].tap()
        app.buttons["recent-" + recipient].tap()
        checkRetry("Private test", draft: "Another IM", area: "im")
        try await endSession()
        waitForCode()
        XCTAssertEqual(remember.value as? String, "0")
        setRemember(true)
        answer()
        waitUntilOnline()
        XCTAssertEqual(composer.value as? String, "Another IM")
        try await endSession()
        XCTAssertTrue(reconnect.waitForExistence(timeout: 75))
        XCTAssertFalse(code.exists)
        checkBubble("Private test", "Received by region")
        XCTAssertEqual(composer.value as? String, "Another IM")
        XCTAssertFalse(app.buttons["Send"].isEnabled)
        capture("offline-launch")
        reconnect.tap()
        waitUntilOnline()
        XCTAssertFalse(code.exists)
        XCTAssertEqual(composer.value as? String, "Another IM")
        capture("remembered")
        app.buttons["Chats"].tap()
        let restored = app.buttons["recent-" + recipient]
        XCTAssertTrue(restored.waitForExistence(timeout: 10))
        XCTAssertFalse(app.buttons["friend-" + recipient].exists)
        try await checkPicture(app.buttons[otherID], orange: false)
        try await checkPicture(restored, orange: true, recent: true)
        capture("picture-recent")
        restored.tap()
        checkBubble("Private test", "Received by region")
        XCTAssertFalse(app.buttons["Retry"].exists)
        XCTAssertEqual(composer.value as? String, "Another IM")
        capture("history-retried")
        app.buttons["Chats"].tap()
        app.buttons[otherID].tap()
        XCTAssertTrue(app.staticTexts["No messages yet"].waitForExistence(timeout: 5))
        capture("history-same-name")
        try await region("lock-history")
        app.buttons["Sign out"].tap()
        assertSavedForm()
        let undeleted = NSPredicate(format: "label CONTAINS 'Couldn’t delete this session’s drafts'")
        XCTAssertTrue(app.staticTexts.matching(undeleted).firstMatch.exists)
        capture("verified-signed-out")
        try await region("unlock-history")
        app.terminate()
        app.launch()
        assertSavedForm()
        switchApps()
        assertSavedForm()
        enter(password, account: "Bea Resident")
        XCTAssertTrue(refused.waitForExistence(timeout: 75))
        app.terminate()
        app.launch()
        assertSavedForm()

        let logIn = app.buttons["Log in"]
        logIn.tap()
        XCTAssertTrue(restored.waitForExistence(timeout: 75))
        XCTAssertFalse(code.exists)
        capture("one-tap-trusted")
        restored.tap()
        checkBubble("Private test", "Received by region")
        XCTAssertNotEqual(composer.value as? String, "Another IM")
        capture("signed-out-im")
        app.buttons["Nearby"].tap()
        XCTAssertNotEqual(composer.value as? String, "After loss, still here")
        XCTAssertFalse(app.staticTexts["You, Keep this draft"].exists)
        capture("signed-out-nearby")
        app.buttons["Sign out"].tap()
        assertSavedForm()
        for name in ["one-tap-challenged", "one-tap-untrusted"] {
            logIn.tap()
            waitForCode()
            XCTAssertEqual(remember.value as? String, "1")
            capture(name)
            app.buttons["Cancel"].tap()
            assertSavedForm()
            app.terminate()
            app.launch()
            assertSavedForm()
        }
        app.buttons["Forget saved login"].tap()
        assertEmptyForm()
        app.terminate()
        app.launch()
        assertEmptyForm()
        capture("verified-forgotten")
        enter(password)
        waitForCode()
        XCTAssertEqual(remember.value as? String, "1")
        setRemember(false)
        answer()
        XCTAssertTrue(app.buttons["Nearby"].waitForExistence(timeout: 75))
        app.buttons["Nearby"].tap()
        composer.tap()
        composer.typeText("Held draft")

        // The same account typed another way, from the form shown when its chats can't open.
        app.launchEnvironment["COVE_HISTORY_UNAVAILABLE"] = "1"
        try await endSession()
        assertSavedForm()
        enter(password, account: " Ada.Resident ")
        waitForCode()
        app.launchEnvironment["COVE_HISTORY_UNAVAILABLE"] = nil
        try await reopenOffline("retyped-reopened")
        logIn.tap()
        answer()
        waitUntilOnline()
        XCTAssertEqual(composer.value as? String, "Held draft")

        // The Keychain fails just as the service asks for a code, and iOS ends the app before it recovers.
        app.launchEnvironment["COVE_KEYCHAIN_UNAVAILABLE"] = "1"
        try await endSession()
        XCTAssertTrue(app.staticTexts["Couldn’t update your saved login. Try logging in again."].waitForExistence(timeout: 75))
        assertSavedForm()
        capture("keychain-unavailable")
        app.launchEnvironment["COVE_KEYCHAIN_UNAVAILABLE"] = nil
        try await reopenOffline("keychain-reopened")
        logIn.tap()
        answer()
        waitUntilOnline()
        XCTAssertEqual(composer.value as? String, "Held draft")

        // Sign out while a login is still waiting, then let it fail.
        try await region("end-session")
        XCTAssertTrue(reconnect.waitForExistence(timeout: 15))
        try await region("hold-login")
        reconnect.tap()
        XCTAssertTrue(reconnecting.waitForExistence(timeout: 5))
        app.buttons["Sign out"].tap()
        XCTAssertTrue(reconnecting.waitForNonExistence(timeout: 5))
        XCTAssertFalse(composer.exists)
        capture("held-sign-out")
        try await region("release-login")
        assertSavedForm()
        logIn.tap()
        answer()
        XCTAssertTrue(app.buttons["Nearby"].waitForExistence(timeout: 75))
        XCTAssertFalse(composer.exists)
        app.buttons["Nearby"].tap()
        XCTAssertNotEqual(composer.value as? String, "Held draft")
        capture("held-signed-out-nearby")
        app.buttons["Sign out"].tap()
        assertSavedForm()
    }

    private func checkPicture(_ button: XCUIElement, orange: Bool, recent: Bool = false) async throws {
        // Compare colors across the whole tile so a changed fallback alone cannot pass.
        for _ in 0..<12 {
            let tile = try XCTUnwrap(button.screenshot().image.cgImage)
            let image = recent ? try XCTUnwrap(tile.cropping(to: CGRect(
                x: 0, y: 0, width: tile.height, height: tile.height
            ))) : tile
            var pixels = [UInt8](repeating: 0, count: 32 * 32 * 4)
            let matches = try pixels.withUnsafeMutableBytes { bytes in
                let context = try XCTUnwrap(CGContext(
                    data: bytes.baseAddress, width: 32, height: 32, bitsPerComponent: 8, bytesPerRow: 128,
                    space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                ))
                context.draw(image, in: CGRect(x: 0, y: 0, width: 32, height: 32))
                return stride(from: 0, to: bytes.count, by: 4).filter { i in
                    let (r, g, b) = (bytes[i], bytes[i + 1], bytes[i + 2])
                    return orange ? (r > 220 && g < 125 && b < 65) : (r < 55 && g > 155 && b > 185)
                }.count
            }
            if matches > 100 { return }
            try await Task.sleep(for: .milliseconds(250))
        }
        XCTFail("Missing or misplaced friend picture")
    }

    private func checkBubble(_ text: String, _ status: String) {
        let bubble = app.staticTexts.matching(NSPredicate(
            format: "label == %@ AND value == %@", "You, " + text, status
        ))
        XCTAssertTrue(bubble.firstMatch.waitForExistence(timeout: 10))
        XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label == %@", "You, " + text)).count, 1)
        let captions = app.staticTexts.matching(NSPredicate(
            format: "label IN %@", ["Received by region", "Sending…", "Sending"]
        ))
        XCTAssertEqual(captions.count, 0)
    }

    private func checkRetry(_ text: String, draft: String, area: String) {
        let retry = app.buttons["Retry"]
        let alert = app.alerts["Send again?"]
        let composer = app.descendants(matching: .any)["composer"]
        checkBubble(text, "Unconfirmed")
        XCTAssertTrue(retry.isEnabled)
        XCTAssertFalse(alert.exists)
        capture(area + "-retry")
        retry.tap()
        XCTAssertTrue(alert.waitForExistence(timeout: 5))
        capture(area + "-confirm")
        alert.buttons["Cancel"].tap()
        checkBubble(text, "Unconfirmed")
        XCTAssertEqual(composer.value as? String, draft)
        retry.tap()
        alert.buttons["Send again"].tap()
        checkBubble(text, "Received by region")
        XCTAssertFalse(retry.exists)
        XCTAssertEqual(composer.value as? String, draft)
        assertVisible(app.staticTexts["You, " + text])
        capture(area + "-accepted")
    }

    private func region(_ command: String) async throws {
        let url = URL(string: "https://127.0.0.1:9443/\(command)")!
        let (_, response) = try await URLSession.shared.data(from: url)
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 204)
    }

    /// Until the service accepts the login again, a cold launch shows no chats even without a connection.
    private func reopenOffline(_ name: String) async throws {
        try await region("unavailable")
        app.terminate()
        app.launch()
        let failure = app.staticTexts["Couldn’t connect. Check the local server and its certificate."]
        XCTAssertTrue(failure.waitForExistence(timeout: 75))
        assertSavedForm()
        XCTAssertFalse(app.descendants(matching: .any)["composer"].exists)
        capture(name)
    }

    private func endSession() async throws {
        try await region("end-session")
        let ended = app.staticTexts["The region ended your session."]
        XCTAssertTrue(ended.waitForExistence(timeout: 15))
        switchApps()
        XCTAssertTrue(ended.waitForExistence(timeout: 5))
        XCTAssertTrue(reconnect.exists)
        XCTAssertFalse(reconnecting.exists)
        XCTAssertFalse(code.exists)
        capture("ended")
        app.terminate()
        app.launch()
    }

    private func waitUntilOnline() {
        XCTAssertTrue(app.buttons["Send"].waitForExistence(timeout: 75))
        expectation(for: NSPredicate(format: "enabled == YES"), evaluatedWith: app.buttons["Send"])
        waitForExpectations(timeout: 75)
        XCTAssertFalse(reconnecting.exists)
        XCTAssertFalse(reconnect.exists)
    }

    private func setRemember(_ enabled: Bool) {
        remember.coordinate(withNormalizedOffset: CGVector(dx: 0.94, dy: 0.5)).tap()
        XCTAssertEqual(remember.value as? String, enabled ? "1" : "0")
    }

    private func assertEmptyForm() {
        XCTAssertTrue(username.waitForExistence(timeout: 75))
        expectation(for: NSPredicate(format: "enabled == YES"), evaluatedWith: username)
        waitForExpectations(timeout: 75)
        XCTAssertEqual(username.value as? String, "Username")
        XCTAssertEqual(app.secureTextFields["Password"].value as? String, "Password")
        XCTAssertFalse(code.exists)
        XCTAssertFalse(app.buttons["Sign out"].exists)
        XCTAssertFalse(app.buttons["Forget saved login"].exists)
    }

    private func assertSavedForm() {
        XCTAssertTrue(app.buttons["Forget saved login"].waitForExistence(timeout: 75))
        XCTAssertEqual(username.value as? String, "Ada Resident")
        XCTAssertEqual(app.secureTextFields["Password"].value as? String, "Saved password")
        XCTAssertTrue(app.buttons["Log in"].isEnabled)
        XCTAssertFalse(code.exists)
        XCTAssertFalse(app.buttons["Nearby"].exists)
        XCTAssertFalse(app.buttons["Sign out"].exists)
    }

    private func enter(_ password: String, account: String = "Ada Resident") {
        username.tap()
        if let old = username.value as? String, old != "Username" {
            username.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: old.count))
        }
        username.typeText(account + "\n")
        app.secureTextFields["Password"].typeText(password + "\n")
    }

    private func waitForCode() {
        XCTAssertTrue(code.waitForExistence(timeout: 75))
        XCTAssertFalse(verify.isEnabled)
        XCTAssertFalse(app.buttons["Sign out"].exists)
    }

    private func switchApps() {
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 10))
        app.activate()
    }

    private func answer(switchApps: Bool = false) {
        waitForCode()
        if switchApps {
            self.switchApps()
            waitForCode()
            capture("verification-returned")
            code.tap()
        }
        let zero = app.keyboards.keys["0"]
        XCTAssertTrue(zero.waitForExistence(timeout: 5))
        // XCTest prints the contents of typeText, including for secure fields.
        let center = zero.frame
        let tap = app.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: center.midX, dy: center.midY))
        for _ in 0..<5 { tap.tap() }
        XCTAssertFalse(verify.isEnabled)
        if switchApps {
            self.switchApps()
            XCTAssertTrue(code.waitForExistence(timeout: 5))
            XCTAssertTrue((code.value as? String) == String(repeating: "0", count: 5))
            code.tap()
            XCTAssertTrue(zero.waitForExistence(timeout: 5))
        }
        tap.tap()
        XCTAssertTrue((code.value as? String) == String(repeating: "0", count: 6))
        XCTAssertTrue(verify.isEnabled)
        verify.tap()
    }

    private func assertVisible(_ message: XCUIElement) {
        expectation(for: NSPredicate(format: "hittable == YES"), evaluatedWith: message)
        waitForExpectations(timeout: 5)
    }

    private func capture(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
