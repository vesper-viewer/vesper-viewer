// SPDX-License-Identifier: MPL-2.0

import XCTest

@MainActor
final class SignInTests: XCTestCase {
    private let app = XCUIApplication()
    private var username: XCUIElement { app.textFields["Username"] }
    private var password: XCUIElement { app.secureTextFields["Password"] }
    private var logIn: XCUIElement { app.buttons["Log in"] }

    override func setUp() async throws {
        continueAfterFailure = false
    }

    func testUnavailable() {
        app.launch()
        enter("sample.resident", "red lighthouse")
        XCTAssertTrue(app.staticTexts["Sign-in is unavailable in this build."].exists)
        XCTAssertFalse(logIn.isEnabled)
        capture("unavailable-filled")
        relaunch()
        assertEmptyForm()
    }

    func testRejectedLoginIsNotSaved() {
        launchSample()
        XCTAssertFalse(logIn.isEnabled)
        capture("empty-form")
        username.tap()
        username.typeText("sample.resident")
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
        XCTAssertLessThanOrEqual(username.frame.maxY, keyboard.frame.minY)
        capture("username-keyboard")
        XCTAssertFalse(logIn.isEnabled)
        username.typeText("\n")
        password.typeText("wrong\n")
        XCTAssertTrue(app.staticTexts["Sample login rejected."].waitForExistence(timeout: 10))
        XCTAssertEqual(username.value as? String, "sample.resident")
        XCTAssertTrue(logIn.isEnabled)
        capture("rejected")
        relaunch()
        assertEmptyForm()
    }

    func testAutomaticLoginAndSignOut() {
        launchSample()
        enter("sample.resident", "red lighthouse")
        capture("filled")
        logIn.tap()
        assertAccepted()
        capture("accepted")

        relaunch()
        assertAccepted()
        capture("automatic-login")
        app.buttons["Sign out"].tap()
        XCTAssertTrue(app.staticTexts["Sample session closed"].waitForExistence(timeout: 10))
        assertEmptyForm()
        capture("signed-out")

        relaunch()
        assertEmptyForm()
        capture("forgotten")
    }

    func testCancelClosesLateSessionWithoutSaving() {
        app.launchEnvironment["SIGN_IN_DELAYED"] = "1"
        launchSample()
        enter("sample.resident", "red lighthouse")
        logIn.tap()
        let finish = app.buttons["Finish sample login"]
        XCTAssertTrue(finish.waitForExistence(timeout: 10))
        XCTAssertFalse(logIn.isEnabled)
        XCTAssertFalse(username.isEnabled)
        capture("connecting")
        app.buttons["Cancel"].tap()
        XCTAssertTrue(app.staticTexts["Cancelling login…"].waitForExistence(timeout: 5))
        capture("cancelling")
        finish.tap()
        XCTAssertTrue(app.staticTexts["Sample session closed"].waitForExistence(timeout: 10))
        assertEmptyForm()
        capture("cancelled")
        relaunch()
        assertEmptyForm()
        XCTAssertFalse(finish.exists)
    }

    func testReplaceLoginAfterCancellingAutomaticLogin() {
        launchSample()
        enter("sample.resident", "red lighthouse")
        logIn.tap()
        assertAccepted()

        app.launchEnvironment["SIGN_IN_DELAYED"] = "1"
        relaunch()
        let finish = app.buttons["Finish sample login"]
        XCTAssertTrue(finish.waitForExistence(timeout: 10))
        app.buttons["Cancel"].tap()
        finish.tap()
        XCTAssertTrue(app.staticTexts["Sample session closed"].waitForExistence(timeout: 10))
        assertEmptyForm()

        enter("second.resident", "red lighthouse")
        logIn.tap()
        XCTAssertTrue(finish.waitForExistence(timeout: 10))
        finish.tap()
        assertAccepted()
        app.launchEnvironment["SIGN_IN_DELAYED"] = "0"
        relaunch()
        assertAccepted()
        XCTAssertTrue(app.staticTexts["second.resident"].exists)
        capture("replacement")
    }

    func testSignOutAfterCancellingAutomaticLogin() {
        launchSample()
        enter("sample.resident", "red lighthouse")
        logIn.tap()
        assertAccepted()
        app.launchEnvironment["SIGN_IN_DELAYED"] = "1"
        relaunch()
        let finish = app.buttons["Finish sample login"]
        XCTAssertTrue(finish.waitForExistence(timeout: 10))
        app.buttons["Cancel"].tap()
        finish.tap()
        let signOut = app.buttons["Sign out"]
        XCTAssertTrue(signOut.waitForExistence(timeout: 10))
        capture("cancelled-automatic")
        signOut.tap()
        expectation(for: NSPredicate(format: "exists == NO"), evaluatedWith: signOut)
        waitForExpectations(timeout: 10)
        assertEmptyForm()
        relaunch()
        assertEmptyForm()
        XCTAssertFalse(finish.exists)
    }

    func testBackgroundKeepsTypedLogin() {
        launchSample()
        enter("sample.resident", "red lighthouse")
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 10))
        app.activate()
        XCTAssertEqual(username.value as? String, "sample.resident")
        capture("returned")
        logIn.tap()
        assertAccepted()
    }

    private func launchSample() {
        app.launchEnvironment["SIGN_IN_SAMPLE"] = UUID().uuidString
        app.launch()
        XCTAssertTrue(username.waitForExistence(timeout: 10))
        XCTAssertTrue(app.staticTexts["Sample login · Test accounts only"].exists)
        XCTAssertFalse(app.staticTexts["Log in to Second Life"].exists)
    }

    private func relaunch() {
        app.terminate()
        app.launch()
    }

    private func assertEmptyForm() {
        XCTAssertTrue(username.waitForExistence(timeout: 10))
        XCTAssertTrue(username.isEnabled)
        XCTAssertEqual(username.value as? String, "Username")
        XCTAssertEqual(password.value as? String, "Password")
        XCTAssertFalse(logIn.isEnabled)
    }

    private func enter(_ name: String, _ secret: String) {
        username.tap()
        username.typeText(name + "\n")
        password.typeText(secret)
    }

    private func assertAccepted() {
        XCTAssertTrue(app.staticTexts["Sample login accepted"].waitForExistence(timeout: 10))
    }

    private func capture(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
