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

    private func conversation(_ lines: [RoomChatLine] = [], failed: String?) -> Event {
        .roomChat(RoomConversation(lines: lines, marks: [], failed: failed))
    }

    /// Your line no relay echoed ends the conversation with "Couldn't send · Try again", and Try
    /// again sends it as it was (F60).
    @Test func aLineNoRelayEchoedOffersTryAgain() {
        let (room, said) = joined()
        room.draft = "see you at the lantern"
        #expect(room.say())
        room.apply(state(wait: 0))
        room.apply(conversation(failed: "see you at the lantern"))
        #expect(room.shownUnsent == "see you at the lantern")
        room.sayAgain()
        #expect(said() == ["see you at the lantern", "see you at the lantern"])
        #expect(room.shownUnsent != nil, "the row stays until the engine says how it went")
        // Echoed this time: the line is in the conversation and the row goes.
        let line = RoomChatLine(id: 3, from: "Ada", you: true, body: .said(text: "see you at the lantern"), muted: false, clock: nil)
        room.apply(conversation([line], failed: nil))
        #expect(room.shownUnsent == nil)
        #expect(room.lines.map(\.id) == [3])
    }

    /// A late echo after the line was given up on puts it back and takes the row away (F59);
    /// with the chat off the row is not shown, and leaving takes it away.
    @Test func theRowGoesWhenTheLineIsNoLongerUnsent() {
        let (room, _) = joined()
        room.apply(conversation(failed: "late"))
        let line = RoomChatLine(id: 4, from: "Ada", you: true, body: .said(text: "late"), muted: false, clock: nil)
        room.apply(conversation([line], failed: nil))
        #expect(room.unsent == nil)
        #expect(room.lines.count == 1)
        room.apply(conversation(failed: "again"))
        room.apply(.roomChatState(RoomChatState(maxLength: 200, waitSeconds: 0, hidden: true)))
        #expect(room.unsent == "again")
        #expect(room.shownUnsent == nil, "no row with the chat off")
    }

    /// A refusal to wait brings a Try again's line back to the field, as Send's does.
    @Test func aTryAgainRefusedToWaitComesBackToTheField() {
        let (room, _) = joined()
        room.apply(conversation(failed: "hold on"))
        room.sayAgain()
        room.apply(.roomChatRefused(.wait(seconds: 3)))
        #expect(room.draft == "hold on")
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
