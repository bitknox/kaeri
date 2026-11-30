// The iPhone runs in portrait; only the player and the reader turn it (native-ux, iPhone).

@testable import KaeriDesign
import Testing

struct PhoneOrientationTests {
    @Test func theAppIsPortraitWithNothingOverIt() {
        #expect(PhoneOrientation().allowed == .portrait)
    }

    @Test func thePlayerAndTheReaderTurnItAndGiveItBackInPortrait() {
        var now = PhoneOrientation()
        now.player = true
        #expect(now.allowed == .landscape)
        now.player = false
        #expect(now.allowed == .portrait)
        now.reader = true
        #expect(now.allowed == .either)
        now.player = true
        #expect(now.allowed == .landscape)
        now.player = false
        #expect(now.allowed == .either)
        now.reader = false
        #expect(now.allowed == .portrait)
    }

    // A turn the system refuses against its old answers is asked again until it takes it: a
    // room's turn upright just after leaving a room turned the player sideways was refused for
    // up to a second, and the phone stayed sideways with the invitation's Join out of reach.

    @MainActor @Test func aRefusedTurnIsAskedAgainUntilTaken() async {
        var asked = 0
        PhoneOrientation.ask(tries: 20, pause: .zero, wanted: { true }) { refused in
            asked += 1
            if asked <= 4 { refused() }
        }
        await settle { asked >= 5 }
        #expect(asked == 5, "four refusals, then the turn is taken and nothing more is asked")
    }

    @MainActor @Test func aTurnNoLongerWantedIsNotAskedAgain() async {
        var asked = 0
        var inRoom = true
        PhoneOrientation.ask(tries: 20, pause: .zero, wanted: { inRoom }) { refused in
            asked += 1
            inRoom = false
            refused()
        }
        await settle { false }
        #expect(asked == 1, "the room was left before the second ask")
    }

    @MainActor @Test func aTurnAlwaysRefusedStopsAfterItsTries() async {
        var asked = 0
        PhoneOrientation.ask(tries: 3, pause: .zero, wanted: { true }) { refused in
            asked += 1
            refused()
        }
        await settle { false }
        #expect(asked == 3)
    }

    /// Lets the asks' tasks run: until `done`, or for a few dozen turns of the main actor.
    @MainActor private func settle(_ done: () -> Bool) async {
        for _ in 0..<50 where !done() {
            try? await Task.sleep(for: .milliseconds(2))
        }
    }
}
