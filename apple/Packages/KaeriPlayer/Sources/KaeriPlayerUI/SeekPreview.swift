// Scrubbing: the frame under the finger from a second, hidden mpv, and the pace the finger sets.

import KaeriKit
import KaeriPlayer
import KaeriStore
import KaeriStrings
import CoreGraphics
import Foundation
import Observation
import os

/// What the preview opens: the stream, or the engine's `Thumbnails` address when it differs,
/// with the options that reach the stream (headers and the like), never the playback's own.
public struct PreviewSource: Equatable, Sendable {
    public var url: String
    public var options: [String: String]

    /// The options of a `Load` a second mpv needs to read the same stream.
    static func reaching(_ options: [String: String]) -> [String: String] {
        options.filter { name, _ in
            ["header", "user-agent", "referrer", "cookie", "-lavf-o", "tls-"].contains { name.contains($0) }
        }
    }
}

/// A second mpv, hidden, that shows the 160 × 90 frame at the scrubbing finger: opened on the
/// first scrub of a file, kept for the next ones, and closed with the file. It opens at the
/// time asked, exactly, and seeks nothing until its first frame: mpv refuses a seek before the
/// file is open. Then keyframe seeks while the pointer moves, the newest only: one waiting at a
/// time while mpv works on the last. Once nothing newer waits, an exact seek to the same time,
/// so the frame shown is the one there and not the keyframe's, which can be seconds off.
@MainActor @Observable
public final class SeekPreview {
    /// The frame's size, in points.
    public static let size = CGSize(width: 160, height: 90)

    /// The layer the preview draws into, while there is one.
    public private(set) var layer: MpvLayer?
    /// It has drawn a frame.
    public private(set) var ready = false

    @ObservationIgnored private let make: @MainActor () -> any PlayerBackend
    @ObservationIgnored private var backend: (any PlayerBackend)?
    @ObservationIgnored private var source: PreviewSource?
    @ObservationIgnored private var listener: Task<Void, Never>?
    @ObservationIgnored private var busy = false
    @ObservationIgnored private var ending: [Task<Void, Never>] = []
    @ObservationIgnored private var target: Double?
    /// The time of the last keyframe seek, until an exact seek has taken it there.
    @ObservationIgnored private var rough: Double?
    /// The waits in `settled()`.
    @ObservationIgnored private var settling: [CheckedContinuation<Void, Never>] = []
    /// The screen the preview was last on, for the next file's mpv.
    @ObservationIgnored private var screen: DisplayInfo?
    /// The mpv has begun: a move goes to it straight away. Before that it has no handle to take
    /// one, and the opening tells it the newest screen once it has.
    @ObservationIgnored private var begun = false

    init(make: @escaping @MainActor () -> any PlayerBackend) {
        self.make = make
    }

    /// The preview's mpv: video only, paused, no audio or subtitles, SDR. Its seeks are
    /// precise unless a seek asks for a keyframe, as the opening `start` is.
    public static func mpv() -> MpvClient {
        var configuration = MpvConfiguration()
        configuration.hdr = false
        configuration.logLevel = "error"
        configuration.subtitleFallback = nil
        configuration.options = [
            "aid": "no", "sid": "no", "ao": "null", "pause": "yes", "keep-open": "yes",
            "osd-level": "0",
        ]
        return MpvClient(configuration: configuration)
    }

    /// Show the frame at `seconds` of `source`.
    func show(_ seconds: Double, of source: PreviewSource) {
        if backend == nil || self.source != source {
            // The opening takes it there.
            open(source, at: seconds)
            return
        }
        target = seconds
        pump()
    }

    private func open(_ source: PreviewSource, at seconds: Double) {
        close()
        let backend = make()
        let layer = MpvLayer()
        layer.resize(to: Self.size, scale: 2)
        self.backend = backend
        self.layer = layer
        self.source = source
        let events = backend.events()
        let opened = ContinuousClock.now
        AppLog.info("preview", "opening \(AppLog.address(source.url)) with \(source.options.keys.sorted().joined(separator: ", ")) at \(Int(seconds)) s")
        listener = Task { @MainActor [weak self] in
            for await event in events {
                guard let self, self.backend === backend else { return }
                switch event {
                case .playbackRestart where !self.ready:
                    self.ready = true
                    AppLog.info("preview", "first frame, \(AppLog.ms(since: opened)) ms after opening")
                    // The file is open: the seeks asked for meanwhile go now.
                    self.busy = false
                    self.pump()
                case .endFile(let end) where end.reason == "error":
                    AppLog.warn("preview", "the preview could not open its file: \(end.error ?? "no reason given")")
                    self.gaveUp()
                case .log(let line) where line.level == "error" || line.level == "fatal":
                    AppLog.warn("preview", "mpv \(line.prefix): \(line.text)")
                default:
                    break
                }
            }
        }
        busy = true
        let handed = HandedLayer(layer: layer)
        Task { @MainActor [weak self] in
            do {
                try await backend.begin(on: handed.layer)
                if let screen = self?.began(backend) { await backend.display(screen) }
                var options = source.options
                options["start"] = String(seconds)
                _ = try await backend.perform(.load(url: source.url, options: options))
                // Busy until the first frame: a seek before mpv has the file open is refused.
            } catch {
                AppLog.warn("preview", "the preview did not open: \(AppLog.redacting("\(error)"))")
                guard let self, self.backend === backend else { return }
                self.gaveUp()
            }
        }
    }

