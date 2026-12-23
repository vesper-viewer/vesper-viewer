// SPDX-License-Identifier: MPL-2.0

import XCTest

@MainActor
final class LocalChatTests: XCTestCase {
    private let app = XCUIApplication()
    private var username: XCUIElement { app.textFields["Username"] }
    private var nearby: XCUIElement { app.buttons["Nearby"] }
    private var composer: XCUIElement { app.descendants(matching: .any)["composer"] }
    private var send: XCUIElement { app.buttons["Send"] }

    func testLocalConversation() throws {
        continueAfterFailure = false
        guard let password = ProcessInfo.processInfo.environment["COVE_TEST_PASSWORD"] else {
            throw XCTSkip("Requires the local OpenSimulator walkthrough.")
        }
        app.launchEnvironment["COVE_LOCAL"] = "1"
        app.launch()
        assertEmptyForm()
        capture("local-login")
        enter(password)
        XCTAssertTrue(nearby.waitForExistence(timeout: 75))
        capture("local-first-login")
        signOut()
        app.launchEnvironment["COVE_HOLD_LOGIN"] = "1"
        relaunch()
        cancelAcceptedLogin(password)
        app.launchEnvironment["COVE_HOLD_LOGIN"] = nil
        relaunch()
        capture("local-cancel-relaunched")

        enter(password)
        XCTAssertTrue(nearby.waitForExistence(timeout: 75))
        XCTAssertTrue(app.staticTexts["Friends unavailable in the local simulator"].exists)
        capture("local-chats")
        nearby.tap()
        XCTAssertTrue(app.staticTexts["Welcome Area"].waitForExistence(timeout: 5))
        type("Hello nearby")
        send.tap()
        XCTAssertTrue(app.staticTexts["Received by region"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.staticTexts["Hello Ada"].waitForExistence(timeout: 45))
        capture("local-nearby")
        type("Nearby draft")
        let speaker = app.buttons.matching(NSPredicate(format: "label == %@", "Ben Resident")).firstMatch
        XCTAssertTrue(speaker.waitForExistence(timeout: 5))
        speaker.tap()
        let profile = app.buttons["View Profile"]
        XCTAssertTrue(profile.waitForExistence(timeout: 5))
        capture("local-menu")
        profile.tap()
        let born = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Born on '")).firstMatch
        XCTAssertTrue(born.waitForExistence(timeout: 15))
        XCTAssertTrue(app.staticTexts["Ben Resident"].exists)
        capture("local-profile")
        app.buttons["Done"].tap()
        XCTAssertTrue(composer.waitForExistence(timeout: 5))
        XCTAssertFalse(born.exists)
        XCTAssertEqual(composer.value as? String, "Nearby draft")
        capture("local-profile-dismissed")

        speaker.tap()
        app.buttons["Send IM"].tap()
        XCTAssertTrue(app.staticTexts["No messages yet"].waitForExistence(timeout: 5))
        XCTAssertFalse(send.isEnabled)
        capture("local-im-empty")
        type("Private reply")
        nearby.tap()
        XCTAssertTrue(speaker.waitForExistence(timeout: 5))
        XCTAssertEqual(composer.value as? String, "Nearby draft")
        speaker.tap()
        app.buttons["Send IM"].tap()
        XCTAssertTrue(app.staticTexts["No messages yet"].waitForExistence(timeout: 5))
        XCTAssertEqual(composer.value as? String, "Private reply")
        capture("local-im-draft")
        send.tap()
        XCTAssertTrue(app.staticTexts["Got your IM"].waitForExistence(timeout: 45))
        capture("local-im")
        app.buttons["Chats"].tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'recent-'")).firstMatch.exists)
        capture("local-recent")
        signOut()
        capture("local-signed-out")
        relaunch()
        capture("local-relaunched")
    }

    private func cancelAcceptedLogin(_ password: String) {
        enter(password)
        let finish = app.buttons["Finish local login"]
        XCTAssertTrue(finish.waitForExistence(timeout: 75))
        app.buttons["Cancel"].tap()
        XCTAssertTrue(app.staticTexts["Cancelling login…"].waitForExistence(timeout: 5))
        XCTAssertFalse(nearby.exists)
        XCTAssertFalse(app.buttons["Sign out"].exists)
        capture("local-cancelling")
        finish.tap()
        expectation(for: NSPredicate(format: "enabled == YES"), evaluatedWith: username)
        waitForExpectations(timeout: 75)
        assertEmptyForm()
        capture("local-cancelled")
    }

    private func enter(_ password: String) {
        username.tap()
        username.typeText("Ada Resident\n")
        app.secureTextFields["Password"].typeText(password + "\n")
    }

    private func signOut() {
        app.buttons["Sign out"].tap()
        XCTAssertTrue(username.waitForExistence(timeout: 75))
        assertEmptyForm()
    }

    private func relaunch() {
        app.terminate()
        app.launch()
        assertEmptyForm()
    }

    private func assertEmptyForm() {
        XCTAssertTrue(username.waitForExistence(timeout: 10))
        XCTAssertTrue(username.isEnabled)
        XCTAssertEqual(username.value as? String, "Username")
        XCTAssertEqual(app.secureTextFields["Password"].value as? String, "Password")
        XCTAssertFalse(app.buttons["Log in"].isEnabled)
        XCTAssertFalse(nearby.exists)
        XCTAssertFalse(app.buttons["Sign out"].exists)
    }

    private func type(_ text: String) {
        composer.tap()
        composer.typeText(text)
    }

    private func capture(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
