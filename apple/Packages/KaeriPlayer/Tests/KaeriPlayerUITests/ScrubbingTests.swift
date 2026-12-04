// Seek previews from the hidden mpv, the scrubbing pace, the subtitles' lift and the starting
// screen's line.

import KaeriKit
import KaeriPlayer
import Foundation
import Testing

@testable import KaeriPlayerUI
@testable import KaeriStore

@MainActor
struct PreviewTests {
    @Test func scrubbingOpensTheStreamInAHiddenMpvWithItsHeadersAndSeeksByKeyframes() async throws {
        let rig = Rig()
        try await rig.opened(url: "https://cdn.example/7.m3u8", options: [
            MpvOption(name: "http-header-fields", value: "Referer: https://site.example/"),
            MpvOption(name: "start", value: "600"),
            MpvOption(name: "force-media-title", value: "Stardust Wayfarer · Episode 7"),
        ])
        rig.model.scrub(to: 30)
        let preview = try #require(rig.previews.first)
        try await until("the load") { !preview.calls.isEmpty }
        #expect(preview.begun)
        // It opens at 30 s, which its precise seeks take it to exactly.
        #expect(preview.calls == [.load(url: "https://cdn.example/7.m3u8", options: [
            "http-header-fields": "Referer: https://site.example/", "start": "30.0",
        ])])
        #expect(rig.model.preview.layer != nil)
        #expect(SeekPreview.mpv().configuration.options["hr-seek"] == nil, "precise unless asked")
        // Until its first frame mpv refuses seeks: they wait, the newest only.
        rig.model.scrub(to: 31)
        rig.model.scrub(to: 32)
        #expect(preview.calls.count == 1, "\(preview.calls)")
        // The preview comes up when its frame does, and the newest seek goes then.
        preview.emit(.playbackRestart)
        try await until("the frame") { rig.model.preview.ready }
        await rig.model.preview.settled()
        #expect(!preview.calls.contains(.seek(seconds: 31, mode: .keyframe)), "\(preview.calls)")
        #expect(preview.calls.suffix(2) == [.seek(seconds: 32, mode: .keyframe), .seek(seconds: 32, mode: .absolute)])
        // While mpv works on one seek, only the newest waits.
        rig.model.scrub(to: 33)
        rig.model.scrub(to: 34)
        rig.model.scrub(to: 35)
        await rig.model.preview.settled()
        #expect(preview.calls.contains(.seek(seconds: 35, mode: .keyframe)), "the newest seek")
        #expect(rig.previews.count == 1, "one preview for the file")
        #expect(!preview.calls.contains(.seek(seconds: 34, mode: .keyframe)), "\(preview.calls)")
        // Resting there, the frame is the one at 35 s exactly, not its keyframe's; one passed
        // by is never sought exactly.
        #expect(preview.calls.last == .seek(seconds: 35, mode: .absolute), "\(preview.calls)")
        #expect(!preview.calls.contains(.seek(seconds: 33, mode: .absolute)), "\(preview.calls)")

        // Another file is another preview's.
        rig.mpv.startFile()
        try await until("the preview closed") { preview.ended }
        #expect(rig.model.preview.layer == nil)
    }

    @Test func hoveringTheSeekLineOpensThePreviewAndLeavesThePlaybackAlone() async throws {
        let rig = Rig()
        try await rig.opened()
        let calls = rig.mpv.calls.count
        rig.model.hover(at: 20)
        #expect(rig.model.hovering == 20)
        let preview = try #require(rig.previews.first)
        try await until("the preview loaded") { !preview.calls.isEmpty }
        preview.emit(.playbackRestart)
        try await until("the frame") { rig.model.preview.ready }
        await rig.model.preview.settled()
        #expect(preview.calls.count == 1, "the opening is at 20 s: nothing to seek")
        rig.model.hover(at: 25)
        await rig.model.preview.settled()
        #expect(preview.calls.suffix(2) == [.seek(seconds: 25, mode: .keyframe), .seek(seconds: 25, mode: .absolute)],
                "the preview there, exactly once the pointer rests: \(preview.calls)")
        #expect(rig.mpv.calls.count == calls, "the playback stays where it is")
        #expect(rig.controls.isEmpty, "nothing for the engine")
        rig.model.hover(at: nil)
        #expect(rig.model.hovering == nil)
        #expect(!preview.ended, "kept for the next hover")
    }

    /// In a room, a held scrub moves only the line and the preview: each seek the player made
    /// would be the viewer's, and the room's (F44). Lifting the finger seeks once.
    @Test func aScrubInARoomSeeksOnlyWhenTheFingerLifts() async throws {
        let rig = Rig()
        try await rig.opened()
        rig.model.inRoom = true
        let calls = rig.mpv.calls.count
        rig.model.scrub(to: 300)
        rig.model.scrub(to: 600)
        #expect(rig.model.position == 600, "the line follows the finger")
        await rig.model.handedOver()
        #expect(rig.mpv.calls.count == calls, "nothing for the playback while held: \(rig.mpv.calls.suffix(3))")
        #expect(rig.controls.isEmpty, "nothing for the engine while held")
        rig.model.endScrub()
        #expect(rig.controls == [.seekTo(600)])
        // Outside a room the playback follows the finger by keyframes, as before.
        rig.model.inRoom = false
        rig.model.scrub(to: 100)
        await rig.model.handedOver()
        #expect(rig.mpv.calls.contains(.seek(seconds: 100, mode: .keyframe)))
    }

    /// The preview's mpv learns the screen it is on, as the playback's does, and the next
    /// file's mpv has it from the start: without it the Mac showed each rest's exact frame only
    /// at the next request (F45). A move while it opens reaches it once, after it has begun:
    /// before, mpv had no handle to take it, and after, it took it twice (F87).
    @Test func thePreviewsMpvLearnsItsScreen() async throws {
        let rig = Rig()
        try await rig.opened()
        rig.model.scrub(to: 30)
        let preview = try #require(rig.previews.first)
        let screen = DisplayInfo(width: 3024, height: 1964, scale: 2, refreshRate: 120, edrHeadroom: 1, edrPotential: 16)
        rig.model.preview.moved(to: screen)
        // The opening tells it before it loads, so with the load taken nothing more is coming.
        try await until("the load") { !preview.calls.isEmpty }
        #expect(preview.state.withLock { $0.displays } == [screen], "told once, after it began")
        let side = DisplayInfo(width: 1920, height: 1080, scale: 1, refreshRate: 60, edrHeadroom: 1, edrPotential: 1)
        rig.model.preview.moved(to: side)
        try await until("told of the move") { preview.state.withLock { $0.displays } == [screen, side] }
        rig.model.preview.close()
        rig.model.scrub(to: 40)
        let next = try #require(rig.previews.last)
        #expect(next !== preview)
        try await until("the next loaded") { !next.calls.isEmpty }
        #expect(next.state.withLock { $0.displays } == [side])
    }

    @Test func theEnginesThumbnailsAddressIsReadInsteadOfTheStream() async throws {
        let rig = Rig()
        try await rig.opened(url: "magnet:?xt=urn:btih:abc")
        rig.ui(1, .thumbnails(url: "http://127.0.0.1:7878/torrent/abc/0"))
        rig.model.scrub(to: 12)
        let preview = try #require(rig.previews.first)
        try await until("the load") { !preview.calls.isEmpty }
        #expect(preview.calls.first == .load(url: "http://127.0.0.1:7878/torrent/abc/0", options: ["start": "12.0"]))
    }

    @Test func aPreviewWhoseFileNeverOpensSeeksNothingAndHoldsNothingUp() async throws {
        let rig = Rig()
        try await rig.opened()
        rig.model.scrub(to: 30)
        let preview = try #require(rig.previews.first)
        try await until("the load") { !preview.calls.isEmpty }
        rig.model.scrub(to: 31)
        preview.emit(.endFile(MpvEnd(reason: "error", error: "loading failed")))
        await rig.model.preview.settled()
        #expect(preview.calls.count == 1, "\(preview.calls)")
        #expect(!rig.model.preview.ready)
    }

    @Test func lowPowerModeScrubsWithoutFrames() async throws {
        let rig = Rig()
        rig.lowPower = true
        try await rig.opened()
        rig.model.scrub(to: 30)
        rig.model.endScrub()
        #expect(rig.previews.isEmpty)
        #expect(!rig.model.previewsOn)
        #expect(rig.controls.last == .seekTo(30))
    }

    @Test func theyCloseWithThePlayerAndInLowPowerMode() async throws {
        let rig = Rig()
        try await rig.opened()
        rig.model.scrub(to: 30)
        let preview = try #require(rig.previews.first)
        rig.lowPower = true
        rig.model.powerChanged()
        try await until("the preview closed") { preview.ended }
        rig.lowPower = false
        rig.model.scrub(to: 31)
        let second = try #require(rig.previews.last)
        rig.model.viewerClosed()
        try await until("the second closed") { second.ended }
    }

    @Test func theChapterAtATimeNamesTheBubble() async throws {
        let rig = Rig()
        try await rig.opened()
        rig.mpv.emit(.property(name: "chapter-list", value: [
            ["title": "Prologue", "time": 0.0], ["title": "Opening", "time": 5.0], ["title": "Part A", "time": 20.0],
        ]))
        try await until("the chapters") { rig.model.chapters.count == 3 }
        #expect(rig.model.chapter(at: 4.9) == "Prologue")
        #expect(rig.model.chapter(at: 9) == "Opening")
        #expect(rig.model.chapter(at: 59) == "Part A")
    }
}

