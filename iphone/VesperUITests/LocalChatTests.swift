// SPDX-License-Identifier: MPL-2.0

import XCTest

@MainActor
final class LocalChatTests: XCTestCase {
    private let app = XCUIApplication()
    private var username: XCUIElement { app.textFields["Username"] }
    private var nearby: XCUIElement { app.buttons["Nearby"] }
    private var composer: XCUIElement { app.descendants(matching: .any)["composer"] }
    private var send: XCUIElement { app.buttons["Send"] }
    private var reconnecting: XCUIElement { app.descendants(matching: .any)["reconnecting"] }
    private var forget: XCUIElement { app.buttons["Forget saved login"] }
    private var savedAccount: String?
    private var enteredAccount = ""

    func testLocalConversation() async throws {
        continueAfterFailure = false
        guard let password = ProcessInfo.processInfo.environment["COVE_TEST_PASSWORD"] else {
            throw XCTSkip("Requires the local OpenSimulator walkthrough.")
        }
        app.launchEnvironment["COVE_LOCAL"] = "1"
        app.launchEnvironment["COVE_HOLD_LOGIN"] = "1"
        app.launch()
        assertForm()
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
        XCTAssertTrue(app.buttons["recent-" + ben].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["0 unread"].exists)
        capture("local-chats")
        nearby.tap()
        XCTAssertTrue(app.staticTexts["Welcome Area"].waitForExistence(timeout: 5))
        type("/me waves nearby")
        send.tap()
        checkReceipt("waves nearby")
        XCTAssertTrue(app.staticTexts["waves back"].waitForExistence(timeout: 45))
        let myMessage = app.staticTexts["You, waves nearby"]
        XCTAssertTrue(myMessage.exists)
        assertVisible(app.staticTexts["waves back"])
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
        assertStoredPair()
        XCTAssertFalse(send.isEnabled)
        capture("local-im-restored")
        type("/me smiles")
        nearby.tap()
        XCTAssertTrue(speaker.waitForExistence(timeout: 5))
        XCTAssertEqual(composer.value as? String, "Nearby draft")
        XCTAssertEqual(speaker.identifier, "speaker-" + ben)
        speaker.tap()
        app.buttons["Send IM"].tap()
        assertStoredPair()
        XCTAssertEqual(composer.value as? String, "/me smiles")
        app.buttons["Chats"].tap()
        friend.tap()
        assertStoredPair()
        XCTAssertEqual(composer.value as? String, "/me smiles")
        capture("local-im-draft")

        leaveApp()
        app.activate()
        assertStoredPair()
        XCTAssertEqual(composer.value as? String, "/me smiles")
        capture("local-returned")
        nearby.tap()
        XCTAssertTrue(app.staticTexts["waves back"].waitForExistence(timeout: 5))
        capture("local-nearby-returned")
        XCTAssertTrue(myMessage.exists)
        XCTAssertEqual(composer.value as? String, "Nearby draft")

        leaveApp()
        app.activate()
        XCTAssertTrue(app.staticTexts["waves back"].waitForExistence(timeout: 75))
        XCTAssertTrue(myMessage.exists)
        XCTAssertEqual(composer.value as? String, "Nearby draft")
        app.buttons["Chats"].tap()
        XCTAssertTrue(friend.waitForExistence(timeout: 30))
        XCTAssertEqual(friend.identifier, "friend-" + ben)
        friend.tap()
        assertStoredPair()
        XCTAssertEqual(composer.value as? String, "/me smiles")
        capture("local-quick-return")
        reopenAfterClosing()
        assertStoredPair()
        XCTAssertTrue(reconnecting.exists)
        composer.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
        composer.typeText("!")
        XCTAssertEqual(composer.value as? String, "/me smiles!")
        XCTAssertFalse(send.isEnabled)
        capture("local-reconnecting")
        composer.typeText(XCUIKeyboardKey.delete.rawValue)
        nearby.tap()
        XCTAssertTrue(app.staticTexts["waves back"].waitForExistence(timeout: 5))
        XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label == 'You, waves nearby'")).count, 1)
        XCTAssertEqual(composer.value as? String, "Nearby draft")
        capture("local-reconnecting-nearby")
        app.buttons["Chats"].tap()
        app.buttons["recent-" + ben].tap()
        finish.tap()
        app.launchEnvironment["COVE_HOLD_LOGIN"] = nil
        XCTAssertTrue(reconnecting.waitForNonExistence(timeout: 10))
        assertStoredPair()
        XCTAssertEqual(composer.value as? String, "/me smiles")
        send.tap()
        XCTAssertTrue(app.staticTexts["Ben Resident’s hat tips"].waitForExistence(timeout: 45))
        checkReceipt("smiles")
        assertVisible(app.staticTexts["Ben Resident’s hat tips"])
        capture("local-im")
        app.buttons["Chats"].tap()
        XCTAssertTrue(app.buttons["recent-" + ben].exists)
        XCTAssertTrue(app.staticTexts["0 unread"].exists)
        let offline = app.buttons.matching(NSPredicate(
            format: "identifier == %@ AND value == 'Offline'", "friend-" + ben
        )).firstMatch
        XCTAssertTrue(offline.waitForExistence(timeout: 30))
        XCTAssertTrue(app.staticTexts["0 online"].exists)
        XCTAssertTrue(app.buttons["recent-" + ben].label.contains("Ben Resident’s hat tips"))
        XCTAssertFalse(app.buttons["recent-" + ben].label.contains("/me"))
        capture("local-recent")
        signOut()
        capture("local-signed-out")
        relaunch()
        capture("local-relaunched")
        app.launchEnvironment["COVE_HOLD_LOGIN"] = "1"
        relaunch()
        cancelAcceptedLogin(password)
        app.launchEnvironment["COVE_HOLD_LOGIN"] = nil
        relaunch()
        verifyAccounts(password, ben: ben)
    }

