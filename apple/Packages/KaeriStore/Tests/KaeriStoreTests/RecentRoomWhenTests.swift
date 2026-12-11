// Recent rooms say when each room was last open. The engine's stamp is in seconds; read as
// milliseconds, a room from today read as a January 1970 date.

@testable import KaeriStore
import Foundation
import KaeriKit
import Testing

@MainActor
struct RecentRoomWhenTests {
    private let calendar = Calendar.current
    private var now: Date { calendar.date(from: DateComponents(year: 2026, month: 12, day: 6, hour: 15, minute: 30))! }

    private func seconds(_ date: Date) -> Int64 { Int64(date.timeIntervalSince1970) }

    @Test func aRoomFromTodayReadsItsTime() {
        let earlier = calendar.date(byAdding: .hour, value: -2, to: now)!
        #expect(RecentRoom.when(seconds(earlier), now: now) == earlier.formatted(date: .omitted, time: .shortened))
    }

    @Test func aRoomFromThisWeekReadsItsWeekday() {
        let back = calendar.date(byAdding: .day, value: -3, to: now)!
        #expect(RecentRoom.when(seconds(back), now: now) == back.formatted(.dateTime.weekday(.wide)))
    }

    @Test func anOlderRoomReadsItsDate() {
        let back = calendar.date(byAdding: .day, value: -30, to: now)!
        #expect(RecentRoom.when(seconds(back), now: now) == back.formatted(.dateTime.day().month(.wide)))
    }

    @Test func theRowsReadTheEnginesStampAsSeconds() {
        let room = RoomModel()
        let justNow = Date.now.addingTimeInterval(-60)
        room.apply(.roomRecent([RoomRecent(
            roomId: "room-1", id: 1, title: "Stardust Wayfarer", episode: "7", names: [], lastAt: seconds(justNow),
            coverUrl: nil)]))
        let row = try! #require(room.recent.first)
        // A minute ago is today, unless the test runs in the first minute after midnight.
        let today = calendar.isDate(justNow, inSameDayAs: .now)
        #expect(row.lastAt == (today ? justNow.formatted(date: .omitted, time: .shortened)
            : justNow.formatted(.dateTime.weekday(.wide))))
    }
}
