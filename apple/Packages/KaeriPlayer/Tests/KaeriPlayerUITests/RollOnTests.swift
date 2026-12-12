// Rolling on to the next episode: the last frame stays over the video until the next episode's
// first frame and crossfades into it, never through black or the ground (U1). With no picture up
// to hold, the ground alone for 600 ms, so a warmed episode goes from the ground straight to its
// picture, and a starting screen that does show stays its 0.6 s.

import KaeriKit
import KaeriPlayer
import Foundation
import Testing

@testable import KaeriPlayerUI

@MainActor
struct RollOnTests {
    /// Episode 7 playing, with Up next for 8; `pictured: false` for one whose picture never came.
    func playing(_ rig: Rig, pictured: Bool = true) async throws {
        rig.model.apply(.playbackStaged(id: 900_001, title: "Stardust Wayfarer", episode: "7", episodeTitle: nil, speed: 1))
        #expect(!rig.model.startingQuiet, "a start of its own shows the starting screen at once")
        try await rig.opened(1)
        if pictured {
            rig.mpv.emit(.playbackRestart)
            try await until("the picture") { rig.model.hasPicture }
        }
        rig.ui(1, .upNext(next: NextEpisode(number: "8", title: nil, thumbnail: nil), auto: true, endingAt: 42, countdown: 10, stillWatchingAfter: 3))
    }

    /// The engine stages episode 8 and loads its file into the same mpv.
    func nextLoads(_ rig: Rig) async throws {
        rig.model.apply(.playbackStaged(id: 900_001, title: "Stardust Wayfarer", episode: "8", episodeTitle: nil, speed: 1))
        rig.ui(2, .starting(id: 900_001, title: "Stardust Wayfarer", episode: "8", episodeTitle: nil, coverUrl: nil, bannerUrl: nil))
        rig.ops(1, [.stop])
        rig.ops(2, [.load(url: "/media/8.mkv", options: [])])
        await rig.handedOver()
        rig.mpv.startFile()
    }

    func firstFrame(_ rig: Rig) async throws {
        rig.mpv.emit(.playbackRestart)
        try await until("the next picture") { rig.model.hasPicture }
    }

    /// A roll starts the next playback from nothing of the last one's place: mpv plays the old
    /// file until the next starts, and the old episode's end must not read as the new one's
    /// (F56: Up next for episode 10 came from episode 8's last seconds as 9 started).
    @Test func theNextPlaybackStartsFromNothingOfTheLastOnesPlace() async throws {
        let rig = Rig()
        try await playing(rig)
        rig.mpv.emit(.property(name: "duration", value: .double(1500)))
        rig.mpv.emit(.property(name: "time-pos", value: .double(1490)))
        try await until("near the end") { rig.model.position == 1490 && rig.model.duration == 1500 }
        rig.model.apply(.playbackStaged(id: 900_001, title: "Stardust Wayfarer", episode: "8", episodeTitle: nil, speed: 1))
        rig.ui(2, .starting(id: 900_001, title: "Stardust Wayfarer", episode: "8", episodeTitle: nil, coverUrl: nil, bannerUrl: nil))
        #expect(rig.model.position == 0)
        #expect(rig.model.duration == nil)
        // The old file's reports, still coming, leave it there.
        rig.mpv.emit(.property(name: "time-pos", value: .double(1490.5)))
        rig.mpv.emit(.property(name: "duration", value: .double(1500)))
        rig.mpv.emit(.property(name: "pause", value: .flag(true)))
        try await until("the reports read") { rig.model.paused }
        #expect(rig.model.position == 0, "not the old file's place")
        #expect(rig.model.duration == nil, "not the old file's length")
        // The next file's own are its place.
        rig.ops(1, [.stop])
        rig.ops(2, [.load(url: "/media/8.mkv", options: [])])
        await rig.handedOver()
        rig.mpv.startFile()
        rig.mpv.emit(.property(name: "duration", value: .double(1440)))
        rig.mpv.emit(.property(name: "time-pos", value: .double(0.5)))
        try await until("the next file's place") { rig.model.position == 0.5 && rig.model.duration == 1440 }
    }

    @Test func aWarmedRollOnGoesFromTheGroundStraightToThePicture() async throws {
        let rig = Rig()
        try await playing(rig, pictured: false)
        rig.model.playNext()
        try await nextLoads(rig)
        #expect(rig.model.startingQuiet, "the ground alone")
        rig.step(.milliseconds(400))
        try await firstFrame(rig)
        #expect(rig.model.starting == nil)
        #expect(!rig.model.startingHeld)
        #expect(rig.model.startingQuiet, "no starting screen while the ground fades to the picture")
        try await afterTurns("the fade's wait") { rig.time.sleeping(PlayerTiming.rollOnPictureFades) }
        rig.step(PlayerTiming.rollOnPictureFades)
        try await afterTurns("quiet over") { !rig.model.startingQuiet }
    }

