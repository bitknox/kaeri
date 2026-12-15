// mpv's events on their way to the main actor, gathered off it, so a main actor held up (the
// first keyboard of a run, a heavy layout) takes everything that came meanwhile in one turn and
// can tell which playheads are already old.

import KaeriPlayer
import Synchronization

/// mpv's events, read off the main actor as they come and handed over in batches: each batch is
/// everything that came since the last was taken.
final class MpvInbox: Sendable {
    /// The events not taken yet, shared with the reader.
    private final class Held: Sendable {
        let events = Mutex<[MpvEvent]>([])
    }

    private let held: Held
    private let reader: Task<Void, Never>
    /// One word each time the inbox fills from empty; it ends after mpv's last event.
    let batches: AsyncStream<Void>

    init(_ events: AsyncStream<MpvEvent>) {
        let (batches, wake) = AsyncStream.makeStream(of: Void.self)
        let held = Held()
        self.held = held
        self.batches = batches
        reader = Task.detached {
            for await event in events {
                let first = held.events.withLock {
                    $0.append(event)
                    return $0.count == 1
                }
                if first { wake.yield() }
            }
            wake.finish()
        }
        let reader = reader
        wake.onTermination = { _ in reader.cancel() }
    }

    deinit { reader.cancel() }

    /// Everything that came since the last take, oldest first.
    func take() -> [MpvEvent] {
        held.events.withLock { events in
            defer { events = [] }
            return events
        }
    }

    /// How many events wait (tests).
    var waiting: Int { held.events.withLock { $0.count } }

    /// What of `batch` is still worth saying: a playhead with a newer one behind it, and nothing
    /// between them that turns playback (a pause, a seek, a speed, a stall, another file), is
    /// already old. Said, the engine would take it as where the player is now, since a report is
    /// placed when it arrives: one held back a second by the main actor read a second behind the
    /// room and was nudged for it (0.6.1, A4).
    static func current(_ batch: [MpvEvent]) -> [MpvEvent] {
        var kept: [MpvEvent] = []
        kept.reserveCapacity(batch.count)
        // Where a playhead that nothing has turned since sits in `kept`.
        var lastPlayhead: Int?
        for event in batch {
            if isPlayhead(event) {
                if let last = lastPlayhead { kept.remove(at: last) }
                lastPlayhead = kept.count
            } else if !passesOver(event) {
                lastPlayhead = nil
            }
            kept.append(event)
        }
        return kept
    }

    private static func isPlayhead(_ event: MpvEvent) -> Bool {
        if case .property("time-pos", _) = event { true } else { false }
    }

    /// Events that say nothing of where the file plays or how: a playhead before one of these
    /// and after it is the same playhead, moved on.
    private static func passesOver(_ event: MpvEvent) -> Bool {
        switch event {
        case .log: true
        case .property(let name, _): passingProperties.contains(name)
        default: false
        }
    }

    private static let passingProperties: Set<String> = [
        "volume", "video-params", "current-tracks/video", "current-tracks/sub", "track-list", "aid",
        "sid", "sub-delay", "frame-drop-count", "demuxer-cache-state", "hwdec-current",
        "cache-buffering-state", "osd-dimensions",
    ]
}
