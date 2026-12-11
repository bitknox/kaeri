// Where the calendar puts a broadcast, and whether it marks it watched.

import Foundation
import KaeriKit
import KaeriStore
@testable import KaeriUI
import Testing

@MainActor
struct CalendarDatesTests {
    private func row(_ id: AnilistId, episode: UInt32, at: Int64, builtAt: Int64, watched: Bool = false) -> Entry {
        entry {
            $0.id = id
            $0.title = "Lantern Harbour"
            $0.airingEpisode = episode
            $0.airingIn = at - builtAt
            $0.airingAt = at
            $0.airingWatched = watched
            // Six finished in all, out of order: a count, not an episode number.
            $0.progress = TitleProgress(done: 6, next: 4)
        }
    }

    /// A page asked a day after the window came is dated where the engine dates it, not a day
    /// early against the window's anchor.
    @Test func aPageLoadedADayLaterKeepsItsDays() {
        let anchor: Int64 = 1_800_000_000
        let day: Int64 = 86_400
        let store = AppStore()
        store.apply([
            .calendarWindow(anchor: anchor, pages: 3, morePast: true, floor: anchor - 90 * day, ceiling: anchor + 28 * day, aheadPages: 3, moreAhead: true),
            .content(view: .calendar, content: .entries([row(900_021, episode: 3, at: anchor - day, builtAt: anchor)])),
            .calendarAhead(page: 4, entries: [row(900_021, episode: 4, at: anchor + 6 * day, builtAt: anchor + day)], moreAhead: true),
        ])
        let airs = store.broadcasts(mine: false).map { Int64($0.airs.timeIntervalSince1970) }
        #expect(airs == [anchor - day, anchor + 6 * day])
    }

    /// Watched is the engine's mark for the row's own episode, never the count of episodes done.
    @Test func onlyTheRowsTheEngineMarksAreWatched() {
        let anchor: Int64 = 1_800_000_000
        let store = AppStore()
        store.apply([
            .calendarWindow(anchor: anchor, pages: 3, morePast: true, floor: anchor - 7_776_000, ceiling: anchor + 2_419_200, aheadPages: 3, moreAhead: true),
            .content(view: .calendar, content: .entries([
                row(900_022, episode: 3, at: anchor - 604_800, builtAt: anchor, watched: true),
                row(900_022, episode: 4, at: anchor + 604_800, builtAt: anchor),
            ])),
        ])
        #expect(store.broadcasts(mine: false).map(\.watched) == [true, false])
    }
}