    @Test func aSlowRollOnShowsTheStartingScreenAt600msAndHoldsIt() async throws {
        let rig = Rig()
        try await playing(rig, pictured: false)
        // The engine rolled on by itself at the end.
        rig.model.apply(.playbackEnded(watched: true, ending: .complete(next: "8"), rollingOn: true))
        try await nextLoads(rig)
        #expect(rig.model.startingQuiet)
        try await afterTurns("the quiet's wait") { rig.time.sleeping(PlayerTiming.rollOnQuiet) }
        rig.step(.milliseconds(600))
        try await afterTurns("the starting screen") { !rig.model.startingQuiet }

        // The first frame 100 ms after the screen came: it stays up until 1.2 s.
        rig.step(.milliseconds(100))
        try await firstFrame(rig)
        #expect(rig.model.startingHeld, "held its 0.6 s")
        try await afterTurns("the hold's wait") { rig.time.sleeping(.milliseconds(500)) }
        rig.step(.milliseconds(500))
        try await afterTurns("the hold over") { !rig.model.startingHeld }
    }

    @Test func aStartingScreenUpLongEnoughIsNotHeld() async throws {
        let rig = Rig()
        try await playing(rig, pictured: false)
        rig.model.playNext()
        try await nextLoads(rig)
        try await afterTurns("the quiet's wait") { rig.time.sleeping(PlayerTiming.rollOnQuiet) }
        rig.step(.milliseconds(600))
        try await afterTurns("the starting screen") { !rig.model.startingQuiet }
        rig.step(.seconds(2))
        try await firstFrame(rig)
        #expect(!rig.model.startingHeld)
    }

    @Test func aStartAfterTheRollOnLapsedShowsAtOnce() async throws {
        let rig = Rig()
        try await playing(rig, pictured: false)
        rig.model.playNext()
        // Nothing came of it; much later the viewer picks an episode.
        rig.step(.seconds(30))
        try await nextLoads(rig)
        #expect(!rig.model.startingQuiet)
        try await firstFrame(rig)
        #expect(!rig.model.startingHeld)
    }

    // MARK: The last frame held (U1)

    /// Play now at the end of the count: the last frame stays up through the stop and the load,
    /// with no starting screen and no ground, and goes when the next episode's first frame is up.
    @Test func aRollOnHoldsTheLastFrameUntilTheNextFirstFrame() async throws {
        let rig = Rig()
        try await playing(rig)
        rig.model.playNext()
        try await nextLoads(rig)
        #expect(rig.model.rollHeld, "held from the stop")
        #expect(rig.model.pictureHeld)
        #expect(!rig.model.startingQuiet && !rig.model.startingHeld, "no ground, no starting screen")
        try await until("the frame taken") { rig.model.heldPicture != nil }
        #expect(rig.model.heldPicture?.roll == true, "it crossfades on standard")

        try await firstFrame(rig)
        #expect(!rig.model.rollHeld, "the next picture is up under it")
        #expect(!rig.model.startingHeld, "no starting screen after it either")
        #expect(rig.model.heldPicture != nil, "kept a moment for the crossfade")
        try await until("the held frame dropped") { rig.model.heldPicture == nil }
    }

    /// The engine's own roll at the end (a room's move on comes the same way): held the same.
    @Test func theEnginesOwnRollOnHoldsTheLastFrameToo() async throws {
        let rig = Rig()
        try await playing(rig)
        rig.model.apply(.playbackEnded(watched: true, ending: .complete(next: "8"), rollingOn: true))
        try await nextLoads(rig)
        #expect(rig.model.rollHeld)
        try await firstFrame(rig)
        #expect(!rig.model.rollHeld)
    }

    /// A next episode slow to come keeps the frame, with the loading line over it from a second.
    @Test func aSlowRollOnShowsTheLoadingLineOverTheFrame() async throws {
        let rig = Rig()
        try await playing(rig)
        rig.model.playNext()
        try await nextLoads(rig)
        rig.step(.milliseconds(900))
        #expect(!rig.model.showsBufferingLine)
        rig.step(.milliseconds(200))
        #expect(rig.model.showsBufferingLine, "the line from a second")
        #expect(rig.model.rollHeld, "still the frame, not the starting screen")
        try await firstFrame(rig)
        #expect(!rig.model.showsBufferingLine)
    }

    /// A next episode that fails before its first frame: the frame goes at once, for the
    /// player's own error to show as it always does.
    @Test func aFailedRollOnLetsTheFrameGoAtOnce() async throws {
        let rig = Rig()
        try await playing(rig)
        rig.model.playNext()
        try await nextLoads(rig)
        try await until("the frame taken") { rig.model.heldPicture != nil }
        rig.model.apply(.playbackEnded(watched: false, ending: .failed, rollingOn: false))
        #expect(!rig.model.rollHeld)
        #expect(rig.model.heldPicture == nil, "no crossfade")
    }

    /// Only a roll holds: an episode picked without one starts as before.
    @Test func aLoadWithoutARollOnHoldsNothing() async throws {
        let rig = Rig()
        try await playing(rig)
        try await nextLoads(rig)
        #expect(!rig.model.rollHeld)
        #expect(rig.model.heldPicture == nil)
    }
}