    /// The file never opens: nothing is sought in it, and nothing waits on it.
    private func gaveUp() {
        target = nil
        rough = nil
        busy = false
        settle()
    }

    /// Seek to the newest target, when mpv is free.
    private func pump() {
        guard !busy else { return }
        guard let backend else {
            settle()
            return
        }
        let seconds: Double
        let mode: SeekMode
        if let newest = target {
            (seconds, mode) = (newest, .keyframe)
            target = nil
            rough = newest
        } else if let resting = rough {
            (seconds, mode) = (resting, .absolute)
            rough = nil
        } else {
            settle()
            return
        }
        busy = true
        Task { @MainActor [weak self] in
            _ = try? await backend.perform(.seek(seconds: seconds, mode: mode))
            guard let self, self.backend === backend else { return }
            self.busy = false
            self.pump()
        }
    }

    /// The screen the preview is on, as its surface reports it: mpv learns the refresh rate, as
    /// the playback's does. Without it the Mac showed each rest's exact frame only at the next
    /// request, the keyframe's meanwhile (F45).
    func moved(to display: DisplayInfo) {
        screen = display
        // While it opens, the opening tells it, once: sent now, mpv would drop it before it has
        // begun or take it twice after (F87).
        guard let backend, begun else { return }
        Task { await backend.display(display) }
    }

    /// The opening's mpv has begun: from now on moves go straight to it, and the screen it is on
    /// goes now. Nothing for an mpv closed meanwhile.
    private func began(_ opened: any PlayerBackend) -> DisplayInfo? {
        guard backend === opened else { return nil }
        begun = true
        return screen
    }

    /// The layer changed size.
    func resized() {
        guard let backend else { return }
        Task { await backend.resized() }
    }

    /// Wait until mpv has opened the file and taken the newest seek asked of it, or until the
    /// preview has closed: what the tests wait on rather than a clock, as with
    /// `PlayerModel.handedOver()`.
    func settled() async {
        guard busy else { return }
        await withCheckedContinuation { settling.append($0) }
    }

    private func settle() {
        let waiting = settling
        settling = []
        for continuation in waiting { continuation.resume() }
    }

    /// The previews' mpvs still shutting down, for a test.
    var shuttingDown: Int { ending.count }

    /// Wait until every preview closed has shut down.
    func finished() async {
        let tasks = ending
        ending = []
        for task in tasks { await task.value }
    }

    /// Done with this file, or with previews: mpv shuts down.
    func close() {
        listener?.cancel()
        listener = nil
        if let backend {
            // Kept for `finished()` only until mpv has shut down.
            let task = Task.detached { await backend.end() }
            ending.append(task)
            Task { @MainActor [weak self] in
                await task.value
                self?.ending.removeAll { $0 == task }
            }
        }
        backend = nil
        layer = nil
        source = nil
        target = nil
        rough = nil
        busy = false
        ready = false
        begun = false
        settle()
    }
}

/// How fast scrubbing moves: the whole line is the whole file, at half speed with the finger
/// 48 pt above it, a quarter past 96 pt, or with ⌥ held on the Mac. A change of pace starts
/// from where the thumb is, so the playhead never jumps.
public struct ScrubPace: Equatable, Sendable {
    public private(set) var factor: Double = 1
    private var anchorTime: Double = 0
    private var anchorX: CGFloat = 0

    public init() {}

    /// The pace for a finger `lifted` points above the line, or ⌥ held.
    public static func factor(lifted: CGFloat, option: Bool) -> Double {
        if option || lifted > 96 { return 0.25 }
        if lifted > 48 { return 0.5 }
        return 1
    }

    /// "Half-speed scrubbing", while it is.
    public static func label(_ factor: Double) -> String? {
        switch factor {
        case 0.5: L.playerScrubHalf
        case 0.25: L.playerScrubQuarter
        default: nil
        }
    }

    /// Where the drag starts: the time under the finger.
    public mutating func start(at x: CGFloat, width: CGFloat, duration: Double) -> Double {
        factor = 1
        anchorX = x
        anchorTime = min(duration, max(0, Double(x / max(width, 1)) * duration))
        return anchorTime
    }

    /// The time for the finger at `x`, `lifted` above the line, at `current` now.
    public mutating func time(
        at x: CGFloat, lifted: CGFloat, option: Bool, width: CGFloat, duration: Double, current: Double
    ) -> Double {
        let pace = Self.factor(lifted: lifted, option: option)
        if pace != factor {
            factor = pace
            anchorX = x
            anchorTime = current
        }
        let moved = Double((x - anchorX) / max(width, 1)) * duration * factor
        return min(duration, max(0, anchorTime + moved))
    }
}
