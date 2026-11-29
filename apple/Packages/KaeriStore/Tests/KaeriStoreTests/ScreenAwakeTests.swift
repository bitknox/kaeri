// The screen kept on while anything asks: the player and the cast's screens share one idle
// timer, so one letting go never lets the screen lock under another.

@testable import KaeriStore
import Testing

@MainActor
@Suite(.serialized)
struct ScreenAwakeTests {
    /// The cast controller goes down after Play here started the player, which plays already.
    @Test func theCastControllerClosingAfterPlayHereKeepsTheScreenOnForThePlayer() {
        var flag: [Bool] = []
        let system = ScreenAwake.apply
        ScreenAwake.apply = { flag.append($0) }
        defer {
            ScreenAwake.hold(.player, false)
            ScreenAwake.hold(.castController, false)
            ScreenAwake.apply = system
        }

        ScreenAwake.hold(.castController, true)
        ScreenAwake.hold(.player, true)
        ScreenAwake.hold(.castController, false)
        #expect(ScreenAwake.held, "the episode plays on with the screen on")
        #expect(flag == [true])

        ScreenAwake.hold(.player, false)
        #expect(!ScreenAwake.held)
        #expect(flag == [true, false])
    }
}