struct PaceTests {
    @Test func movingTheFingerUpSlowsTheScrubFromWhereTheThumbIs() {
        var pace = ScrubPace()
        // A 1000 pt line over a minute: 1 pt is 0.06 s.
        #expect(pace.start(at: 100, width: 1000, duration: 60) == 6)
        #expect(pace.time(at: 200, lifted: 0, option: false, width: 1000, duration: 60, current: 6) == 12)
        // Half speed from 48 pt up, starting where the thumb is.
        let half = pace.time(at: 200, lifted: 60, option: false, width: 1000, duration: 60, current: 12)
        #expect(half == 12)
        #expect(pace.factor == 0.5)
        #expect(pace.time(at: 300, lifted: 60, option: false, width: 1000, duration: 60, current: 12) == 15)
        // A quarter past 96 pt, or with ⌥.
        #expect(ScrubPace.factor(lifted: 100, option: false) == 0.25)
        #expect(ScrubPace.factor(lifted: 0, option: true) == 0.25)
        #expect(ScrubPace.label(0.5) == "Half-speed scrubbing")
        #expect(ScrubPace.label(0.25) == "Quarter-speed scrubbing")
        #expect(ScrubPace.label(1) == nil)
        // Never past either end.
        #expect(pace.time(at: 5000, lifted: 60, option: false, width: 1000, duration: 60, current: 15) == 60)
    }
}

