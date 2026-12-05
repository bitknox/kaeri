// The room name board's frames that only a touch reaches: your own face's (iPhone) or row's
// (iPad) long press, the room's More with Change your name…, and Settings' field typed in.
// The room is staged as shots.sh stages it (playing:room=namefirst), with no name chosen.

import XCTest

@MainActor
final class RoomNameFlows: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// Your own face (iPhone) or row (iPad) held: its menu, titled with the name, has Change your
    /// name….
    func testYourOwnFaceOrRowHeld() throws {
        let app = launch(["-KaeriScene", "playing", "-KaeriRoom", "namefirst"], home: "room-namefirst-held")
        defer { app.terminate() }
        // iPad's room has no More of the phone's; your own row is what comes up.
        let own = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", ", you,")).firstMatch
        XCTAssertTrue(own.waitForExistence(timeout: 120), "the room did not come up with your own face or row")
        let change = changeItem(app)
        var opened = false
        for _ in 0..<4 where !opened {
            if own.exists, own.isHittable { press(own.frame, for: 1.2) }
            opened = change.waitForExistence(timeout: 3)
        }
        // The menu settles with the face lifted above it.
        Thread.sleep(forTimeInterval: 1.5)
        keep("\(Self.form)-room-name-held")
        XCTAssertTrue(opened, "holding your own face or row showed no Change your name…")
    }

    /// The room's More lists Change your name… after Copy invite link.
    func testTheRoomsMoreHasChangeYourName() throws {
        try XCTSkipIf(Self.form == "ipad", "iPad's room has its row's menu, not the phone's More")
        let app = launch(["-KaeriScene", "playing", "-KaeriRoom", "namefirst"], home: "room-namefirst-more")
        defer { app.terminate() }
        let more = app.buttons["room-more"].firstMatch
        XCTAssertTrue(more.waitForExistence(timeout: 120), "the room did not come up")
        let change = changeItem(app)
        var opened = false
        for _ in 0..<4 where !opened {
            if more.exists, more.isHittable { tap(more.frame) }
            opened = change.waitForExistence(timeout: 3)
        }
        Thread.sleep(forTimeInterval: 1)
        keep("\(Self.form)-room-name-more")
        XCTAssertTrue(opened, "More showed no Change your name…")
    }

    /// Settings ▸ Playback ▸ Watch together: Ada typed into the field. `-KaeriScroll 3` brings
    /// its row into view, since the list makes rows only as they scroll in.
    func testSettingsFieldTypedIn() throws {
        let app = launch(["-KaeriScene", "watching", "-KaeriSection", "settings", "-KaeriPane", "playback",
                          "-KaeriScroll", "3"], home: "settings-name")
        defer { app.terminate() }
        // On iPhone the field carries the identifier; iPad's Settings row takes it over, the
        // field inside it.
        let marked = app.descendants(matching: .any)["room-name-setting"].firstMatch
        XCTAssertTrue(marked.waitForExistence(timeout: 60), "Settings has no name field in view")
        let field = marked.elementType == .textField ? marked : marked.textFields.firstMatch
        Thread.sleep(forTimeInterval: 1.5)
        keep("\(Self.form)-settings-name-empty")
        field.tap()
        field.typeText("Ada") // i18n-skip
        Thread.sleep(forTimeInterval: 1)
        keep("\(Self.form)-settings-name-typing")
        XCTAssertEqual(field.value as? String, "Ada") // i18n-skip
    }

    private func changeItem(_ app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any)
            .matching(NSPredicate(format: "label BEGINSWITH %@", "Change your name")).firstMatch // i18n-skip
    }

    /// Touches go to the element's place through SpringBoard: one on the app's own element waits
    /// for the app to go idle, which the playing room never does.
    private func tap(_ frame: CGRect) {
        point(frame).tap()
    }

    private func press(_ frame: CGRect, for seconds: TimeInterval) {
        point(frame).press(forDuration: seconds)
    }

    private func point(_ frame: CGRect) -> XCUICoordinate {
        XCUIApplication(bundleIdentifier: "com.apple.springboard")
            .coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: frame.midX, dy: frame.midY))
    }

    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }

    private func launch(_ arguments: [String], home name: String) -> XCUIApplication {
        let app = XCUIApplication()
        var arguments = arguments
        if let home = ProcessInfo.processInfo.environment["KAERI_HOME"], !home.isEmpty {
            let own = home + "/" + name
            try? FileManager.default.createDirectory(atPath: own, withIntermediateDirectories: true)
            arguments += ["-KaeriHome", own]
            app.launchEnvironment["KAERI_HOME_OVERRIDE"] = own
        }
        XCUIDevice.shared.orientation = .portrait
        app.launchArguments = arguments
        app.launch()
        return app
    }

    static var form: String {
        UIDevice.current.userInterfaceIdiom == .pad ? "ipad" : "iphone"
    }
}
