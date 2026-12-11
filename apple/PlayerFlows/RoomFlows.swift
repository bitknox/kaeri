// The room's frames that only a tap reaches: the More menu on iPhone, a system menu that no code
// can open. The room is staged as shots.sh stages it (playing:room=menu), then More is tapped and
// the screen kept.

import XCTest

@MainActor
final class RoomFlows: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// The More menu is the iPhone's alone: the iPad's room column has its actions in its header,
    /// checked by the column's tests below.
    private func onlyOnIPhone() throws {
        try XCTSkipUnless(Self.form == "iphone", "the room's More menu is iPhone-only; the iPad's column header holds Leave, Details and Invite")
    }

    private func onlyOnIPad() throws {
        try XCTSkipUnless(Self.form == "ipad", "the room column's header is the iPad's; the iPhone has the More menu")
    }

    /// The upright room's More: Leave the room first, then Details, Copy invite link and Move to
    /// a new room.
    func testTheRoomsMoreMenu() throws {
        try onlyOnIPhone()
        let app = launch(room: "menu")
        defer { app.terminate() }
        // Home's own More waits behind the player: the room's has an identifier of its own.
        let more = app.buttons["room-more"].firstMatch
        XCTAssertTrue(more.waitForExistence(timeout: 120), "the room did not come up with its More button")
        // Soon: the Fixtures episode is a minute long, and the room's scene starts 12 s in. A tap
        // before the room takes touches is lost, so it is tried again.
        let leave = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label BEGINSWITH %@", "Leave the room")).firstMatch
        let opened = open(more, showing: leave)
        Thread.sleep(forTimeInterval: 1)
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = "\(Self.form)-room-menu"
        picture.lifetime = .keepAlways
        add(picture)
        XCTAssertTrue(opened, "More did not open its menu")
    }

    /// The upright room's More stays open while the room goes on: a seek by someone else (which
    /// moves your player and posts a line) and a chat line both come 12 s after the scene is up.
    func testTheMoreMenuStaysOpenThroughASeek() throws { try menuStaysOpen("menuseek") }
    func testTheMoreMenuStaysOpenThroughAChatLine() throws { try menuStaysOpen("menusay") }

    private func menuStaysOpen(_ scene: String) throws {
        try onlyOnIPhone()
        let app = launch(room: scene)
        defer { app.terminate() }
        let more = app.buttons["room-more"].firstMatch
        XCTAssertTrue(more.waitForExistence(timeout: 120), "the room did not come up with its More button")
        let leave = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label BEGINSWITH %@", "Leave the room")).firstMatch
        XCTAssertTrue(open(more, showing: leave), "More did not open its menu")
        keep("\(Self.form)-\(scene)-open")
        // Past the event, which comes 12 s after the scene is up.
        Thread.sleep(forTimeInterval: 16)
        keep("\(Self.form)-\(scene)-after")
        // A few seconds' look, not one: with the menu open over the playing room, one look took
        // 24 s and a later one came back empty with the menu on screen (5 December). A closed
        // menu never opens again by itself, so the wait hides no close.
        XCTAssertTrue(leave.waitForExistence(timeout: 5), "the menu closed during \(scene)")
    }

    /// The iPad's column: More's actions are in its header, Leave and Details, and Invite, whose
    /// panel copies the link and moves to a new room. The panel stays open while the room goes on,
    /// through a seek by someone else and a chat line, as the iPhone's menu does.
    func testTheColumnsInviteStaysOpenThroughASeek() throws { try inviteStaysOpen("menuseek") }
    func testTheColumnsInviteStaysOpenThroughAChatLine() throws { try inviteStaysOpen("menusay") }

    private func inviteStaysOpen(_ scene: String) throws {
        try onlyOnIPad()
        let app = launch(room: scene)
        defer { app.terminate() }
        let invite = app.buttons["Invite"].firstMatch
        XCTAssertTrue(invite.waitForExistence(timeout: 120), "the room's column did not come up with Invite")
        XCTAssertTrue(app.buttons["Details"].firstMatch.exists, "the column's header has no Details")
        XCTAssertTrue(app.buttons["Leave"].firstMatch.exists, "the column's header has no Leave")
        // The scene stages for a few seconds after the column shows: a panel opened before then
        // closes as the picture comes.
        Thread.sleep(forTimeInterval: 4)
        let copy = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Copy link")).firstMatch
        XCTAssertTrue(open(invite, showing: copy), "Invite did not open its panel")
        let move = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Move to a new room")).firstMatch
        XCTAssertTrue(move.exists, "the Invite panel has no Move to a new room")
        keep("\(Self.form)-\(scene)-open")
        // Past the event, which comes 12 s after the scene is up.
        Thread.sleep(forTimeInterval: 16)
        keep("\(Self.form)-\(scene)-after")
        // A few seconds' look, as the iPhone's menu check: a closed panel never opens again by itself.
        XCTAssertTrue(copy.waitForExistence(timeout: 5), "the Invite panel closed during \(scene)")
    }

    /// Taps More until its menu shows. The tap goes to More's place on the screen through
    /// SpringBoard: a tap on the app's own element then waits for the app to go idle, which it
    /// doesn't while the menu is open over the playing room, so the wait outlasts the episode.
    /// An open menu hides what is behind it, More too, so it is tapped again only while it is
    /// still there to tap.
    private func open(_ more: XCUIElement, showing leave: XCUIElement) -> Bool {
        let screen = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        for _ in 0..<4 {
            if more.exists, more.isHittable {
                let frame = more.frame
                screen.coordinate(withNormalizedOffset: .zero)
                    .withOffset(CGVector(dx: frame.midX, dy: frame.midY))
                    .tap()
            }
            if leave.waitForExistence(timeout: 3) { return true }
        }
        return false
    }

    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }

    private func launch(room scene: String) -> XCUIApplication {
        let app = XCUIApplication()
        var arguments = ["-KaeriScene", "playing", "-KaeriRoom", scene]
        if let home = ProcessInfo.processInfo.environment["KAERI_HOME"], !home.isEmpty {
            let own = home + "/room-" + scene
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