@MainActor
struct LiftTests {
    @Test func theSubtitlesLiftWithTheControlsAndComeBackDown() async throws {
        let rig = Rig()
        try await rig.opened()
        let before = rig.mpv.calls.count
        rig.model.liftSubtitles(60.0 / 400, animated: false)
        rig.model.liftSubtitles(60.0 / 400, animated: false)
        await rig.handedOver()
        try #require(rig.mpv.calls.count == before + 1, "one lift")
        #expect(rig.mpv.calls.last == .set(property: "sub-pos", value: .double(85)))

        // Eased down over the controls' fade, ending where it started.
        rig.model.liftSubtitles(0, animated: true)
        await rig.model.subtitleTween?.value
        await rig.handedOver()
        #expect(rig.mpv.calls.last == .set(property: "sub-pos", value: .double(100)))
        let steps = rig.mpv.calls.suffix(from: before + 1)
        #expect(steps.count == 8, "\(Array(steps))")
        let values = steps.compactMap { call -> Double? in
            if case .set("sub-pos", .double(let value)) = call { value } else { nil }
        }
        #expect(values == values.sorted(), "it only goes down: \(values)")
    }

    /// An ASS header whose dialogue rests `margin` of 1080 up, with a sign style at the top.
    private func header(margin: Int) -> String {
        """
        [Script Info]
        PlayResX: 1920
        PlayResY: 1080

        [V4+ Styles]
        Format: Name, Alignment, MarginV
        Style: Default,2,\(margin)
        Style: Sign,8,10
        """
    }