    private func assertStoredPair() {
        let messages = app.staticTexts.matching(NSPredicate(format: "label == %@", "stored 🌊"))
        XCTAssertTrue(messages.firstMatch.waitForExistence(timeout: 5))
        XCTAssertEqual(messages.count, 2)
    }

    private func verifyAccounts(_ password: String, ben: String) {
        let recent = app.buttons["recent-" + ben]
        let empty = app.staticTexts["No instant messages yet"]
        let ada = app.buttons.matching(NSPredicate(
            format: "identifier BEGINSWITH 'friend-' AND label == 'Ada Resident'"
        )).firstMatch
        enter(password, account: "Ben Resident")
        XCTAssertTrue(ada.waitForExistence(timeout: 75))
        XCTAssertTrue(empty.exists)
        XCTAssertFalse(recent.exists)
        capture("history-other-account")
        ada.tap()
        type("/me returns")
        send.tap()
        checkReceipt("returns")
        signOut()
        relaunch()

        enter(password)
        XCTAssertTrue(recent.waitForExistence(timeout: 75))
        XCTAssertTrue(app.staticTexts["1 unread"].waitForExistence(timeout: 30))
        XCTAssertTrue(recent.label.contains("returns"))
        XCTAssertFalse(recent.label.contains("/me"))
        capture("history-return")
        recent.tap()
        assertStoredPair()
        checkReceipt("smiles")
        XCTAssertTrue(app.staticTexts["Ben Resident’s hat tips"].exists)
        XCTAssertTrue(app.staticTexts["returns"].exists)
        XCTAssertFalse(send.isEnabled)
        capture("history-restored")
        nearby.tap()
        XCTAssertFalse(app.staticTexts["You, waves nearby"].exists)
        XCTAssertFalse(send.isEnabled)
        app.buttons["Chats"].tap()
        let clear = app.buttons["Clear DM history"]
        let alert = app.alerts["Clear DM history?"]
        clear.tap()
        XCTAssertTrue(alert.waitForExistence(timeout: 5))
        capture("history-confirm")
        alert.buttons["Cancel"].tap()
        XCTAssertTrue(recent.exists)
        recent.tap()
        assertStoredPair()
        app.buttons["Chats"].tap()
        clear.tap()
        alert.buttons["Clear history"].tap()
        XCTAssertTrue(empty.waitForExistence(timeout: 5))
        XCTAssertFalse(recent.exists)
        capture("history-cleared")
        signOut()
        relaunch()
        enter(password)
        XCTAssertTrue(nearby.waitForExistence(timeout: 75))
        XCTAssertTrue(empty.exists)
        XCTAssertFalse(recent.exists)
        app.buttons["friend-" + ben].tap()
        XCTAssertTrue(app.staticTexts["No messages yet"].waitForExistence(timeout: 5))
        capture("history-cleared-return")
        signOut()
        app.launchEnvironment["COVE_HISTORY_UNAVAILABLE"] = "1"
        relaunch()
        enter(password, account: "Ben Resident")
        let warning = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Can’t open DM history'"))
        XCTAssertTrue(warning.firstMatch.waitForExistence(timeout: 75))
        XCTAssertFalse(empty.exists)
        XCTAssertFalse(app.buttons["Clear DM history"].exists)
        capture("history-unavailable")
        signOut()
        app.launchEnvironment["COVE_HISTORY_UNAVAILABLE"] = nil
        relaunch()
        enter(password, account: "Ben Resident")
        XCTAssertTrue(ada.waitForExistence(timeout: 75))
        ada.tap()
        checkReceipt("returns")
        XCTAssertFalse(app.staticTexts["Ben Resident’s hat tips"].exists)
        capture("history-other-return")
        reopenAfterClosing()
        XCTAssertTrue(app.staticTexts["You, returns"].exists)
        app.launchEnvironment["COVE_HOLD_LOGIN"] = nil
        signOut()
        capture("local-signed-out-reconnecting")
        relaunch()
        forget.tap()
        savedAccount = nil
        XCTAssertTrue(forget.waitForNonExistence(timeout: 10))
        assertForm()
        relaunch()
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
        expectation(for: NSPredicate(format: "enabled == YES"), evaluatedWith: username)
        waitForExpectations(timeout: 75)
        assertForm()
        capture("local-cancelled")
    }

