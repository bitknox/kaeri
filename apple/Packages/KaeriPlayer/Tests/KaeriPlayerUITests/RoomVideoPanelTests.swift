// The panel over the video before play: Play for everyone shows until a start counts down or
// someone is waited for.

import KaeriKit
@testable import KaeriPlayerUI
@testable import KaeriStore
import Testing

@MainActor
struct RoomVideoPanelTests {
    private func view(startsAtMs: Int64? = nil, waiting: [PausedFor] = []) -> RoomView {
        RoomView(
            roomId: "room-1", name: "Room", connection: .connected, playing: false, beforePlay: true,
            startsAtMs: startsAtMs, waiting: waiting)
    }

    @Test func beforePlayOffersPlayForEveryone() {
        let room = RoomModel()
        room.apply(.roomJoined(view()))
        #expect(room.videoPanel == .beforePlay(invited: false))
        #expect(room.offersPlay)
    }

    @Test func aStartCountingDownOrSomeoneWaitedForTakesItAway() {
        let room = RoomModel()
        room.apply(.roomJoined(view(startsAtMs: 1_000)))
        #expect(!room.offersPlay)
        let ren = PausedFor(id: "m-ren", name: "Ren", reason: .loading, sinceMs: 0)
        room.apply(.roomJoined(view(waiting: [ren])))
        #expect(!room.offersPlay)
    }
}