    private func positions(_ rig: Rig) -> [Double] {
        rig.mpv.calls.compactMap { call in
            if case .set("sub-pos", .double(let value)) = call { value } else { nil }
        }
    }

    @Test func subtitlesAlreadyClearOfTheControlsStayPut() async throws {
        let rig = Rig()
        try await rig.opened()
        var style = rig.model.subtitleStyle
        style.followSystem = false
        rig.model.subtitleStyle = style
        await rig.handedOver()
        let frame: KaeriPlayer.MpvValue = .map(["w": .int(1280), "h": .int(720), "mt": .int(0), "mb": .int(0), "ml": .int(0), "mr": .int(0)])
        rig.mpv.emit(.property(name: "osd-dimensions", value: frame))
        try await until("the frame") { rig.model.subtitleFrame != nil }

        // Placed 133 px up at 720, clear of 90 px of controls: nothing moves.
        rig.mpv.answer("sub-ass-extradata", .string(header(margin: 200)))
        rig.mpv.emit(.property(name: "current-tracks/sub", value: .map(["codec": .string("ass")])))
        try await until("the placement") { rig.model.subtitlePlacement != .unknown }
        let before = positions(rig).count
        rig.model.liftSubtitles(90.0 / 720, animated: false)
        await rig.handedOver()
        #expect(positions(rig).count == before, "\(positions(rig))")

        // Another track placed 60 px up: lifted part of the way, at once.
        rig.mpv.answer("sub-ass-extradata", .string(header(margin: 90)))
        rig.mpv.emit(.property(name: "current-tracks/sub", value: .map(["codec": .string("ass")])))
        try await until("the low track") { rig.model.subtitlePlacement == .styled(margin: 90, playHeight: 1080) }
        await rig.handedOver()
        let partly = try #require(positions(rig).last)
        #expect(partly > 88 && partly < 100, "\(partly)")

        // Plain text rises by the whole bar, as before.
        rig.mpv.emit(.property(name: "current-tracks/sub", value: .map(["codec": .string("subrip")])))
        try await until("the plain track") { rig.model.subtitlePlacement == .plain }
        await rig.handedOver()
        #expect(positions(rig).last == 88)

        // The controls away: back to mpv's own place.
        rig.model.liftSubtitles(0, animated: false)
        await rig.handedOver()
        #expect(positions(rig).last == 100)
    }
}

struct StartingLineTests {
    @Test func theWaitIsAdmittedAfterThreeSecondsWithTheEnginesNote() {
        let now = ContinuousClock.now
        let screen = StartingScreen(playback: 1, title: "Stardust Wayfarer", episode: "7", episodeTitle: nil, since: now)
        #expect(screen.line(at: now + .seconds(2), note: "waiting for the provider") == "Starting episode 7")
        #expect(screen.line(at: now + .seconds(4), note: nil) == "Finding a source · 4 s")
        #expect(screen.line(at: now + .seconds(5), note: "waiting for lantern-archive · rate limited")
            == "Waiting for lantern-archive · rate limited · 5 s")
    }

    @Test @MainActor func theNoteIsTheOneOnTheJobStartingTheEpisode() {
        let jobs = JobsModel(schedule: false)
        jobs.started(1, activity: "loading continue watching")
        jobs.started(2, activity: "starting ep 7")
        jobs.note(1, note: "waiting for anilist", wait: nil)
        jobs.note(2, note: "waiting for lantern-archive", wait: 4)
        #expect(PlayerModel.startingNote(in: jobs.running, episode: "7") == "waiting for lantern-archive")
        #expect(PlayerModel.startingNote(in: jobs.running, episode: "8") == nil)
    }
}