    private func enter(_ password: String, account: String = "Ada Resident") {
        enteredAccount = account
        if account == savedAccount {
            app.buttons["Log in"].tap()
            return
        }
        username.tap()
        if let savedAccount {
            username.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: savedAccount.count))
        }
        username.typeText(account + "\n")
        app.secureTextFields["Password"].typeText(password + "\n")
    }

    private func signOut() {
        app.buttons["Sign out"].tap()
        savedAccount = enteredAccount
        XCTAssertTrue(username.waitForExistence(timeout: 75))
        assertForm()
    }

    private func relaunch() {
        app.terminate()
        app.launch()
        assertForm()
    }

    /// The region declines the first login after a close. Cove must then wait for Reconnect.
    private func reopenAfterClosing() {
        app.terminate()
        app.launchEnvironment["COVE_HOLD_LOGIN"] = "1"
        app.launch()
        let finish = app.buttons["Finish local login"]
        let retry = app.buttons["Reconnect"]
        XCTAssertTrue(retry.waitForExistence(timeout: 75))
        XCTAssertTrue(app.staticTexts["The local simulator isn’t accepting this login right now. Try again soon."].exists)
        XCTAssertTrue(composer.isEnabled)
        XCTAssertFalse(send.isEnabled)
        leaveApp()
        app.activate()
        XCTAssertFalse(finish.waitForExistence(timeout: 15))
        XCTAssertTrue(retry.exists)
        capture("local-declined")
        retry.tap()
        XCTAssertTrue(finish.waitForExistence(timeout: 75))
    }

    private func assertForm() {
        XCTAssertTrue(username.waitForExistence(timeout: 10))
        XCTAssertTrue(username.isEnabled)
        XCTAssertEqual(username.value as? String, savedAccount ?? "Username")
        XCTAssertEqual(app.secureTextFields["Password"].value as? String,
                       savedAccount == nil ? "Password" : "Saved password")
        XCTAssertEqual(app.buttons["Log in"].isEnabled, savedAccount != nil)
        XCTAssertEqual(forget.exists, savedAccount != nil)
        XCTAssertFalse(nearby.exists)
        XCTAssertFalse(app.buttons["Sign out"].exists)
    }

    private func type(_ text: String) {
        composer.tap()
        composer.typeText(text)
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
