// The room's conversation keeps the local name line in one slot: under the room's first line, or
// first while the room has said nothing, with one identity as lines arrive above and below it.

@testable import KaeriPlayerUI
import KaeriStore
import Testing

struct ConversationSlotTests {
    let started = RoomLine(id: 1, kind: .system("Mika started the room")) // i18n-skip
    let renamed = RoomLine(id: 2, kind: .system("Mika is now Ada")) // i18n-skip
    let said = RoomLine(id: 3, kind: .chat(from: "Ren", text: "Hi", you: false)) // i18n-skip

    @Test func theLocalLineIsFirstWhileTheRoomHasSaidNothing() {
        #expect(ConversationSlot.of([], nameHint: true).map(\.id) == [.nameHint])
    }

    @Test func itSitsUnderTheFirstLineAndNewLinesArriveBelowIt() {
        #expect(ConversationSlot.of([started, renamed, said], nameHint: true).map(\.id)
            == [.line(1), .nameHint, .line(2), .line(3)])
    }

    @Test func theFirstLineArrivingMovesTheSameSlotDown() {
        let before = ConversationSlot.of([], nameHint: true).map(\.id)
        let after = ConversationSlot.of([renamed], nameHint: true).map(\.id)
        // The one slot keeps its identity: SwiftUI moves it rather than removing one copy and
        // inserting another.
        #expect(before.filter { $0 == .nameHint }.count == 1)
        #expect(after.filter { $0 == .nameHint }.count == 1)
        #expect(after == [.line(2), .nameHint])
    }

    @Test func noLocalLineOnceANameIsChosen() {
        #expect(ConversationSlot.of([started, renamed], nameHint: false).map(\.id) == [.line(1), .line(2)])
    }

    // Lines arriving at the bottom rise together, by all their rows, so none fades in over a line
    // above still on its way up (F102).

    @Test func oneLineArrivingRises() {
        #expect(ConversationSlot.newAtEnd([.line(1), .line(2)], after: [.line(1)]) == 1)
    }

    @Test func severalLinesArrivingInOnePassRiseTogether() {
        let before: [ConversationSlot.ID] = [.line(1), .line(2), .line(3)]
        let after: [ConversationSlot.ID] = [.line(1), .line(2), .line(3), .line(4), .line(5), .line(6), .line(7)]
        #expect(ConversationSlot.newAtEnd(after, after: before) == 4)
    }

    @Test func nothingRisesWhenNoLineArrivedAtTheEnd() {
        #expect(ConversationSlot.newAtEnd([.line(2), .nameHint], after: [.nameHint]) == 0)
        #expect(ConversationSlot.newAtEnd([.line(1), .line(2)], after: [.line(1), .line(2)]) == 0)
    }

    @Test func intoAnEmptyConversationOnlyTheLastRises() {
        #expect(ConversationSlot.newAtEnd([.line(1)], after: []) == 0)
        #expect(ConversationSlot.newAtEnd([.line(1), .line(2), .line(3)], after: []) == 1)
    }
}
