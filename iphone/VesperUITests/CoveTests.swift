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
    func testInterruptedChatsReopenOffline() throws {
        let app = XCUIApplication()
        app.launchEnvironment["COVE_SAMPLE"] = "offline"
        app.launchEnvironment["COVE_SAMPLE_HISTORY"] = UUID().uuidString.lowercased()
        app.launch()
        let composer = app.descendants(matching: .any)["composer"]
        let send = app.buttons["Send"]
        let newest = app.staticTexts["Harbor log 120"]
        let recent = app.buttons["recent-00000000-0000-4000-8000-000000000100"]
        // Each visible line with its distance above the composer.
        func linesInView(_ log: String = "Harbor log") -> [(label: String, above: CGFloat)] {
            let lines = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", log))
            return lines.allElementsBoundByIndex.filter(\.isHittable)
                .map { ($0.label, composer.frame.minY - $0.frame.maxY) }.sorted { $0.above < $1.above }
        }
        func lastInView(_ log: String = "Harbor log") throws -> String {
            try XCTUnwrap(linesInView(log).first { $0.above > 20 }).label
        }
        func relaunch() {
            app.terminate()
            app.launch()
        }
        XCTAssertTrue(recent.waitForExistence(timeout: 10))
        recent.tap()
        XCTAssertTrue(newest.waitForExistence(timeout: 5))
        XCTAssertTrue(newest.isHittable)
        capture("history-newest")
        relaunch()
        XCTAssertTrue(newest.waitForExistence(timeout: 10))
        XCTAssertTrue(newest.isHittable)

        composer.tap()
        composer.typeText("Reading back")
        for _ in 0..<3 { app.scrollViews.firstMatch.swipeDown() }
        let before = linesInView()
        XCTAssertFalse(before.contains { $0.label == "Harbor log 120" })
        capture("history-reading")
        relaunch()
        XCTAssertTrue(composer.waitForExistence(timeout: 10))
        XCTAssertEqual(composer.value as? String, "Reading back")
        XCTAssertFalse(send.isEnabled)
        capture("history-reading-reopened")
        // Reopening lines up the nearest message, so nothing moves more than half a row.
        let line = try lastInView()
        let above = try XCTUnwrap(before.first { $0.label == line }).above
        let reopened = composer.frame.minY - app.staticTexts[line].frame.maxY
        XCTAssertEqual(reopened, above, accuracy: 28)
        XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label == %@", line)).count, 1)

        // Nearby was left 640 messages back.
        let old = app.staticTexts["Tide log 60"]
        app.buttons["Nearby"].tap()
        XCTAssertTrue(old.waitForExistence(timeout: 10))
        composer.tap()
        composer.typeText("Unsent nearby")
        relaunch()
        XCTAssertTrue(old.waitForExistence(timeout: 10))
        XCTAssertEqual(try lastInView("Tide log"), "Tide log 60")
        XCTAssertEqual(composer.value as? String, "Unsent nearby")
        capture("nearby-reopened")
        app.buttons["Chats"].tap()
        XCTAssertTrue(recent.waitForExistence(timeout: 5))
        relaunch()
        XCTAssertTrue(recent.waitForExistence(timeout: 10))
        XCTAssertFalse(composer.exists)
        capture("chats-reopened")
        recent.tap()
        XCTAssertEqual(composer.value as? String, "Reading back")
        XCTAssertEqual(try lastInView(), line)
        for _ in 0..<2 {
            app.buttons["Nearby"].tap()
            XCTAssertEqual(try lastInView("Tide log"), "Tide log 60")
            app.buttons["Chats"].tap()
            recent.tap()
            XCTAssertEqual(try lastInView(), line)
        }
        composer.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        XCTAssertEqual(try lastInView(), line)
        XCTAssertEqual(composer.frame.minY - app.staticTexts[line].frame.maxY, reopened, accuracy: 1)
        capture("history-reading-keyboard")

        app.launchEnvironment["COVE_SAMPLE"] = "populated"
        relaunch()
        XCTAssertTrue(composer.waitForExistence(timeout: 10))
        XCTAssertEqual(try lastInView(), line)
        send.tap()
        let sent = app.staticTexts["You, Reading back"]
        assertNewestInView([sent, app.staticTexts["Aye, Reading back"]])
        composer.tap()
        composer.typeText("Newest stays in view")
        assertNewestInView([sent, app.staticTexts["Aye, Reading back"]])
        capture("history-sent")
        relaunch()
        assertNewestInView([sent, app.staticTexts["Aye, Reading back"]])
        XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label == 'You, Reading back'")).count, 1)
    }

    @MainActor
    func testNewestStaysInView() {
        let app = XCUIApplication()
        app.launchEnvironment["COVE_SAMPLE"] = "empty"
        app.launchEnvironment["COVE_SAMPLE_HISTORY"] = UUID().uuidString.lowercased()
        app.launch()
        let composer = app.descendants(matching: .any)["composer"]
        func exchange(_ text: String) {
            composer.tap()
            composer.typeText(text)
            app.buttons["Send"].tap()
            assertNewestInView([app.staticTexts["You, " + text], app.staticTexts["Aye, " + text]])
        }
        app.buttons["Nearby"].tap()
        XCTAssertTrue(app.staticTexts["No messages yet"].waitForExistence(timeout: 10))
        exchange("At once")
        let retry = app.buttons["Retry"]
        for count in 1...2 {
            composer.tap()
            composer.typeText("No answer")
            app.buttons["Send"].tap()
            XCTAssertTrue(retry.waitForExistence(timeout: 5))
            XCTAssertTrue(retry.waitForNonExistence(timeout: 5))
            assertNewestInView([app.staticTexts.matching(identifier: "You, No answer").element(boundBy: count - 1)])
        }
        capture("retry-gone")
        for text in ["One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight"] { exchange(text) }
        capture("nearby-answered")

        app.terminate()
        app.launchEnvironment["COVE_SAMPLE"] = "populated"
        app.launchEnvironment["COVE_SAMPLE_HISTORY"] = UUID().uuidString.lowercased()
        app.launch()
        app.buttons["recent-00000000-0000-4000-8000-000000000100"].tap()
        assertNewestInView([app.staticTexts["Harbor log 120"]])
        exchange("Nine")
        app.scrollViews.firstMatch.swipeDown()
        app.scrollViews.firstMatch.swipeDown()
        XCTAssertFalse(app.staticTexts["You, Nine"].isHittable)
        composer.tap()
        composer.typeText("Ten")
        app.buttons["Send"].tap()
        assertNewestInView([app.staticTexts["You, Ten"], app.staticTexts["Aye, Ten"]])
        capture("im-answered")

        // An answer that arrives while reading back must not move the reader.
        composer.tap()
        composer.typeText("Answer later")
        app.buttons["Send"].tap()
        XCTAssertTrue(app.staticTexts["You, Answer later"].waitForExistence(timeout: 5))
        for _ in 0..<2 { app.scrollViews.firstMatch.swipeDown() }
        let line = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Harbor log'"))
            .allElementsBoundByIndex.first(where: \.isHittable)
        guard let label = line?.label else { return XCTFail("Expected an older message in view") }
        let place = app.staticTexts[label].frame
        Thread.sleep(forTimeInterval: 10)
        XCTAssertEqual(app.staticTexts[label].frame, place)
        capture("im-reading-undisturbed")
        for _ in 0..<4 { app.scrollViews.firstMatch.swipeUp() }
        assertNewestInView([app.staticTexts["Aye, Answer later"]])
    }

    @MainActor
    func testEarlierMessagesKeepThePlace() {
        let app = XCUIApplication()
        app.launchEnvironment["COVE_SAMPLE"] = "offline"
        app.launchEnvironment["COVE_SAMPLE_HISTORY"] = UUID().uuidString.lowercased()
        app.launch()
        let recent = app.buttons["recent-00000000-0000-4000-8000-000000000100"]
        XCTAssertTrue(recent.waitForExistence(timeout: 10))
        // Only a restart leaves earlier messages to load.
        app.terminate()
        app.launch()
        XCTAssertTrue(recent.waitForExistence(timeout: 10))
        recent.tap()
        let earlier = app.buttons["Earlier messages"]
        for _ in 0..<12 where !(earlier.exists && earlier.isHittable) { app.scrollViews.firstMatch.swipeDown() }
        let oldest = app.staticTexts["Harbor log 70"]
        XCTAssertTrue(oldest.isHittable)
        Thread.sleep(forTimeInterval: 0.7)
        let place = oldest.frame.minY
        capture("before-earlier")
        earlier.tap()
        Thread.sleep(forTimeInterval: 0.7)
        capture("earlier")
        XCTAssertTrue(oldest.isHittable)
        XCTAssertEqual(oldest.frame.minY, place, accuracy: 1)
        app.scrollViews.firstMatch.swipeDown()
        XCTAssertTrue(app.staticTexts["Harbor log 69"].waitForExistence(timeout: 5))
    }

    /// The last message must sit right above the composer.
    @MainActor
    private func assertNewestInView(_ newest: [XCUIElement], line: UInt = #line) {
        let app = XCUIApplication()
        for message in newest {
            XCTAssertTrue(message.waitForExistence(timeout: 10), line: line)
        }
        Thread.sleep(forTimeInterval: 0.7)
        for message in newest { XCTAssertTrue(message.isHittable, line: line) }
        let gap = app.descendants(matching: .any)["composer"].frame.minY - newest[newest.count - 1].frame.maxY
        XCTAssertGreaterThan(gap, 20, line: line)
        XCTAssertLessThan(gap, 50, line: line)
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
