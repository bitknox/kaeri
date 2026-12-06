// Which way the iPhone may turn, from what covers the app: the app runs in portrait, the player
// turns it to landscape (T2), and the reader follows the sensor while it is open and gives the
// app back in portrait. The iPad stays as it is held. The app delegate answers
// `supportedInterfaceOrientationsFor` with `PhoneOrientation.mask`.

#if os(iOS)
import UIKit
#endif

/// What covers the app, and so which way the iPhone may turn.
public struct PhoneOrientation: Equatable, Sendable {
    /// Which way the screen may face.
    public enum Allowed: Equatable, Sendable {
        case portrait, landscape, either
    }

    /// The player is up.
    public var player = false
    /// The reader is open.
    public var reader = false
    /// The player is in a room: it opens upright, and turning it is full screen (the room board).
    public var room = false

    public init(player: Bool = false, reader: Bool = false, room: Bool = false) {
        self.player = player
        self.reader = reader
        self.room = room
    }

    /// Portrait with nothing over the app (native-ux, iPhone). The player's landscape wins over
    /// the reader under it.
    public var allowed: Allowed {
        if player { return room ? .either : .landscape }
        if reader { return .either }
        return .portrait
    }
}

extension PhoneOrientation {
    /// Asks for a turn until the system takes it. The system reads the new answers to which way
    /// the screen may face a while after it is told, and refuses a turn asked for before then
    /// against the old ones (a room's turn upright, asked for just after leaving a room turned
    /// the player sideways, was refused as "Supported: landscapeRight" for up to a second). A
    /// refused turn is asked again after `pause`, while it is still `wanted`, `tries` times in
    /// all. `request` asks once and calls `refused` if the system says no.
    @MainActor
    static func ask(
        tries: Int = 20, pause: Duration = .milliseconds(100),
        wanted: @escaping @MainActor () -> Bool,
        request: @escaping @MainActor (_ refused: @escaping @MainActor () -> Void) -> Void
    ) {
        request {
            guard tries > 1 else { return }
            Task { @MainActor in
                try? await Task.sleep(for: pause)
                guard wanted() else { return }
                ask(tries: tries - 1, pause: pause, wanted: wanted, request: request)
            }
        }
    }
}

#if os(iOS)
@MainActor
extension PhoneOrientation {
    /// What covers the app now.
    public private(set) static var now = PhoneOrientation()

    /// What the app delegate answers for every window.
    public static var mask: UIInterfaceOrientationMask {
        guard UIDevice.current.userInterfaceIdiom == .phone else { return .allButUpsideDown }
        return switch now.allowed {
        case .portrait: .portrait
        case .landscape: .landscape
        case .either: .allButUpsideDown
        }
    }

    /// The player came up or went.
    public static func player(_ on: Bool) {
        change { $0.player = on }
    }

    /// Whether a room turns the screen upright as it opens. Sideways screenshots turn it off.
    public static var opensUpright = true

    /// The player went into a room or left it. Into one, the screen turns upright once, then
    /// follows the sensor.
    public static func room(_ on: Bool) {
        let entering = on && !now.room && now.player && opensUpright
        change { $0.room = on }
        guard entering, UIDevice.current.userInterfaceIdiom == .phone,
              let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first
        else { return }
        turn(scene, to: .portrait) { now.room && now.player }
    }

    /// The room's full screen button, upright on a phone: the player turns to landscape, which
    /// is how full screen works under the rotation lock (native-ux, iPhone).
    public static func turnSideways() {
        guard now.player, now.room, UIDevice.current.userInterfaceIdiom == .phone,
              let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first
        else { return }
        turn(scene, to: .landscapeRight) { now.room && now.player }
    }

    /// The room's exit full screen button, sideways on a phone: the player turns back upright,
    /// to the room under the video, which is how full screen ends under the rotation lock.
    public static func turnUpright() {
        guard now.player, now.room, UIDevice.current.userInterfaceIdiom == .phone,
              let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first
        else { return }
        turn(scene, to: .portrait) { now.room && now.player }
    }

    /// The reader opened or closed.
    public static func reader(_ open: Bool) {
        change { $0.reader = open }
    }

    /// Applies the change and turns the screen when it now has to face one way.
    private static func change(_ apply: (inout PhoneOrientation) -> Void) {
        let before = now.allowed
        apply(&now)
        let after = now.allowed
        guard after != before, UIDevice.current.userInterfaceIdiom == .phone,
            let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first
        else { return }
        let turn: UIInterfaceOrientationMask? = switch after {
        case .portrait: .portrait
        case .landscape: .landscape
        // The reader follows the sensor from where it is.
        case .either: nil
        }
        if let turn {
            self.turn(scene, to: turn) { now.allowed == after }
        } else {
            refresh(scene)
        }
    }

    /// Every controller that answers for the screen's way round is told to ask again: the
    /// window's root and each one presented over it, as the player's full screen cover is.
    private static func refresh(_ scene: UIWindowScene) {
        for window in scene.windows {
            var controller = window.rootViewController
            while let current = controller {
                current.setNeedsUpdateOfSupportedInterfaceOrientations()
                controller = current.presentedViewController
            }
        }
    }

    /// One turn, asked for again while UIKit still refuses it against old answers (`ask`).
    private static func turn(
        _ scene: UIWindowScene, to orientations: UIInterfaceOrientationMask,
        while wanted: @escaping @MainActor () -> Bool
    ) {
        ask(wanted: wanted) { refused in
            refresh(scene)
            scene.requestGeometryUpdate(.iOS(interfaceOrientations: orientations)) { _ in
                Task { @MainActor in refused() }
            }
        }
    }
}
#endif
