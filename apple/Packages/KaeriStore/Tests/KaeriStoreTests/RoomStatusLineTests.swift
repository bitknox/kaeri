// The room's line for a wait on someone it can't hear (0.6.1 E13) and for a paused room whose
// place someone else moved (0.6.1 E10).

@testable import KaeriStore
import Foundation
import KaeriKit
import Testing

@MainActor
struct RoomStatusLineTests {
    private func waiting(_ reasons: [(String, WaitReason)], canCarryOn: Bool = false) -> RoomModel {
        let room = RoomModel()
        let waits = reasons.map { PausedFor(id: "m-\($0.0.lowercased())", name: $0.0, reason: $0.1, sinceMs: 0) }
        room.apply(.roomJoined(RoomView(
            roomId: "room-1", name: "Room", connection: .connected, playing: true, beforePlay: false,
            waiting: waits, canCarryOn: canCarryOn, relays: [])))
        return room
    }

    private func paused(movedBy: String? = nil, movedByYou: Bool = false) -> RoomModel {
        let room = RoomModel()
        room.apply(.roomJoined(RoomView(
            roomId: "room-1", name: "Room", connection: .connected, playing: false, beforePlay: false,
            pausedBy: "Mika", position: 1500, waiting: [], canCarryOn: false, relays: [],
            movedBy: movedBy, movedByYou: movedByYou)))
        return room
    }

    /// Someone the room waits for and can't hear: "Paused for Ren · Reconnecting", with no count.
    @Test func aWaitForSomeoneUnheardSaysReconnecting() {
        let status = waiting([("Ren", .reconnecting)]).status(now: 16_000)
        #expect(status.title == RoomCopy.pausedFor(["Ren"]))
        #expect(status.detail == RoomCopy.reconnecting)
    }

    /// At the cap the first line says why everyone waited for waits, when they share it.
    @Test func theCapSaysWhyWhenEveryoneSharesIt() {
        #expect(waiting([("Ren", .reconnecting)], canCarryOn: true).status(now: 21_000).title == RoomCopy.stillReconnecting(["Ren"]))
        #expect(waiting([("Ren", .seeking)], canCarryOn: true).status(now: 21_000).title == RoomCopy.stillSeeking(["Ren"]))
        #expect(waiting([("Ren", .buffering)], canCarryOn: true).status(now: 21_000).title == RoomCopy.stillBuffering(["Ren"]))
        let mixed = waiting([("Ren", .reconnecting), ("Sora", .loading)], canCarryOn: true).status(now: 21_000)
        #expect(mixed.title == RoomCopy.stillLoading(["Ren", "Sora"]))
        // Before the cap, two waited for for different reasons are loading.
        #expect(waiting([("Ren", .reconnecting), ("Sora", .seeking)]).status(now: 5_000).detail == RoomCopy.loading(5))
    }

    /// Paused by Mika, moved by Ren: the place is Ren's; moved here, it's yours.
    @Test func aPausedPlaceNamesWhoMovedIt() {
        #expect(paused().status(now: 0).detail == RoomCopy.at("25:00"))
        #expect(paused(movedBy: "Ren").status(now: 0).detail == RoomCopy.movedTo(by: "Ren", "25:00"))
        #expect(paused(movedByYou: true).status(now: 0).detail == RoomCopy.movedTo(by: nil, "25:00"))
        #expect(paused(movedBy: "Ren").status(now: 0).title == RoomCopy.paused(by: "Mika"))
    }
}
