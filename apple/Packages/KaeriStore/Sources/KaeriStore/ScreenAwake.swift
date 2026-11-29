#if canImport(UIKit)
import UIKit
#endif

/// iPhone and iPad: the screen kept from locking while anything asks it to, as the player while
/// it plays and the cast's screens while they are up all do. One owner of the system's idle
/// timer, so one of them letting go never lets the screen lock under another: the cast's
/// controller going down just after Play here started the player is the case it was made for.
@MainActor
public enum ScreenAwake {
    /// What asks for the screen to stay on.
    public enum Holder: Hashable, Sendable {
        /// The player, while an episode plays.
        case player
        /// The cast session's expanded controller.
        case castController
        /// The cast's card, which relays the stream from this device.
        case castCard
    }

    private static var holders: Set<Holder> = []

    /// What sets the system's flag: replaced in tests.
    static var apply: @MainActor (Bool) -> Void = { on in
        #if os(iOS)
        UIApplication.shared.isIdleTimerDisabled = on
        #endif
    }

    /// `holder` wants the screen kept on, or no longer does.
    public static func hold(_ holder: Holder, _ on: Bool) {
        let before = !holders.isEmpty
        if on { holders.insert(holder) } else { holders.remove(holder) }
        let now = !holders.isEmpty
        if now != before { apply(now) }
    }

    /// Whether anything keeps the screen on.
    public static var held: Bool { !holders.isEmpty }
}
