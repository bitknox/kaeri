// mpv's events taken in batches: a playhead already old when the main actor gets to it is not
// said (0.6.1 A4: a keyboard's first rise held the main actor a second, and the oldest playhead
// of the backlog read a second behind the room, which nudged the player for it).

import KaeriPlayer
import Testing

@testable import KaeriPlayerUI

struct MpvInboxTests {
    private static func playhead(_ seconds: Double) -> MpvEvent {
        .property(name: "time-pos", value: .double(seconds))
    }

    @Test func onlyTheNewestOfPlayheadsInARowIsSaid() {
        let batch = [Self.playhead(10.0), Self.playhead(10.5), Self.playhead(11.0)]
        #expect(MpvInbox.current(batch) == [Self.playhead(11.0)])
    }

    @Test func figuresThatSayNothingOfPlaybackDoNotKeepAnOldPlayhead() {
        let cache = MpvEvent.property(name: "demuxer-cache-state", value: .string("{}"))
        let drops = MpvEvent.property(name: "frame-drop-count", value: .int(3))
        let batch = [Self.playhead(10.0), cache, Self.playhead(10.5), drops, Self.playhead(11.0)]
        #expect(MpvInbox.current(batch) == [cache, drops, Self.playhead(11.0)])
    }

    @Test func aPlayheadBeforeAPauseSeekOrSpeedStays() {
        for turn in [
            MpvEvent.property(name: "pause", value: .flag(true)),
            .property(name: "seeking", value: .flag(true)),
            .property(name: "speed", value: .double(1.05)),
            .property(name: "paused-for-cache", value: .flag(true)),
            .seek,
            .playbackRestart,
            .startFile(entry: 2),
        ] {
            let batch = [Self.playhead(10.0), turn, Self.playhead(11.0)]
            #expect(MpvInbox.current(batch) == batch, "\(turn)")
        }
    }

    @Test func aLonePlayheadIsSaid() {
        let batch = [Self.playhead(4.0), .fileLoaded]
        #expect(MpvInbox.current(batch) == batch)
    }

    /// Events that came while nobody took them wait together, and go in one take, in order.
    @Test func whatCameMeanwhileIsOneBatch() async throws {
        let (events, mpv) = AsyncStream.makeStream(of: MpvEvent.self)
        let inbox = MpvInbox(events)
        let sent = [Self.playhead(10.0), .property(name: "pause", value: .flag(true)), Self.playhead(10.5)]
        for event in sent { mpv.yield(event) }
        var batches = inbox.batches.makeAsyncIterator()
        #expect(await batches.next() != nil)
        let deadline = ContinuousClock.now + .seconds(2)
        while inbox.waiting < sent.count, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(2))
        }
        #expect(inbox.take() == sent)
        #expect(inbox.take().isEmpty)
        mpv.yield(Self.playhead(11.0))
        #expect(await batches.next() != nil, "a word again once it fills from empty")
        #expect(inbox.take() == [Self.playhead(11.0)])
        mpv.finish()
        #expect(await batches.next() == nil, "it ends after mpv's last event")
    }
}
