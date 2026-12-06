// The player panel's Sources tab while its sources answer one by one (player panel board,
// "Sources loading"), on the Fixtures app's SourcesLoading scene: Home server lists one release at
// 0.45 s, Media folder can't match the title at 1.3 s, Example index lists five at 2.4 s, Archive
// example fails at 6.2 s, Second example takes too long at 20 s, and Old example is switched off.
// The panel opens on Sources by itself and asks at a moment the app says ahead, so each picture
// is taken at its moment from when the tab asked: 0.3 s, 1 s, 4 s, 12 s and 21 s. Each is attached to the
// test, kept, and checked against the rows' words.
//
//   xcodebuild -project apple/Kaeri.xcodeproj -scheme "Kaeri Mac Player" \
//     -destination platform=macOS -only-testing:KaeriMacPlayerTests/SourcesLoadingFlows test
//   xcodebuild -project apple/Kaeri.xcodeproj -scheme "Kaeri Player Flows" \
//     -destination "platform=iOS Simulator,name=<yours>" test
//
// KAERI_MEDIA (TEST_RUNNER_KAERI_MEDIA for xcodebuild) names the episode every source plays,
// and KAERI_HOME the folder the app keeps its data in; the scene's own otherwise.

import Vision
import XCTest
#if os(macOS)
import AppKit
#else
import UIKit
#endif

@MainActor
final class SourcesLoadingFlows: XCTestCase {
    /// The moments after the tab asked, and how far a picture may be from its moment.
    static let moments: [(name: String, at: TimeInterval)] = [("0s", 0.3), ("1s", 1), ("4s", 4), ("12s", 12), ("21s", 21)]
    static let leeway: TimeInterval = 0.3

    override func setUp() {
        continueAfterFailure = true
    }

    func testRowsAnswerOneByOne() throws {
        let app = launch()
        defer { app.terminate() }
        let marker = app.descendants(matching: .any)["panel-asks-at"]
        XCTAssertTrue(marker.waitForExistence(timeout: 120), "the player did not come up with the panel's moment")
        let label = marker.label
        let opens = try XCTUnwrap(Double(label), "no moment in \(label)") / 1000
        XCTAssertGreaterThan(opens - Date().timeIntervalSince1970, Self.moments[0].at, "the moment came before it was seen")

        // A picture takes a moment of its own: started early by half of it.
        let took = shoot(app).took
        var late: [String] = []
        for moment in Self.moments {
            let start = opens + moment.at - took / 2
            let wait = start - Date().timeIntervalSince1970
            if wait > 0 { Thread.sleep(forTimeInterval: wait) }
            let shot = shoot(app)
            let middle = shot.started + shot.took / 2 - opens
            let attachment = XCTAttachment(screenshot: shot.screenshot)
            attachment.name = "\(Self.form)-\(moment.name)"
            attachment.lifetime = .keepAlways
            add(attachment)
            print(String(format: "SourcesLoadingFlows: %@ taken at %.2f s (%.2f s to take)", moment.name, middle, shot.took))
            if abs(middle - moment.at) > Self.leeway { late.append("\(moment.name) at \(middle)") }
            check(app, at: moment.name)
            counted(on: shot.screenshot, at: moment.name, taken: middle)
        }
        XCTAssertTrue(late.isEmpty, "pictures off their moment: \(late)")
    }

    // MARK: What each moment says

    /// The rows' words at a moment, read after its picture in one look at the whole screen: what the
    /// board's frame says. Every label on screen is kept with the test should a word be missing.
    private func check(_ app: XCUIApplication, at moment: String) {
        guard let snapshot = try? app.snapshot() else { return XCTFail("no look at the screen at \(moment)") }
        var labels: [String] = []
        func walk(_ element: XCUIElementSnapshot) {
            if !element.label.isEmpty { labels.append(element.label) }
            element.children.forEach(walk)
        }
        walk(snapshot)
        let wanted: [(words: String, there: Bool, why: String)] = switch moment {
        case "0s": [
            ("Playing now", true, "the Sources tab is not open"),
            ("Switched off", true, "Old example does not say it is switched off at once"),
        ]
        case "1s": [("Asking", true, "no row says Asking at 1 s")]
        // A row that counts its seconds is read as plain Asking, so VoiceOver does not read it out
        // again each second (e721d9f7e): the count itself is checked on the picture.
        case "4s": [
            ("Couldn't match this title", true, "Media folder has not answered"),
            ("5 releases", true, "Example index has not listed its releases"),
        ]
        case "12s": [
            ("Didn't answer", true, "Archive example has not failed"),
        ]
        default: [
            ("Took too long", true, "Second example has not timed out"),
            ("Asking", false, "a row is still asked"),
        ]
        }
        var wrong = wanted.filter { want in labels.contains { $0.contains(want.words) } != want.there }
        // The rows still asked, each read as Asking exactly: Archive and Second example at 4 s,
        // Second example alone at 12 s.
        let asked = labels.filter { $0 == "Asking" }.count
        let still = Self.stillAsked[moment] ?? 0
        if asked < still {
            wrong.append(("Asking", true, "\(still) rows should be read as Asking, \(asked) are"))
        }
        guard !wrong.isEmpty else { return }
        let said = XCTAttachment(string: labels.joined(separator: "\n"))
        said.name = "\(Self.form)-\(moment)-labels"
        said.lifetime = .keepAlways
        add(said)
        XCTFail("\(moment): " + wrong.map(\.why).joined(separator: "; "))
    }

