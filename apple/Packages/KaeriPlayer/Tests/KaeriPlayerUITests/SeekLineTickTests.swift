// The seek line's bubble over a room's reaction tick: one lookup for the line and the session
// driver, with the ticks merged at the line's drawn width.

import KaeriKit
import KaeriStrings
import Testing

@testable import KaeriPlayerUI
@testable import KaeriStore

@MainActor
struct SeekLineTickTests {
    /// In a room where Linux reacted at 13:54 and you at 14:01.
    private func room() -> RoomModel {
        let room = RoomModel()
        room.apply(.roomJoined(RoomView(
            roomId: "room-1", name: "Room", connection: .connected, playing: true, beforePlay: false,
            waiting: [], canCarryOn: false, relays: [])))
        room.apply(.roomChat(RoomConversation(
            lines: [],
            marks: [
                RoomReactionMark(at: 834, from: "Linux", reaction: .laugh, clock: RoomModel.clock(834)),
                RoomReactionMark(at: 841, from: "Ada", reaction: .gasp, clock: RoomModel.clock(841), you: true),
            ],
            failed: nil)))
        return room
    }

    @Test func theBubbleNamesTheTickUnderThePointerAsTheLineDrawsIt() {
        let room = room()
        // 1500 s on a 600 pt line: 834 s and 841 s sit 2.8 pt apart, one tick. Its label has the
        // pointer's time, which the frame shows and a press goes to, not its first reaction's
        // 13:54 (F55).
        let shared = SeekLine.tickLabel(room, at: 841, duration: 1500, width: 600)
        #expect(shared == L.roomTickLabel(time: "14:01", names: RoomCopy.reactors([RoomCopy.you, "Linux"])))
        #expect(SeekLine.tickLabel(room, at: 836.5, duration: 1500, width: 600)?.hasPrefix("13:56") == true)
        // On a line wide enough to draw them apart, the pointer at 14:01 is over your own.
        let apart = SeekLine.tickLabel(room, at: 841, duration: 1500, width: 6000)
        #expect(apart == L.roomTickLabel(time: "14:01", names: RoomCopy.you))
        // Away from every tick, and outside a room, the bubble has no tick.
        #expect(SeekLine.tickLabel(room, at: 900, duration: 1500, width: 600) == nil)
        #expect(SeekLine.tickLabel(nil, at: 841, duration: 1500, width: 600) == nil)
        #expect(SeekLine.tickLabel(room, at: 841, duration: 0, width: 600) == nil)
    }
}
