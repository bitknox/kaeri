// When an invitation opened over the video may bring its room in (F83): an iPad's hero
// crossfades over the whole video first and its column comes after; a phone keeps the video
// while it turns upright. Each wait belongs to one invitation: one dismissed or replaced is
// cancelled, so its wait never brings in the next one early.

import Foundation
import KaeriStore
import Observation

@MainActor @Observable
final class InviteLanding {
    /// The invitation's room may show beside, or over, the video.
    private(set) var landed = false

    /// The invitation waited for, by `key(_:)`.
    @ObservationIgnored private var key: String?
    @ObservationIgnored private(set) var pending: Task<Void, Never>?
    @ObservationIgnored private let sleep: @Sendable (Duration) async -> Void

    /// How long an iPad's hero has the whole video, and how long a phone waits to turn upright.
    static let padWait = Duration.milliseconds(250)
    static let phoneWait = Duration.milliseconds(800)

    init(sleep: @escaping @Sendable (Duration) async -> Void = { try? await Task.sleep(for: $0) }) {
        self.sleep = sleep
    }

    /// An invitation's identity: its link, or who asked for which episode. Its names and cap
    /// change while it shows and are not part of it.
    static func key(_ invitation: RoomInvitation?) -> String? {
        invitation.map { $0.link ?? "\($0.by ?? "")\u{1F}\($0.title)\u{1F}\($0.episode)" }
    }

    /// The invitation shown now (`nil`: none).
    func see(_ new: String?, pad: Bool, upright: Bool) {
        guard new != key else { return }
        key = new
        pending?.cancel()
        pending = nil
        guard new != nil else {
            landed = false
            return
        }
        if !pad, upright {
            landed = true
            return
        }
        landed = false
        let wait = pad ? Self.padWait : Self.phoneWait
        pending = Task { [weak self, sleep] in
            await sleep(wait)
            guard !Task.isCancelled, let self, self.key == new else { return }
            self.landed = true
        }
    }

    /// The phone turned upright: its invitation comes in now.
    func turnedUpright() {
        guard key != nil else { return }
        pending?.cancel()
        pending = nil
        landed = true
    }

    /// The player went away: nothing waits on, and a player back again starts its wait afresh.
    func stop() {
        pending?.cancel()
        pending = nil
        key = nil
    }
}