    /// How many rows are still asked, and count their seconds, at a moment.
    static let stillAsked: [String: Int] = ["4s": 2, "12s": 1]

    /// The seconds the still-asked rows count, read off the picture: "Asking · 3 s" counts from
    /// when the row first said Asking, about 0.6 s after the tab asked, and only from 3 s, so a
    /// picture at t shows from t − 2 to t.
    private func counted(on screenshot: XCUIScreenshot, at moment: String, taken: TimeInterval) {
        guard let still = Self.stillAsked[moment] else { return }
        let lines = Self.words(in: screenshot)
        let counts = lines.compactMap(Self.askingSeconds)
        let fits = counts.filter { Double($0) >= max(3, taken.rounded(.down) - 2) && Double($0) <= taken }
        guard fits.count < still else { return }
        let read = XCTAttachment(string: lines.joined(separator: "\n"))
        read.name = "\(Self.form)-\(moment)-read"
        read.lifetime = .keepAlways
        add(read)
        XCTFail("\(moment): \(still) rows should count their seconds on screen, about \(Int(taken)) s; read \(counts)")
    }

    /// The seconds in a line that reads "Asking · 4 s"; the dot may be read as another mark.
    static func askingSeconds(_ line: String) -> Int? {
        guard let match = line.firstMatch(of: /Asking\s*\S?\s*(\d+)\s*s\b/) else { return nil }
        return Int(match.1)
    }

    /// Every line of text a picture shows, upright, as Vision reads it.
    static func words(in screenshot: XCUIScreenshot) -> [String] {
        #if os(macOS)
        guard let image = screenshot.image.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return [] }
        #else
        // The landscape screen's picture, drawn upright for Vision.
        let picture = screenshot.image
        let upright = UIGraphicsImageRenderer(size: picture.size, format: {
            let format = UIGraphicsImageRendererFormat()
            format.scale = picture.scale
            return format
        }()).image { _ in picture.draw(at: .zero) }
        guard let image = upright.cgImage else { return [] }
        #endif
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = false
        do {
            try VNImageRequestHandler(cgImage: image).perform([request])
        } catch {
            return ["Vision could not read the picture: \(error)"]
        }
        return (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }
    }

    // MARK: Launching and pictures

    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        var arguments = ["-KaeriScene", "sourcesloading", "-KaeriPlayerShot", "panel-sources-loading"]
        let environment = ProcessInfo.processInfo.environment
        if let media = environment["KAERI_MEDIA"], !media.isEmpty {
            arguments += ["-KaeriMedia", media]
        }
        if let home = environment["KAERI_HOME"], !home.isEmpty {
            arguments += ["-KaeriHome", home]
            app.launchEnvironment["KAERI_HOME_OVERRIDE"] = home
        }
        #if os(macOS)
        // A window of its own size each time, not the last run's, and never full screen.
        arguments += ["-ApplePersistenceIgnoreState", "YES"]
        #else
        XCUIDevice.shared.orientation = .landscapeLeft
        #endif
        app.launchArguments = arguments
        app.launch()
        return app
    }

    /// The form the pictures are named for.
    static var form: String {
        #if os(macOS)
        "mac"
        #else
        UIDevice.current.userInterfaceIdiom == .pad ? "ipad" : "iphone"
        #endif
    }

    /// The screen as it is now: the app's window on the Mac, the whole Simulator screen otherwise.
    private func shoot(_ app: XCUIApplication) -> (screenshot: XCUIScreenshot, started: TimeInterval, took: TimeInterval) {
        let started = Date().timeIntervalSince1970
        #if os(macOS)
        let screenshot = app.windows.firstMatch.screenshot()
        #else
        let screenshot = XCUIScreen.main.screenshot()
        #endif
        return (screenshot, started, Date().timeIntervalSince1970 - started)
    }
}
