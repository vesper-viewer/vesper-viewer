// SPDX-License-Identifier: MPL-2.0

import XCTest

@MainActor
final class LocalChatTests: XCTestCase {
    private let app = XCUIApplication()
    private var username: XCUIElement { app.textFields["Username"] }
    private var nearby: XCUIElement { app.buttons["Nearby"] }
    private var composer: XCUIElement { app.descendants(matching: .any)["composer"] }
    private var send: XCUIElement { app.buttons["Send"] }

    func testLocalConversation() async throws {
        continueAfterFailure = false
        guard let password = ProcessInfo.processInfo.environment["COVE_TEST_PASSWORD"] else {
            throw XCTSkip("Requires the local OpenSimulator walkthrough.")
        }
        app.launchEnvironment["COVE_LOCAL"] = "1"
        app.launchEnvironment["COVE_HOLD_LOGIN"] = "1"
        app.launch()
        assertEmptyForm()
        capture("local-login")
        cancelAcceptedLogin(password)
        relaunch()
        capture("local-cancel-relaunched")
        enter(password, account: "Ada.Resident")
        let finish = app.buttons["Finish local login"]
        XCTAssertTrue(finish.waitForExistence(timeout: 75))
        for _ in 0..<2 {
            leaveApp()
            app.activate()
            XCTAssertTrue(finish.waitForExistence(timeout: 5))
            XCTAssertFalse(nearby.exists)
        }
        capture("local-pending")
        finish.tap()
        app.launchEnvironment["COVE_HOLD_LOGIN"] = nil
        XCTAssertTrue(nearby.waitForExistence(timeout: 75))
        let friend = app.buttons.matching(NSPredicate(
            format: "identifier BEGINSWITH 'friend-' AND label == 'Ben Resident' AND value == 'Online'"
        )).firstMatch
        XCTAssertTrue(friend.waitForExistence(timeout: 30))
        let ben = String(friend.identifier.dropFirst("friend-".count))
        XCTAssertTrue(app.staticTexts["2 unread"].waitForExistence(timeout: 20))
        XCTAssertTrue(app.buttons["recent-" + ben].exists)
        capture("local-first-login")
        friend.tap()
        XCTAssertTrue(app.staticTexts["stored 🌊"].waitForExistence(timeout: 5))
        XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label == %@", "stored 🌊")).count, 2)
        capture("local-stored")
        app.buttons["Back to chats"].tap()
        XCTAssertTrue(app.staticTexts["0 unread"].waitForExistence(timeout: 5))
        signOut()
        relaunch()
        enter(password)
        XCTAssertTrue(nearby.waitForExistence(timeout: 75))
        XCTAssertTrue(friend.waitForExistence(timeout: 30))
        XCTAssertEqual(friend.identifier, "friend-" + ben)
        XCTAssertTrue(app.staticTexts["No instant messages yet"].exists)
        capture("local-chats")
        nearby.tap()
        XCTAssertTrue(app.staticTexts["Welcome Area"].waitForExistence(timeout: 5))
        type("Hello nearby")
        send.tap()
        checkReceipt("Hello nearby")
        XCTAssertTrue(app.staticTexts["Hello Ada"].waitForExistence(timeout: 45))
        let myMessage = app.staticTexts["You, Hello nearby"]
        XCTAssertTrue(myMessage.exists)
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
        XCTAssertEqual(speaker.identifier, "speaker-" + ben)
        speaker.tap()
        app.buttons["Send IM"].tap()
        XCTAssertTrue(app.staticTexts["No messages yet"].waitForExistence(timeout: 5))
        XCTAssertEqual(composer.value as? String, "Private reply")
        app.buttons["Chats"].tap()
        friend.tap()
        XCTAssertTrue(app.staticTexts["No messages yet"].waitForExistence(timeout: 5))
        XCTAssertEqual(composer.value as? String, "Private reply")
        capture("local-im-draft")

        leaveApp()
        app.activate()
        XCTAssertTrue(app.staticTexts["No messages yet"].waitForExistence(timeout: 5))
        XCTAssertEqual(composer.value as? String, "Private reply")
        capture("local-returned")
        nearby.tap()
        XCTAssertTrue(app.staticTexts["Hello Ada"].waitForExistence(timeout: 5))
        capture("local-nearby-returned")
        XCTAssertTrue(myMessage.exists)
        XCTAssertEqual(composer.value as? String, "Nearby draft")

        leaveApp()
        app.activate()
        XCTAssertTrue(app.staticTexts["Hello Ada"].waitForExistence(timeout: 75))
        XCTAssertTrue(myMessage.exists)
        XCTAssertEqual(composer.value as? String, "Nearby draft")
        app.buttons["Chats"].tap()
        XCTAssertTrue(friend.waitForExistence(timeout: 30))
        XCTAssertEqual(friend.identifier, "friend-" + ben)
        friend.tap()
        XCTAssertTrue(app.staticTexts["No messages yet"].waitForExistence(timeout: 5))
        XCTAssertEqual(composer.value as? String, "Private reply")
        capture("local-quick-return")
        send.tap()
        XCTAssertTrue(app.staticTexts["Got your IM"].waitForExistence(timeout: 45))
        checkReceipt("Private reply")
        capture("local-im")
        app.buttons["Chats"].tap()
        XCTAssertTrue(app.buttons["recent-" + ben].exists)
        XCTAssertTrue(app.staticTexts["0 unread"].exists)
        let offline = app.buttons.matching(NSPredicate(
            format: "identifier == %@ AND value == 'Offline'", "friend-" + ben
        )).firstMatch
        XCTAssertTrue(offline.waitForExistence(timeout: 30))
        XCTAssertTrue(app.staticTexts["0 online"].exists)
        capture("local-recent")
        signOut()
        capture("local-signed-out")
        relaunch()
        capture("local-relaunched")
    }

    private func checkReceipt(_ text: String) {
        let bubble = app.staticTexts.matching(NSPredicate(
            format: "label == %@ AND value == 'Received by region'", "You, " + text
        )).firstMatch
        XCTAssertTrue(bubble.waitForExistence(timeout: 10))
        let captions = app.staticTexts.matching(NSPredicate(
            format: "label IN %@", ["Received by region", "Sending…", "Sending"]
        ))
        XCTAssertEqual(captions.count, 0)
    }

    private func leaveApp() {
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 10))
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
        waitForEmptyForm()
        capture("local-cancelled")
    }

    private func waitForEmptyForm() {
        expectation(for: NSPredicate(format: "enabled == YES"), evaluatedWith: username)
        waitForExpectations(timeout: 75)
        assertEmptyForm()
    }

    private func enter(_ password: String, account: String = "Ada Resident") {
        username.tap()
        username.typeText(account + "\n")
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
