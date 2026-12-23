// SPDX-License-Identifier: MPL-2.0

import XCTest

@MainActor
final class VerificationTests: XCTestCase {
    private let app = XCUIApplication()
    private var username: XCUIElement { app.textFields["Username"] }
    private var code: XCUIElement { app.textFields["Verification code"] }
    private var verify: XCUIElement { app.buttons["Verify"] }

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

    func testChallenge() throws {
        let password = try launch()
        enter(password)
        waitForCode()
        capture("verification")
        app.buttons["Cancel"].tap()
        assertEmptyForm()
        capture("verification-cancelled")

        enter(password)
        waitForCode()
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 10))
        app.activate()
        assertEmptyForm()
        capture("verification-interrupted")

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
        answer()
        XCTAssertTrue(app.buttons["Nearby"].waitForExistence(timeout: 75))
        capture("verified")
        app.buttons["Nearby"].tap()
        let composer = app.descendants(matching: .any)["composer"]
        composer.tap()
        composer.typeText("Keep this draft")
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 10))
        app.activate()
        answer()
        XCTAssertTrue(refused.waitForExistence(timeout: 75))
        XCTAssertFalse(composer.exists)
        XCTAssertFalse(app.buttons["Nearby"].exists)
        capture("return-refused")
        let field = app.secureTextFields["Password"]
        field.tap()
        field.typeText(password + "\n")
        answer()
        XCTAssertTrue(composer.waitForExistence(timeout: 75))
        XCTAssertEqual(composer.value as? String, "Keep this draft")
        capture("verified-return")
        app.buttons["Sign out"].tap()
        assertEmptyForm()
        app.terminate()
        app.launch()
        assertEmptyForm()
        capture("verified-forgotten")
    }

    private func assertEmptyForm() {
        XCTAssertTrue(username.waitForExistence(timeout: 75))
        expectation(for: NSPredicate(format: "enabled == YES"), evaluatedWith: username)
        waitForExpectations(timeout: 75)
        XCTAssertEqual(username.value as? String, "Username")
        XCTAssertEqual(app.secureTextFields["Password"].value as? String, "Password")
        XCTAssertFalse(code.exists)
        XCTAssertFalse(app.buttons["Sign out"].exists)
    }

    private func enter(_ password: String) {
        username.tap()
        username.typeText("Ada Resident\n")
        app.secureTextFields["Password"].typeText(password + "\n")
    }

    private func waitForCode() {
        XCTAssertTrue(code.waitForExistence(timeout: 75))
        XCTAssertFalse(verify.isEnabled)
        XCTAssertFalse(app.buttons["Sign out"].exists)
    }

    private func answer() {
        waitForCode()
        let zero = app.keyboards.keys["0"]
        XCTAssertTrue(zero.waitForExistence(timeout: 5))
        // XCTest prints the contents of typeText, including for secure fields.
        let center = zero.frame
        let tap = app.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: center.midX, dy: center.midY))
        for _ in 0..<5 { tap.tap() }
        XCTAssertFalse(verify.isEnabled)
        tap.tap()
        XCTAssertTrue((code.value as? String) == String(repeating: "0", count: 6))
        XCTAssertTrue(verify.isEnabled)
        verify.tap()
    }

    private func capture(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
