// Send's wait: three messages in five seconds is the most. A line Send can't send yet stays in
// the field, and one the engine refuses comes back to it; nothing typed is lost.

@testable import KaeriStore
import Foundation
import KaeriKit
import Testing

@MainActor
struct RoomChatWaitTests {
    private func joined() -> (RoomModel, () -> [String]) {
        let room = RoomModel()
        var said: [String] = []
        room.send = { if case .room(.say(let text)) = $0 { said.append(text) } }
        room.apply(.roomJoined(RoomView(
            roomId: "room-1", name: "Room", connection: .connected, playing: true, beforePlay: false,
            waiting: [], canCarryOn: false, relays: [])))
        return (room, { said })
    }

    private func state(wait: UInt32) -> Event {
        .roomChatState(RoomChatState(maxLength: 200, waitSeconds: wait))
    }

    @Test func whileSendWaitsTheLineStaysInTheField() {
        let (room, said) = joined()
        for line in ["one", "two", "three"] {
            room.draft = line
            #expect(room.say())
            room.apply(state(wait: line == "three" ? 5 : 0))
        }
        #expect(room.sendWait() == 5, "the field says Wait 5 s")
        room.draft = "four"
        #expect(!room.say())
        #expect(room.draft == "four", "the line is kept, not emptied")
        #expect(said() == ["one", "two", "three"], "nothing goes while Send waits")
        // Five seconds on, Send goes again with the line still there.
        #expect(room.sendWait(at: .now.addingTimeInterval(5)) == 0)
        #expect(room.say(at: .now.addingTimeInterval(5)))
        #expect(said().last == "four")
    }

    @Test func aLineTheEngineRefusesComesBackToTheField() {
        let (room, said) = joined()
        room.draft = "four"
        #expect(room.say(), "this device had not heard of the wait yet")
        #expect(room.draft.isEmpty)
        room.draft = "and"
        room.apply(.roomChatRefused(.wait(seconds: 3)))
        room.apply(state(wait: 3))
        #expect(room.draft == "four and", "the refused line goes back ahead of what was typed since")
        #expect(room.sendWait() == 3)
        #expect(room.sending == nil)
        #expect(said() == ["four"])
    }

    @Test func aRefusedReactionLeavesSendAlone() {
        let (room, _) = joined()
        room.draft = "typing"
        room.apply(.roomChatRefused(.wait(seconds: 2)))
        #expect(room.draft == "typing")
        #expect(room.sendWaitsUntil == nil)
    }

    @Test func aLineThatWentIsNotPutBack() {
        let (room, _) = joined()
        room.draft = "hello"
        room.say()
        room.apply(state(wait: 0))
        room.apply(.roomChatRefused(.wait(seconds: 2)))
        #expect(room.draft.isEmpty, "a later reaction's refusal brings back no sent line")
    }

    @Test func theWaitEndsByItself() async {
        let (room, _) = joined()
        room.apply(state(wait: 1))
        #expect(room.sendWaitsUntil != nil)
        // The wait's end runs on the main actor, which the suite's other tests keep busy under
        // load: a fixed sleep a little past the second raced it. Polled to a far deadline instead.
        let start = ContinuousClock.now
        while room.sendWaitsUntil != nil, ContinuousClock.now - start < .seconds(10) {
            try? await Task.sleep(for: .milliseconds(50))
        }
        #expect(room.sendWaitsUntil == nil, "Send turns amber again without another event")
        #expect(ContinuousClock.now - start >= .milliseconds(900), "not before its second")
    }

    @Test func leavingEndsTheWait() {
        let (room, _) = joined()
        room.apply(state(wait: 5))
        room.apply(.roomLeft(why: .left))
        #expect(room.sendWaitsUntil == nil)
        #expect(room.sending == nil)
    }
}
