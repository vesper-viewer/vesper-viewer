// SPDX-License-Identifier: MPL-2.0

import XCTest

final class CoveTests: XCTestCase {
    @MainActor
    func testWelcome() {
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.staticTexts["Sign-in is unavailable in this build."].waitForExistence(timeout: 10))
        capture("welcome")
    }

    @MainActor
    func testChatsAndNearby() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["COVE_SAMPLE"] = "populated"
        app.launch()
        let nearby = app.buttons["Nearby"]
        let chats = app.buttons["Chats"]
        let composer = app.descendants(matching: .any)["composer"]
        let send = app.buttons["Send"]
        XCTAssertTrue(app.staticTexts["2 unread"].waitForExistence(timeout: 10))
        func checkFriends(_ ids: [Int], online: Int, theo: String) {
            XCTAssertTrue(app.staticTexts["\(online) online"].exists)
            let row = ids.map { app.buttons["friend-\($0)"] }
            for (left, right) in zip(row, row.dropFirst()) {
                XCTAssertLessThan(left.frame.midX, right.frame.midX)
            }
            XCTAssertEqual(app.buttons["friend-101"].label, theo)
            XCTAssertEqual(app.buttons["friend-103"].label, "Éva North")
            XCTAssertEqual(app.buttons["friend-100"].label, "Mira Vale")
            XCTAssertEqual(app.buttons["friend-102"].label, "Mira Vale")
            XCTAssertLessThan(app.buttons["recent-100"].frame.midY, app.buttons["recent-101"].frame.midY)
        }
        checkFriends([103, 100, 102, 104, 101], online: 3, theo: "Unknown")
        capture("chats")
        app.buttons["recent-100"].tap()
        XCTAssertTrue(app.staticTexts["Meet us at the pier?"].exists)
        XCTAssertFalse(send.isEnabled)
        capture("im")
        composer.tap()
        composer.typeText("Save my seat")
        capture("im-draft")
        nearby.tap()
        XCTAssertTrue(app.staticTexts["Starling Bay"].waitForExistence(timeout: 3))
        XCTAssertFalse(send.isEnabled)
        capture("nearby")
        composer.tap()
        composer.typeText("Hello")
        capture("nearby-draft")
        send.tap()
        XCTAssertTrue(app.staticTexts["You, Hello"].waitForExistence(timeout: 3))
        XCTAssertFalse(send.isEnabled)
        capture("nearby-reply")
        chats.tap()
        XCTAssertTrue(app.staticTexts["0 unread"].waitForExistence(timeout: 3))
        checkFriends([103, 100, 102, 101, 104], online: 4, theo: "Theo Lake")
        capture("read")
        app.buttons["friend-102"].tap()
        XCTAssertTrue(app.staticTexts["You, See you there!"].exists)
        XCTAssertFalse(send.isEnabled)
        app.buttons["Back to chats"].tap()
        app.buttons["friend-100"].tap()
        XCTAssertTrue(send.isEnabled)
        send.tap()
        XCTAssertTrue(app.staticTexts["You, Save my seat"].waitForExistence(timeout: 3))
        capture("im-reply")
        app.buttons["Back to chats"].tap()
        XCTAssertTrue(app.buttons["recent-100"].label.contains("Save my seat"))
        checkFriends([103, 100, 102, 104, 101], online: 3, theo: "Theo Lake")
        capture("recent-reply")
    }

    @MainActor
    func testEmptyChats() {
        let app = XCUIApplication()
        app.launchEnvironment["COVE_SAMPLE"] = "empty"
        app.launch()
        XCTAssertTrue(app.staticTexts["No instant messages yet"].waitForExistence(timeout: 10))
        capture("empty")
        app.buttons["Nearby"].tap()
        XCTAssertTrue(app.staticTexts["No messages yet"].waitForExistence(timeout: 3))
        capture("empty-nearby")
        let composer = app.descendants(matching: .any)["composer"]
        composer.tap()
        for _ in 0..<2 {
            composer.typeText("Again")
            app.buttons["Send"].tap()
        }
        XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label == %@", "You, Again")).count, 2)
        capture("repeat")
    }

    @MainActor
    func testEmotePreview() {
        let app = XCUIApplication()
        app.launchEnvironment["COVE_SAMPLE"] = "roster"
        app.launch()
        let friend = app.buttons["friend-101"]
        XCTAssertTrue(friend.waitForExistence(timeout: 10))
        friend.tap()
        let composer = app.descendants(matching: .any)["composer"]
        composer.tap()
        for text in ["/message", "try /me later", "/me", "/me's hat tips", "/me waves hello"] {
            composer.typeText(text)
            app.buttons["Send"].tap()
        }
        capture("emote-bubbles")
        for text in ["/message", "try /me later", "/me", "Your hat tips", "waves hello"] {
            XCTAssertTrue(app.staticTexts["You, " + text].exists)
        }
        app.buttons["Back to chats"].tap()
        capture("emote-preview")
        XCTAssertTrue(app.buttons["recent-101"].label.contains("You · waves hello"))
    }

    @MainActor
    func testFirstIM() {
        let app = XCUIApplication()
        app.launchEnvironment["COVE_SAMPLE"] = "roster"
        app.launch()
        XCTAssertTrue(app.staticTexts["No instant messages yet"].waitForExistence(timeout: 10))
        capture("roster")
        app.buttons["friend-101"].tap()
        XCTAssertTrue(app.staticTexts["No messages yet"].waitForExistence(timeout: 3))
        capture("empty-im")
        let composer = app.descendants(matching: .any)["composer"]
        composer.tap()
        let text = "Meet us down by the red lighthouse. We can walk to the pier together."
        composer.typeText(text)
        capture("multiline")
        app.buttons["Send"].tap()
        XCTAssertTrue(app.staticTexts["You, " + text].waitForExistence(timeout: 3))
        capture("wrapped")
    }

    @MainActor
    func testUnavailableChats() {
        let app = XCUIApplication()
        app.launchEnvironment["COVE_SAMPLE"] = "unavailable"
        app.launch()
        XCTAssertTrue(app.staticTexts["Couldn’t load chats"].waitForExistence(timeout: 10))
        capture("unavailable")
    }

    @MainActor
    private func capture(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
