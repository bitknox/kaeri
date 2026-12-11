// The player the app hosts for the engine: its ops carried out on mpv, mpv's events reported
// back, and what the player's screens show.

import KaeriKit
import KaeriPlayer
import KaeriStore
import KaeriStrings
import CoreGraphics
import Foundation
import Observation
import QuartzCore
import os
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// The app's one player, on the main actor.
///
/// - The engine's `PlayerOps` run on mpv in order, one op to one call, on a task of their own
///   that awaits each: nothing waits on mpv from the main thread.
/// - mpv's events become the engine's `PlayerReport`s, for the playback whose file mpv has: a
///   `Load` belongs to its playback from mpv's `start-file` on, and what comes before it to the
///   playback before.
/// - `Quit`, and the viewer closing the player, report `Ended { Quit }` and then `Closed`; `Close`
///   says nothing. Either way mpv shuts down, and every op after it for those playbacks is
///   refused, until the engine opens a player again.
/// - The engine's `PlayerUi` is kept here until it says otherwise, with the cards' timing: the Up
///   Next countdown runs on the playhead from `ending_at`, and sends `PlayNext` at zero.
@MainActor @Observable
public final class PlayerModel {
    public typealias Send = @MainActor (Command) -> Void

    // MARK: Wiring

    @ObservationIgnored let send: Send
    @ObservationIgnored private let makeBackend: (@MainActor () -> any PlayerBackend)?
    @ObservationIgnored private var backend: (any PlayerBackend)?
    @ObservationIgnored private var work: AsyncStream<Work>.Continuation?
    @ObservationIgnored private var worker: Task<Void, Never>?
    @ObservationIgnored private var listener: Task<Void, Never>?
    /// mpv's events not taken yet (see `MpvInbox`).
    @ObservationIgnored private var inbox: MpvInbox?
    /// How many of mpv's events wait for the main actor (tests).
    var eventsWaiting: Int { inbox?.waiting ?? 0 }
    @ObservationIgnored private var ticker: Task<Void, Never>?
    /// When the playback on screen was staged or started, for the log's timings.
    @ObservationIgnored private var since: ContinuousClock.Instant?
    /// mpvs shutting down, off the main thread: what `finished()` waits for.
    @ObservationIgnored private var ending: [Task<Void, Never>] = []
    /// The waits in `handedOver()` whose marks mpv's queue has not reached, by mark.
    @ObservationIgnored private var marks: [Int: CheckedContinuation<Void, Never>] = [:]
    @ObservationIgnored private var lastMark = 0
    /// What mpv has warned of for this file, said once each.
    @ObservationIgnored private var mpvSaid: Set<String> = []
    @ObservationIgnored let nowPlaying = NowPlaying()
    @ObservationIgnored private let awake = KeepAwake()
    @ObservationIgnored private let lowPower: @MainActor () -> Bool
    /// What the model reads as now, and waits on.
    @ObservationIgnored let time: Timekeeper
    /// The frame under the scrubbing finger.
    public let preview: SeekPreview

    private enum Work: Sendable {
        case call(MpvCall)
        /// A file for `playback`: mpv's answer names the playlist entry its `start-file` will.
        case load(PlaybackId, url: String, options: [String: String])
        case display(DisplayInfo)
        case resized
        /// A wait in `handedOver()`: reached once mpv has had everything queued before it.
        case mark(Int)
        /// A subtitle or audio file the viewer picked, added and selected (`loadTrack`).
        case trackFile(Track.Kind, path: String)
        /// The picture on screen, taken before a switch's load clears it.
        case hold(Int)
        /// The ASS header of subtitle track `track`, read for where its lines rest.
        case subtitleHeader(track: Int)
    }

    /// A load on its way to mpv, and the playlist entry mpv made for it once it answers.
    private struct Load {
        let playback: PlaybackId
        var entry: Int64?
    }

    /// `send` hands the engine a command; `backend` makes the mpv for each player opened, and
    /// `preview` the hidden one for seek previews, which are off while `lowPower` says so. `time`
    /// is the wall clock but in tests, which move their own.
    public init(
        send: @escaping Send,
        backend: (@MainActor () -> any PlayerBackend)? = nil,
        preview: @escaping @MainActor () -> any PlayerBackend = { SeekPreview.mpv() },
        lowPower: @escaping @MainActor () -> Bool = { ProcessInfo.processInfo.isLowPowerModeEnabled },
        copy: @escaping @MainActor (String) -> Void = { PlayerModel.pasteboard($0) },
        time: Timekeeper = .wall
    ) {
        self.send = send
        self.time = time
        self.copy = copy
        self.makeBackend = backend
        self.preview = SeekPreview(make: preview)
        self.lowPower = lowPower
        nowPlaying.model = self
        clock = time.now()
        lastInput = clock
    }

    /// The app's mpv: audio and video as the platform plays them, keeping the shaders libplacebo
    /// compiles in `shaderCache`, so upscaling does not compile its chain again on every start,
    /// with `options` besides (the caption style's).
    public static func mpv(shaderCache: URL? = nil, options: [String: String] = [:]) -> MpvClient {
        var configuration = MpvConfiguration()
        if let shaderCache, (try? FileManager.default.createDirectory(at: shaderCache, withIntermediateDirectories: true)) != nil {
            configuration.shaderCache = shaderCache
        }
        configuration.options = options
        // mpv's lines from info up, for the player log (see `handle`).
        configuration.logLevel = "info"
        // The demuxer's audio tap for finding skip times: the engine's callback, on this core.
        configuration.audioTap = audioTapCallback()
        return MpvClient(configuration: configuration)
    }

    /// Where mpv keeps its compiled shaders: `<cache>/mpv-shaders`, once the app's cache is known.
    @ObservationIgnored public var shaderCache: URL?


    // MARK: The player

    /// Whether the player is up: from the playback staged, or the engine's Open, until it closes.
    public private(set) var isPresented = false
    /// The layer mpv draws into, while there is an mpv.
    public private(set) var layer: MpvLayer?
    /// The window fills the screen: the engine's Open and its cycles, and the viewer's.
    public var fullScreen = false
    /// On its way back into the browsing, which shows again under it: the Mac's player shrinking
    /// into its banner after Back. It stays set as the player goes, so the view leaving keeps
    /// the opacity it faded to, until the next player comes up.
    public var returning = false

    /// The newest playback the engine has spoken of, whose file the player shows or is opening.
    public private(set) var playback: PlaybackId?
    /// The playback whose Open made this player.
    @ObservationIgnored private var opened: PlaybackId?
    /// Loads sent to mpv whose files have not started, oldest first.
    @ObservationIgnored private var loads: [Load] = []
    /// A `start-file` heard before its `loadfile` answered with the entry it names.
    @ObservationIgnored private var startedEarly: Int64?
    /// The playback whose file mpv has now.
    @ObservationIgnored var current: PlaybackId?
    /// What each playback's Load opened, for the seek preview to open too.
    @ObservationIgnored private var sources: [PlaybackId: PreviewSource] = [:]
    /// Where previews are read from instead of the stream, when the engine says so.
    public private(set) var thumbnails: String?
    /// Every playback up to this one is over: its ops are refused.
    @ObservationIgnored private var closedThrough: PlaybackId?
    /// The viewer closed the player: every op is refused until the engine stages a playback
    /// again, so one it was still finding cannot bring the player back up.
    @ObservationIgnored private var closedByViewer = false
    /// A playback has been staged that has said nothing yet: the one on screen, if any, is older,
    /// and stopping is for the staged one, which only a Stop for whatever plays reaches.
    @ObservationIgnored private var stagedAhead = false
    /// The playbacks the engine has been told this player closed for.
    @ObservationIgnored private var closedSaid: Set<PlaybackId> = []

    // MARK: What the engine says

    public private(set) var staged: StagedPlayback?
    public private(set) var starting: StartingScreen?
    /// What the engine has said of the start under way: the steps behind the starting screen.
    public private(set) var walk: StartingWalk?
    /// The task that shows the step line waiting out its hold.
    @ObservationIgnored private var holdRelease: Task<Void, Never>?
    /// On a roll-on, the starting screen keeps to the ground until 600 ms from the roll-on, so a
    /// warmed next episode goes from the ground straight to its picture.
    public private(set) var startingQuiet = false
    /// A roll-on's starting screen that showed stays up its 0.6 s past the first frame.
    public private(set) var startingHeld = false
    /// When the app sent Play next or the engine rolled on by itself, until a playback is staged.
    @ObservationIgnored private var rollOnAt: ContinuousClock.Instant?
    /// When the staged roll-on's starting screen may show, until its first frame.
    @ObservationIgnored private var rollOnShowsAt: ContinuousClock.Instant?
    @ObservationIgnored private var rollOnTimer: Task<Void, Never>?
    public private(set) var episode: EpisodeOnScreen?
    public private(set) var menus: PlayerMenus?

    // MARK: The Episodes and Sources panel

    /// The panel is open: a switch that lands while it is closed says so in a notice.
    public var panelOpen = false
    /// The episode's releases across every source, as the panel last asked for them.
    public internal(set) var panelReleases: PanelReleases?
    /// The switch picked in the panel, from the pick until it lands, or its failure until the
    /// next pick.
    public internal(set) var panelSwitch: PanelSwitch?
    /// The name the source playing goes by: from the start's Found, then from each switch that
    /// lands.
    public internal(set) var playingSource: String?
    /// The release playing, when one was picked in the panel and landed.
    public internal(set) var playingRelease: SourceCandidate?
    /// The switch to the other version, subtitled or dubbed, from the pick until it lands, or
    /// its failure until the next pick.
    public internal(set) var versionSwitch: VersionSwitch?
    /// What the next file mpv starts comes from, from a switch's Loading, or the engine moving
    /// on by itself, until it lands or fails.
    private var nextFile: NextFile?
    /// What a screenshot or recording puts the panel in (PlayerShots).
    public internal(set) var panelShot: PanelShot?
    /// Holding the picture over the video while a switch loads (`PlayerSwitch` Loading to
    /// Landed or Failed): the starting screen stays away and the seek line stays at `holdAt`.
    public internal(set) var holding = false
    /// Where the switch loads at, while holding.
    @ObservationIgnored var holdAt: Double?
    /// The picture held, once mpv has handed it over; it stays a moment after the hold ends, for
    /// the crossfade.
    public internal(set) var heldPicture: HeldPicture?
    /// Holding the last frame over the video through a roll-on, from its load to the next
    /// episode's first frame: the two crossfade, never through black or the ground (U1).
    public internal(set) var rollHeld = false
    /// When the roll-on's hold began: its loading line shows after a second of it.
    @ObservationIgnored var rollHeldSince: ContinuousClock.Instant?
    /// A roll-on began and its load has not come yet.
    @ObservationIgnored private var rollAwaitsLoad = false
    /// Something is held over the video: a switch's picture or a roll-on's last frame.
    public var pictureHeld: Bool { holding || rollHeld }
    @ObservationIgnored var holdSerial = 0
    @ObservationIgnored var heldRelease: Task<Void, Never>?
    public private(set) var skip: SkipOffer?
    public internal(set) var undo: UndoOffer?
    /// The marking bar of the playback on screen, as the engine last said it (skip intro).
    public internal(set) var skipMark: SkipMarkView?
    /// A prompt about the skip times: "Was that the opening?", "Wrong opening times?" or the
    /// sharing question.
    public internal(set) var skipPrompt: SkipPromptOffer?
    /// The Skip times panel is open.
    public internal(set) var skipTimesOpen = false
    /// The edge the review's arrow keys move: Tab changes it.
    public var markEdge: SkipEdge = .start
    /// Marking is off while a room plays: the app sets it from the room's state.
    public var marksBlocked = false
    /// Whether this device is in a room, which the menus' Say Something… needs.
    public var inRoom = false
    /// Hide chat in rooms, or the room's own: Say Something… is dimmed.
    public var roomChatOff = false
    /// In a room the opening's skip is the room's: it skips for everyone and the chat says who.
    @ObservationIgnored public var skipsWithRoom: (@MainActor (Double) -> Void)?
    /// In a room with no source for this device (the room's panel says so over the video): the
    /// Episodes and Sources panel's Sources tab chooses one for the room. The app sets it, the
    /// room's episode and the room's two calls from the room's state.
    public var roomNeedsSource = false
    public var roomEpisode: (id: AnilistId, episode: String)?
    /// The Sources tab is open (true) or closed without a pick (false), for the room to say so.
    @ObservationIgnored public var roomChoosing: (@MainActor (Bool) -> Void)?
    /// A release picked there plays in the room, at the room's place.
    @ObservationIgnored public var roomPlays: (@MainActor (SourceCandidate) -> Void)?
    /// The room draws its own Skip opening (the Mac's, over the room's column edge).
    public var roomDrawsSkip = false
    /// Where the room's Skip opening goes, while in one and the opening's offer stands.
    public var roomSkip: Double? { inRoom && skip?.kind == .opening ? skip?.to : nil }
    /// Counts the asks to open the chat field (Playback › Say Something…).
    public private(set) var chatRequests = 0
    public func requestChat() { chatRequests += 1 }
    public private(set) var upNext: UpNextCard?
    public private(set) var stall: StallCard?
    public private(set) var resume: ResumeNote?
    public private(set) var alert: PlayerAlert?
    /// Whether an alert from the engine is not for the notice column: set by the app, which knows
    /// the party's chat.
    public var alertFilter: (@MainActor (String) -> Bool)?
    public private(set) var upscaler: String?
    public private(set) var hdr: String?
    /// The playback never played: "Couldn't play episode 7", with Choose source and Close.
    public private(set) var failure: PlaybackFailure?
    /// The viewer asked for the episode's releases; `sourceChoices` is nil until they come.
    public private(set) var choosingSource = false
    public private(set) var sourceChoices: [SourceCandidate]?
    /// With no release listed, what each source said, by the name it goes by.
    public private(set) var sourceMisses: [MissedListing] = []
    /// The player closed before a frame: waiting for the engine to say whether it failed.
    @ObservationIgnored private var verdictPending = false
    /// A party play found no source: the party's sheet says so, and the player closes.
    @ObservationIgnored private var roomSaysWhy = false
    /// "Still watching?": the episodes rolled on in a row with nobody there, which pauses.
    public private(set) var stillWatching = false
    /// Skips the viewer has taken, for the haptic that answers each (T4).
    public private(set) var skipsTaken = 0
    /// Marks the viewer has saved, for the haptic that answers each.
    public internal(set) var skipSaves = 0
    /// After how many episodes in a row with nobody there it asks, as the engine last said: `0`
    /// is never.
    public private(set) var stillWatchingAfter = PlayerTiming.stillWatchingAfter
    /// Keep waiting was answered: no stall card until this stall ends.
    @ObservationIgnored private var stallWaived = false

    // MARK: Stats for nerds

    /// Stats for nerds is up: remembered while the app runs, so every playback after opens with
    /// it, and never across launches.
    public private(set) var statsShown = false
    /// The panel's stats as the engine last said them while it was up.
    public private(set) var stats: PlayerStats?
    /// Since when the panel has had no file's figures, while it has none: it was opened, or a
    /// file started, before the file opened.
    public private(set) var statsWaitingSince: ContinuousClock.Instant?
    /// When Copy stats last put the lines on the clipboard, for "Copied".
    public private(set) var statsCopiedAt: ContinuousClock.Instant?
    /// Puts Copy stats' lines on the clipboard: the pasteboard, or the tests' own.
    @ObservationIgnored private let copy: @MainActor (String) -> Void
    /// The app, the system and the device, for Copy stats.
    @ObservationIgnored public var statsAbout: @MainActor () -> StatsAbout = { .here }

    // MARK: What mpv says

    /// The playhead, to a quarter of a second: what the screens read.
    public private(set) var position: Double = 0
    /// The playhead as mpv last said it.
    @ObservationIgnored public private(set) var playhead: Double = 0
    public private(set) var duration: Double?
    public private(set) var paused = false
    /// Whether the episode has been far enough on for its discussion to be offered.
    private(set) var discussionWatch = PlayerDiscussion()
    /// The app's discussions, for the More menu and the Playback menu.
    public var discussionHost: DiscussionHost?
    /// Why finding skip times from the audio is paused, as the engine's settings say, for the
    /// Skip times panel. Nothing else in the player says it.
    #if FIXTURES
    /// A shot of a card holds it up, as a screen reader does.
    @ObservationIgnored public var holdsPromptsForShot = false
    /// When a shot's panel, already open, asks for the episode's sources, in milliseconds since
    /// 1970, said ahead in the player's accessibility so a UI test counts its pictures from it.
    public internal(set) var panelAsksAt: Int?
    /// Until then the panel asks nothing, so it is in place before the clock starts.
    @ObservationIgnored var holdsPanelAsk = false
    #endif
    @ObservationIgnored public var skipFindPause: @MainActor () -> SkipFindPause? = { nil }
    /// The viewer's speed, as the speed button, menus and keys show and step it. A room's nudge
    /// (`roomNudges`) is not the viewer's choice and leaves it as it was.
    public private(set) var speed: Double = 1
    /// The speed mpv plays at now, a room's nudge included: what the system's media controls
    /// count the playhead on with.
    public private(set) var rate: Double = 1
    /// The speeds a room's drift band plays a member at while it closes a gap: kaeri-room's
    /// `SPEEDUP_RATE` and `SLOWDOWN_RATE`, 1 ± its `NUDGE_STEP` of 0.05.
    nonisolated static let roomNudges: [Double] = [1.05, 0.95]
    /// A speed the viewer picked in a room, until mpv plays at it: a pick that is a nudge rate
    /// shows all the same.
    @ObservationIgnored private var speedAsked: Double?
    /// The volume as mpv last reported it.
    public private(set) var volume: Double = 100
    /// The volume the viewer last asked for, until mpv reports it: the line moves on the step
    /// rather than after the engine's round trip, and steps taken meanwhile build on it.
    private(set) var volumeAsked: (volume: Double, at: ContinuousClock.Instant)?
    /// What the volume line shows: the step asked for, then mpv's word.
    public var shownVolume: Double { volumeAsked?.volume ?? volume }
    /// mpv's `volume-max`, which `add volume` stops at.
    static let volumeMax: Double = 130
    public private(set) var muted = false
    /// Every player opens muted inside itself (mpv's own `mute`), the audio output still running:
    /// a testing run's sound stays out of the room it runs in. Unmute still works.
    public var startsMuted = false
    public private(set) var chapters: [Chapter] = []
    /// The openings and endings the engine marked, by playback: the ones skipping goes by. Until
    /// it has said for the file playing, the chapters stand in.
    public private(set) var timelines: [PlaybackId: [TimelineMark]] = [:]
    /// What mpv holds ahead, as the engine last said for the file playing.
    public private(set) var buffered: [TimeRange] = []
    public private(set) var tracks: [Track] = []
    public private(set) var audioTrack: Int64?
    public private(set) var subtitleTrack: Int64?
    /// mpv is waiting for data, since then.
    public private(set) var bufferingSince: ContinuousClock.Instant?
    /// The picture's shape as mpv displays it, width over height, once mpv has said: where the
    /// buffering line sits, and the floating window's shape in Picture in Picture.
    public private(set) var videoAspect: Double?
    /// The file playing has put a picture up.
    public private(set) var hasPicture = false

    // MARK: The viewer

    /// Now, a few times a second while the player is up: what the cards' timing reads.
    public private(set) var clock = ContinuousClock.now
    /// The last tap, pointer movement or key: the controls hide a while after it.
    public private(set) var lastInput = ContinuousClock.now
    /// What keeps the controls up: scrubbing, a menu open, the pointer over the bar.
    public private(set) var holds: Set<String> = []
    /// Up for a screenshot, whatever else says.
    public var pinnedControls = false
    /// The seek line's width as it is drawn, in points, for the session driver's tick label.
    @ObservationIgnored var seekLineWidth: Double = 0
    /// The menu row drawn as if the pointer were over it, by its title, for a screenshot.
    public var pointedRow: String?
    /// Picture in Picture: the picture in the system's floating window while the app browses.
    /// Set by `PictureInPicture` as the picture leaves the player and returns.
    public internal(set) var pictureInPicture = false
    /// Where Picture in Picture is, for the button and the menu.
    public internal(set) var pictureInPicturePhase: PictureInPicturePhase = .inline {
        didSet { if pictureInPicturePhase != oldValue { followVideoTrack() } }
    }
    /// On iPhone and iPad, the layer Picture in Picture shows, which the player keeps beneath the
    /// picture.
    public internal(set) var pictureInPictureLayer: CALayer?
    /// What toggles Picture in Picture, where the device has it.
    @ObservationIgnored var pictureInPictureToggle: (@MainActor () -> Void)?
    /// The last frame Picture in Picture's window was given, for a capture of it.
    @ObservationIgnored public internal(set) var pictureInPictureFrame: (@MainActor () -> CGImage?)?

    /// The player has the main window, or the screen on iPhone and iPad: up, and not in Picture
    /// in Picture.
    public var inMainWindow: Bool { isPresented && !pictureInPicture }

    /// Picture in Picture can be asked for: there is a picture to put in it.
    public var pictureInPictureAvailable: Bool { pictureInPictureToggle != nil && isPresented && hasPicture }

    /// What Play on TV hands the episode playing to: the app's TV picker. None, and the player
    /// has no Play on TV button.
    @ObservationIgnored public var playOnTVHandler: (@MainActor (TVPlayRequest) -> Void)?

    /// Told what plays whenever Now Playing is, and `nil` once the player closes: the playback's
    /// Live Activity on iPhone (AppStore's `playbackChanged`).
    @ObservationIgnored public var onLiveActivity: (@MainActor (PlaybackActivityFeed.Playing?) -> Void)?

    /// Play on TV can be asked for: an episode is staged, and the app has a TV picker.
    public var playOnTVAvailable: Bool { playOnTVHandler != nil && staged != nil }

    /// Hand the episode playing to a TV, from where it is: this one pauses while the viewer
    /// chooses, and closes once the TV plays it.
    public func playOnTV() {
        guard let handler = playOnTVHandler, let staged else { return }
        pause()
        handler(TVPlayRequest(
            id: staged.id, title: staged.title, episode: staged.episode,
            from: position > 5 ? position : nil, fromPlayer: true))
    }

    /// Into the system's floating window, or back out of it: the button, ⌥⌘P and the menu.
    public func togglePictureInPicture() {
        guard pictureInPictureAvailable || pictureInPicturePhase != .inline else { return }
        pictureInPictureToggle?()
    }

    /// A play asked for in the app while the picture floats in Picture in Picture: Resume on a
    /// title page, a Continue card. The picture comes back into the player, where what plays
    /// shows. True when it is a plain play of the episode on screen, which then plays on where it
    /// is rather than loading again, and is not sent.
    public func playAsked(_ command: Command) -> Bool {
        guard pictureInPicture else { return false }
        let asked: (id: AnilistId, episode: String, again: Bool)
        switch command {
        case .play(let id, let episode, let fromStart, _): asked = (id, episode, fromStart)
        case .playSource(let id, let episode, _, _), .playLocal(let id, let episode, _, _):
            asked = (id, episode, true)
        default: return false
        }
        Self.note(.info, "picture in picture: a play asked for in the app brings the picture back")
        togglePictureInPicture()
        guard !asked.again, failure == nil, backend != nil, let staged else { return false }
        return staged.id == asked.id && staged.episode == asked.episode
    }
    /// The pointer over the seek line on the Mac, at this time: the bubble shows there.
    public private(set) var hovering: Double?
    /// How fast scrubbing moves now: 1, ½ or ¼.
    public private(set) var scrubPace: Double = 1
    /// How much of the picture's height the controls take while they are up, percent: what the
    /// subtitles are lifted by, on top of the viewer's Raise.
    @ObservationIgnored private(set) var controlsLift: Double = 0
    /// The lift easing `sub-pos` there, while it runs.
    @ObservationIgnored private(set) var subtitleTween: Task<Void, Never>?
    /// The share of the picture's height the controls take while they are up, zero while they
    /// are away: what the lift is worked out from again when the track or the size changes.
    @ObservationIgnored private var controlsShare: Double = 0
    /// mpv's `osd-dimensions`, and where the subtitle track's lines rest, as mpv last said.
    @ObservationIgnored private(set) var subtitleFrame: SubtitleFrame?
    @ObservationIgnored private(set) var subtitlePlacement: SubtitlePlacement = .unknown
    /// Counts subtitle track changes, so a header read for an earlier track is dropped.
    @ObservationIgnored private var subtitleTrackChanges = 0
    /// The Details list is open on the starting screen, remembered on this device.
    public var startDetailsOpen = UserDefaults.standard.bool(forKey: PlayerModel.detailsKey) {
        didSet { UserDefaults.standard.set(startDetailsOpen, forKey: Self.detailsKey) }
    }
    nonisolated static let detailsKey = "kaeri.player.startDetails"
    /// The starting screen held over the picture, for a screenshot of it.
    public var holdsCurtain = false
    /// Scrubbing, at this time: the seek line follows the finger, not mpv.
    public private(set) var scrubbing: Double?
    @ObservationIgnored private var scrubSent: Double?
    /// Episodes rolled on in a row since the viewer last did anything.
    @ObservationIgnored private(set) var rolledOn = 0
    @ObservationIgnored private var rollPending = false

    #if os(macOS)
    public static let controlsHide = PlayerTiming.controlsHideMac
    #else
    public static let controlsHide = PlayerTiming.controlsHideTouch
    #endif

    // MARK: The engine's events

    /// One of the engine's events: the player's ops and interface, and the playback around them.
    public func apply(_ event: Event) {
        switch event {
        case .playerOps(let playback, let ops):
            for op in ops { apply(op, for: playback) }
        case .playerUi(let playback, let ui):
            apply(ui, for: playback)
        case .playbackStaged(let id, let title, let episode, let episodeTitle, _, let resume, let alwaysPrivate):
            since = time.now()
            // Said again for the same play (idempotent), it keeps what the start has told.
            if walk?.id != id || walk?.episode != episode {
                walk = StartingWalk(id: id, episode: episode, resume: resume, at: since ?? time.now())
                nextFile = nil
                holdRelease?.cancel()
                stagedRollOn(at: since ?? time.now())
            }
            closedByViewer = false
            stagedAhead = true
            failure = nil
            choosingSource = false
            sourceChoices = nil
            verdictPending = false
            roomSaysWhy = false
            // A play staged anew, as the episode started again in the other version is when
            // nothing played yet: no switch of it is on its way.
            versionSwitch = nil
            let anotherEpisode = staged?.id != id || staged?.episode != episode
            if anotherEpisode { panelEpisodeChanged() }
            staged = StagedPlayback(
                id: id, title: title, episode: episode, episodeTitle: episodeTitle, alwaysPrivate: alwaysPrivate)
            // An open panel asks for the next episode's sources at once, as it does when it opens.
            if anotherEpisode, panelOpen { loadPanelReleases() }
            present()
        case .startingStep(let id, let episode, let step, let line):
            guard isPresented, !closedByViewer, walk?.id == id, walk?.episode == episode else { return }
            if case .found(_, let source, _, _) = step, let source { startFound(source) }
            // A stream that broke off: the engine tries another, from a source it says once the
            // stream plays.
            if case .tryingAnotherStream = step, walk?.pictured == true { nextFile = NextFile(source: nil) }
            walk?.take(step, line: line, at: time.now())
            holdLine()
        case .playbackEnded(_, let ending, let rollingOn, let said):
            // The rolled-on episode ended before its first frame (failed, or stopped): the held
            // frame goes at once, and the player's own error or close follows as always.
            if rollHeld, !rollingOn { releaseHold(fade: false) }
            if rollingOn {
                // Not when the viewer sought into the ending: someone was there.
                rollPending = !(upNext?.sought ?? false)
                rolledOn(at: time.now())
            } else if backend == nil, ending == .failed, isPresented, roomSaysWhy {
                // The room's panel over the video says why and offers the sources: the player
                // stays up under it rather than vanish. Only a room says why (the no-source
                // events are the room's), and on a phone this comes before the player's view, so
                // before the view says the player is in a room.
                verdictPending = false
            } else if backend == nil, ending == .failed, isPresented, !roomSaysWhy, let episode = startingEpisode {
                // It never played: no stream was found, or none showed a frame. Say so where the
                // viewer is looking, with another source to choose, rather than vanish.
                verdictPending = false
                failure = PlaybackFailure(id: staged?.id, episode: episode, view: said.map { StartFailureView(why: $0.why, text: $0.text, episode: episode, asked: $0.asked, unreached: $0.unreached, heldBack: $0.heldBack) } ?? StartFailureView())
                Self.note(.warn, "couldn't play episode \(episode)")
            } else if backend == nil {
                // Nothing was opened for it, or it played elsewhere, or it is simply over.
                verdictPending = false
                dismiss()
            }
        case .roomNoSource:
            // The room's panel over the video says why nothing plays and offers the sources: the
            // player's failure would say it twice, under it. Said after the failure, it takes
            // the failure's place.
            roomSaysWhy = true
            if failure != nil { failure = nil }
        case .sourcesProgress(let id, let episode, let rows):
            if panelReleases?.id == id, panelReleases?.episode == episode {
                panelReleases?.progressed(rows, at: time.now())
            }
        case .sourcesFailed(let id, let episode, let why):
            if panelReleases?.id == id, panelReleases?.episode == episode {
                panelReleases?.failed = why.text
            }
        case .sources(let id, let episode, let candidates, let missed):
            if panelReleases?.id == id, panelReleases?.episode == episode {
                panelReleases?.candidates = candidates
            }
            guard choosingSource else { return }
            Self.note(.info, "\(candidates.count) sources for \(id) episode \(episode)")
            sourceChoices = candidates
            sourceMisses = missed
        case .playerSwitch(let playback, let state):
            guard accepts(playback) else { return }
            switched(state)
        case .playbackKept:
            // The playback staged found nothing; the one before plays on.
            starting = nil
        case .playerTimeline(let playback, let marks):
            guard accepts(playback) else { return }
            timelines[playback] = marks
        case .playerSkipMark(let playback, let view):
            guard accepts(playback) else { return }
            applySkipMark(view)
        case .playerSkipPrompt(let playback, let prompt):
            guard accepts(playback) else { return }
            applySkipPrompt(prompt, for: playback)
        case .playerSkipNotice(let playback, let notice):
            guard accepts(playback) else { return }
            say(notice.words)
        case .playerBuffered(let playback, let ranges):
            guard accepts(playback), playback == current else { return }
            buffered = ranges
        case .playerStats(let playback, let stats):
            took(stats, for: playback)
        case .clipboard(let text):
            copy(text)
            statsCopiedAt = time.now()
        case .private(let on):
            privateOn = on
            nowPlaying.update()
        case .alwaysPrivate(.show(let id), let on):
            guard staged?.id == id else { return }
            staged?.alwaysPrivate = on
            nowPlaying.update()
        default:
            break
        }
    }

    /// Whether private mode is on, as the engine last said it.
    public private(set) var privateOn = false
    /// Whether what plays is private: the mode is on, or the show is always private. Now Playing
    /// then says only "Playing in Kaeri", with no art, and no Live Activity or Handoff names it.
    public var isPrivate: Bool { privateOn || staged?.alwaysPrivate == true }

    func apply(_ op: PlayerOp, for playback: PlaybackId) {
        guard accepts(playback) else {
            Self.note(.warn, "#\(playback) refused \(Self.describe(op)): \(closedByViewer ? "the viewer closed the player" : "that playback is over")")
            sayClosed(playback)
            return
        }
        enter(playback)
        Self.note(Self.loud(op) ? .info : .debug, "#\(playback) \(Self.describe(op))\(elapsed)")
        if case .seek(let seconds, let absolute) = op {
            restartCountdown(at: absolute ? seconds : playhead + seconds)
        }
        switch HostedStep(op) {
        case .open(let fullScreen, let speed, let volume):
            open(for: playback, fullScreen: fullScreen, speed: speed, volume: volume)
        case .call(let call):
            guard backend != nil else {
                Self.note(.warn, "#\(playback) refused \(Self.describe(op)): no player is open")
                return
            }
            if case .load(let url, let options) = call {
                loads.append(Load(playback: playback))
                sources[playback] = PreviewSource(url: url, options: PreviewSource.reaching(options))
                // A roll-on's load, with the last episode's picture still up: keep it until the
                // next one's first frame (U1).
                if rollAwaitsLoad, hasPicture, !holding { holdForRoll() }
                rollAwaitsLoad = false
                hasPicture = false
                enqueue(.load(playback, url: url, options: options))
            } else {
                // The roll-on stops the last file first, which clears the picture too.
                if call == .command(["stop"]), rollAwaitsLoad, hasPicture, !holding { holdForRoll() }
                enqueue(.call(call))
            }
        case .fullScreen(let on):
            fullScreen = on ?? !fullScreen
        case .quit:
            quit()
        case .close:
            // A file that never showed a frame may be a playback that failed: the starting screen
            // stays up for the engine's verdict, which follows the close.
            close(reporting: false, awaitingVerdict: !hasPicture)
        }
    }

    func apply(_ ui: PlayerUi, for playback: PlaybackId) {
        guard accepts(playback) else {
            sayClosed(playback)
            return
        }
        enter(playback)
        let now = time.now()
        switch ui {
        case .starting(let id, let title, let episode, let episodeTitle, let coverUrl, let bannerUrl):
            if since == nil || self.playback.map({ playback > $0 }) == true { since = now }
            Self.note(.info, "#\(playback) starting episode \(episode)\(elapsed)")
            starting = StartingScreen(
                playback: playback, id: id, title: title, episode: episode, episodeTitle: episodeTitle,
                coverUrl: coverUrl, bannerUrl: bannerUrl, since: now)
            present()
        case .episode(let number, let label, let title, let show, let translation):
            episode = EpisodeOnScreen(number: number, label: label, title: title, show: show, translation: translation)
            nowPlaying.update()
        case .menus(let episodes, let sources, let translation, let upscaling, let toneMapping, let nightMode):
            menus = PlayerMenus(
                episodes: episodes, sources: sources, translation: translation, upscaling: upscaling,
                toneMapping: toneMapping, nightMode: nightMode)
        case .skip(let kind, let to):
            Self.note(.info, "#\(playback) skip \(kind) offered, to \(Int(to)) s")
            skip = SkipOffer(kind: kind, to: to, since: now)
        case .skipCleared:
            skip = nil
        case .autoSkipped(let kind, let undoTo):
            undo = UndoOffer(kind: kind, undoTo: undoTo, from: nil, since: now)
        case .upNext(let next, let auto, let endingAt, let countdown, let stillWatchingAfter):
            Self.note(.info, "#\(playback) up next: episode \(next.number), auto \(auto), from \(endingAt.map { "\(Int($0)) s" } ?? "near the end"), \(countdown) s")
            var card = UpNextCard(
                next: next, auto: auto, endingAt: endingAt, countdown: Double(countdown),
                stillWatchingAfter: Int(stillWatchingAfter))
            self.stillWatchingAfter = Int(stillWatchingAfter)
            if let before = upNext, before.next.number == next.number {
                card.cancelled = before.cancelled
                card.played = before.played
                card.restartedAt = before.restartedAt
                card.sought = before.sought
            }
            upNext = card
        case .upNextCleared:
            upNext = nil
        case .stall(let seconds):
            Self.note(.info, "#\(playback) stalled \(seconds) s\(stallWaived ? ", waived" : "")")
            if !stallWaived { stall = StallCard(seconds: seconds, since: now) }
        case .stallCleared:
            stall = nil
            stallWaived = false
        case .resumed(let position):
            resume = ResumeNote(position: position)
        case .picture(let upscaler, let hdr):
            self.upscaler = upscaler
            self.hdr = hdr
        case .thumbnails(let url):
            if url != thumbnails { preview.close() }
            thumbnails = url
        case .alert(let text, let kind, _):
            // A typed line of the party's chat is in the column already, as its own line.
            if alertFilter?(text) == true { break }
            Self.note(kind == .alert ? .warn : .info, "#\(playback) alert: \(text)")
            alert = PlayerAlert(text: text, kind: kind, since: now)
        }
    }

    /// Whether ops and interface for `playback` are still taken: not once it is over, nor any
    /// at all once the viewer has closed the player, until a playback is staged again.
    func accepts(_ playback: PlaybackId) -> Bool {
        guard !closedByViewer else { return false }
        guard let closedThrough else { return true }
        return playback > closedThrough
    }

    /// Tell the engine this player is closed for `playback`, once: what it says to a player that
    /// is gone is refused, and a playback that opened one here, as the next episode found after
    /// the viewer closed it can, ends as closed rather than waiting on it.
    private func sayClosed(_ playback: PlaybackId) {
        guard closedSaid.insert(playback).inserted else { return }
        Self.logReport(.closed, for: playback)
        send(.playerReport(playback: playback, report: .closed))
    }

    /// The engine speaks of `playback`: a newer one starts with none of the last one's cards.
    private func enter(_ playback: PlaybackId) {
        guard self.playback.map({ playback > $0 }) ?? true else { return }
        self.playback = playback
        // Nothing of the last playback's place: on a roll mpv plays the old file until the new
        // one starts, and the old episode's end would read as this one's (F56).
        resetPlace()
        stagedAhead = false
        skip = nil
        undo = nil
        skipMark = nil
        skipPrompt = nil
        upNext = nil
        stall = nil
        stallWaived = false
        resume = nil
        alert = nil
        // The engine's player starts shut for a playback of its own: open it again, waiting.
        if statsShown {
            stats = nil
            statsWaitingSince = time.now()
            control(.stats(true))
        }
        if rollPending {
            rollPending = false
            rolledOn += 1
        }
    }

    // MARK: Opening and closing

    private func present() {
        guard !isPresented else { return }
        isPresented = true
        returning = false
        clock = time.now()
        lastInput = time.now()
        startTicker()
    }

    private func open(for playback: PlaybackId, fullScreen: Bool, speed: Double?, volume: Double?) {
        if backend == nil {
            var options = captionOptions()
            if startsMuted {
                options["mute"] = "yes"
                muted = true
            }
            let backend = makeBackend?() ?? Self.mpv(shaderCache: shaderCache, options: options)
            if makeBackend == nil {
                Self.note(.info, "mpv shader cache \(shaderCache.map { $0.path(percentEncoded: false) } ?? "none")")
            }
            let layer = MpvLayer()
            // Until the view lays it out: mpv's first swapchain needs a size.
            layer.resize(to: CGSize(width: 640, height: 360), scale: 2)
            self.backend = backend
            self.layer = layer
            opened = playback
            // Opened before mpv starts, so nothing it says is missed.
            // Read off the main actor and taken in batches: a main actor held up says only the
            // newest of the playheads that came meanwhile, never one already a second old (A4).
            let inbox = MpvInbox(backend.events())
            self.inbox = inbox
            listener = Task { @MainActor [weak self] in
                for await _ in inbox.batches {
                    for event in MpvInbox.current(inbox.take()) {
                        self?.handle(event, from: backend)
                    }
                }
                self?.ended(backend)
            }
            let (stream, continuation) = AsyncStream.makeStream(of: Work.self)
            work = continuation
            let handed = HandedLayer(layer: layer)
            worker = Task { @MainActor [weak self] in
                do {
                    try await backend.begin(on: handed.layer)
                } catch {
                    Self.note(.error, "mpv did not start: \(AppLog.redacting("\(error)"))")
                    self?.failed(backend)
                    return
                }
                if let self { Self.note(.info, "mpv started\(self.elapsed)") }
                for await item in stream {
                    do {
                        switch item {
                        case .call(let call):
                            let quiet = if case .sample = call { true } else { false }
                            for report in try await backend.perform(call) { self?.report(report, quiet: quiet) }
                        case .load(let playback, let url, let options):
                            do {
                                let entry = try await backend.load(url, options: options)
                                self?.loaded(playback, as: entry)
                            } catch {
                                self?.loaded(playback, as: nil)
                                throw error
                            }
                        case .display(let display):
                            await backend.display(display)
                        case .resized:
                            await backend.resized()
                        case .mark(let mark):
                            self?.marks.removeValue(forKey: mark)?.resume()
                        case .hold(let serial):
                            let image = await backend.snapshot()
                            self?.took(image, forHold: serial)
                            // A roll-on's frame is on screen before mpv's loadfile clears the
                            // picture under it: a few frames' wait at the end of an episode.
                            if self?.rollHeld == true { try? await Task.sleep(for: .milliseconds(50)) }
                        case .subtitleHeader(let track):
                            let reports = try? await backend.perform(.restate(property: "sub-ass-extradata"))
                            var header: String?
                            if case .property(_, let json) = reports?.first {
                                header = (try? KaeriPlayer.MpvValue(json: json))?.string
                            }
                            self?.subtitlesPlaced(KaeriKit.subtitlePlacement(codec: "ass", header: header), track: track)
                        case .trackFile(let kind, let path):
                            do {
                                _ = try await backend.perform(.command([Self.addCommand(kind), path, "select"]))
                            } catch {
                                Self.note(.warn, "mpv did not load the \(kind == .audio ? "audio" : "subtitle") file: \(AppLog.redacting("\(error)"))")
                                self?.trackFileFailed(kind)
                            }
                        }
                    } catch {
                        Self.note(.warn, "mpv refused \(Self.describe(item)): \(AppLog.redacting("\(error)"))")
                        #if FIXTURES
                        if ProcessInfo.processInfo.environment["KAERI_ROOM_TRACE"] == "1" {
                            print("trace: mpv refused \(Self.describe(item)): \(error)")
                        }
                        #endif
                        // A change the viewer asked for that mpv refused says so; the periodic
                        // sampling stays quiet.
                        switch item {
                        case .call(.sample): break
                        case .call, .load: self?.commandFailed()
                        default: break
                        }
                    }
                }
            }
            self.fullScreen = fullScreen
            reportPower()
            PlaybackSession.begin()
            if startsMuted { enqueue(.call(.set(property: "mute", value: .flag(true)))) }
        }
        if let speed { enqueue(.call(.set(property: "speed", value: .double(speed)))) }
        if let volume {
            volumeAsked = nil
            enqueue(.call(.set(property: "volume", value: .double(volume))))
        }
        present()
    }

    /// The engine's Quit: the viewer stopped, so the file ended by quitting and the player closes.
    private func quit() {
        close(reporting: true)
    }

    /// Back from the player, asked from outside it (Library › Back): the Mac's player shrinks
    /// into its banner and stops. Counted, for the player's view to answer.
    public private(set) var backRequests = 0

    public func requestBack() {
        if pictureInPicture || !isPresented {
            viewerClosed()
        } else {
            backRequests += 1
        }
    }

    /// A menu asked for from outside the player, as a screenshot of it does: the last one asked
    /// for, and a count of the asks, for the player's view to answer.
    public private(set) var requestedMenu: PlayerMenu = .tracks
    public private(set) var menuRequests = 0

    public func requestMenu(_ menu: PlayerMenu) {
        requestedMenu = menu
        menuRequests += 1
    }

    /// The viewer closed the player: its close button, the swipe down, the window's close.
    ///
    /// Nothing the engine says brings it back up until it stages another playback: a playback
    /// still being found, the first or the next after Play Now or an Episodes pick, is stopped,
    /// and should its player open all the same, it is told the player closed.
    public func viewerClosed() {
        input()
        closedByViewer = true
        if failure != nil {
            // Nothing is playing: the screen only said so.
            dismiss()
            return
        }
        guard backend != nil else {
            if isPresented {
                // Nothing opened yet: stop what is being found.
                stopFinding()
                dismiss()
            }
            return
        }
        close(reporting: true)
        // The file on screen is closed; the next one staged since is still being found.
        if stagedAhead { send(.player(.stop)) }
    }

    #if os(macOS)
    /// The window the player plays in closed (its close button): the playback stops with its
    /// place saved, and mpv goes with everything it held, as nothing shows it any more. Not while
    /// the picture floats in Picture in Picture, which plays on without the window.
    private func hostWindowClosed() {
        guard inMainWindow else { return }
        Self.note(.info, "the player's window closed")
        viewerClosed()
    }

    /// The window the player plays in, as its view found it. Watched here rather than by the
    /// view, which the window closing takes down first: left playing, mpv would go on decoding
    /// and holding its picture's GPU memory with nothing on screen.
    @ObservationIgnored public weak var hostWindow: NSWindow? {
        didSet { if hostWindow !== oldValue { watchHostWindow() } }
    }
    @ObservationIgnored private var hostWindowWatch: NSObjectProtocol?
    @ObservationIgnored private var stopKeyWatch: Any?
    /// Whether ⌘W asks before it stops, as it does in a room.
    @ObservationIgnored var asksBeforeStopping: @MainActor () -> Bool = { false }

    private func watchHostWindow() {
        if let hostWindowWatch { NotificationCenter.default.removeObserver(hostWindowWatch) }
        hostWindowWatch = nil
        if let stopKeyWatch { NSEvent.removeMonitor(stopKeyWatch) }
        stopKeyWatch = nil
        guard let hostWindow else { return }
        hostWindowWatch = NotificationCenter.default.addObserver(
            forName: NSWindow.willCloseNotification, object: hostWindow, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.hostWindowClosed() }
        }
        stopKeyWatch = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            let stopped = MainActor.assumeIsolated { self?.stopKey(event, in: event.window) ?? false }
            return stopped ? nil : event
        }
    }

    /// ⌘W while the player has the window: Stop, as ⌘. is, with the controls showing or hidden.
    /// Answered before the menu bar's Close, which would close the window with the browsing
    /// under the player, and which only beeps while the close button hides with the controls.
    /// In Picture in Picture the window is the browsing's, and ⌘W closes it as anywhere else.
    func stopKey(_ event: NSEvent, in window: NSWindow?) -> Bool {
        guard inMainWindow, let window, window === hostWindow,
              event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command,
              event.charactersIgnoringModifiers?.lowercased() == "w"
        else { return false }
        // In a room ⌘W asks first: Leave, Keep the room or Cancel, over the player.
        if asksBeforeStopping() { return true }
        Self.note(.info, "⌘W stops the player")
        viewerClosed()
        return true
    }
    #endif

    /// Stop what the engine is finding for this player.
    private func stopFinding() {
        startCommand(.stop)
    }

    /// A command for the start under way: aimed at the playback on screen, unless one has been
    /// staged since that has said nothing yet. Aimed at the one before, the engine would let it
    /// go, so it goes to whatever plays, which is the one staged last.
    private func startCommand(_ command: PlayerCommand) {
        if stagedAhead || playback == nil {
            send(.player(command))
        } else {
            control(command)
        }
    }

    /// Close mpv and the player. `reporting`: say the file ended by quitting, and that the
    /// player closed, first.
    private func close(reporting: Bool, awaitingVerdict: Bool = false) {
        Self.note(.info, reporting ? "closing: the file ended by quitting" : "closing: the playback is over")
        if reporting {
            report(.ended(reason: .quit))
            report(.closed)
        }
        teardown(awaitingVerdict: awaitingVerdict)
    }

    /// mpv went away by itself.
    private func ended(_ backend: any PlayerBackend) {
        guard backend === self.backend else { return }
        Self.note(.warn, "mpv went away by itself")
        report(.closed)
        teardown()
    }

    /// mpv would not start: the player is gone before it was there.
    private func failed(_ backend: any PlayerBackend) {
        guard backend === self.backend else { return }
        let episode = startingEpisode
        let id = staged?.id
        report(.closed)
        teardown()
        // Say it where the viewer is looking, with the failure card, rather than flash and close.
        if let episode {
            isPresented = true
            failure = PlaybackFailure(id: id, episode: episode, view: StartFailureView())
        }
    }

    private func teardown(awaitingVerdict: Bool = false) {
        listener?.cancel()
        worker?.cancel()
        work?.finish()
        listener = nil
        inbox = nil
        worker = nil
        work = nil
        // What was still queued never reaches mpv now: nobody waits for it.
        for mark in marks.values { mark.resume() }
        marks = [:]
        if let backend { shutDown(backend) }
        backend = nil
        toldDisplay = nil
        preview.close()
        closedThrough = [playback, current, opened, loads.last?.playback].compactMap { $0 }.max()
        opened = nil
        current = nil
        loads = []
        startedEarly = nil
        sources = [:]
        timelines = [:]
        thumbnails = nil
        volumeAsked = nil
        guard awaitingVerdict, isPresented else {
            dismiss()
            return
        }
        // mpv is gone; the screen waits a moment for how the playback ended.
        layer = nil
        verdictPending = true
        Task { @MainActor [weak self, time] in
            try? await time.sleep(PlayerTiming.verdictWait)
            guard let self, self.verdictPending else { return }
            self.verdictPending = false
            self.dismiss()
        }
    }

    /// The player comes down, with everything it showed.
    private func dismiss() {
        isPresented = false
        failure = nil
        choosingSource = false
        sourceChoices = nil
        verdictPending = false
        layer = nil
        fullScreen = false
        pictureInPicture = false
        // The next playback's mpv starts with its video on.
        videoOff = false
        subtitleTween?.cancel()
        controlsLift = 0
        controlsShare = 0
        subtitleFrame = nil
        subtitlePlacement = .unknown
        staged = nil
        starting = nil
        walk = nil
        panelEpisodeChanged()
        playingSource = nil
        releaseHold(fade: false)
        rollAwaitsLoad = false
        holdRelease?.cancel()
        rollOnAt = nil
        rollOnShowsAt = nil
        rollOnTimer?.cancel()
        startingQuiet = false
        startingHeld = false
        episode = nil
        menus = nil
        skip = nil
        undo = nil
        skipMark = nil
        skipPrompt = nil
        skipTimesOpen = false
        upNext = nil
        stall = nil
        resume = nil
        alert = nil
        stillWatching = false
        // The panel's figures go with the player; whether it is up stays for the next one.
        stats = nil
        statsWaitingSince = nil
        statsCopiedAt = nil
        resetFile()
        ticker?.cancel()
        ticker = nil
        holds = []
        scrubbing = nil
        hovering = nil
        nowPlaying.clear()
        awake.update(playing: false)
        PlaybackSession.end()
    }

    private func resetFile() {
        discussionWatch = PlayerDiscussion()
        resetPlace()
        paused = false
        tracks = []
        audioTrack = nil
        subtitleTrack = nil
        bufferingSince = nil
        hasPicture = false
    }

    /// Where the file is, and how long: none yet.
    private func resetPlace() {
        // A switch loads the episode again where it was: the seek line stays there meanwhile.
        position = holding ? holdAt ?? 0 : 0
        playhead = position
        if !holding { duration = nil }
        chapters = []
        buffered = []
    }

    /// mpv's reports of where its file is and how long it runs.
    private static let placeReports: Set<String> = ["time-pos", "duration", "chapter-list", "seeking"]

    // MARK: mpv's events

    private func handle(_ event: MpvEvent, from backend: any PlayerBackend) {
        guard backend === self.backend else { return }
        // Every line from info up goes to the player log, which keeps them by playback.
        if case .log(let line) = event { AppLog.mpv(level: line.level, module: line.prefix, line.text) }
        switch event {
        case .startFile(let entry):
            mpvSaid = []
            started(entry)
            Self.note(.info, "#\(current.map(String.init) ?? "?") mpv started the file\(elapsed)")
            // Another file: its previews are another file's too.
            preview.close()
            let keepPause = paused
            // A later file of the play that showed a picture (a switch, a failover, the way back
            // from a failed switch): any starting screen it shows counts from now, with nothing
            // of the first file's peers or clock.
            if walk?.pictured == true { anotherFile() }
            resetFile()
            paused = keepPause
        case .playbackRestart:
            if !hasPicture {
                // A file that shows a picture is the one playing: the next is another's.
                nextFile = nil
                firstFrame()
            }
        case .fileLoaded:
            Self.note(.info, "#\(current.map(String.init) ?? "?") file loaded\(elapsed)")
            if !hasPicture, walk != nil {
                walk?.loaded(at: time.now())
                holdLine()
            }
        case .endFile(let end):
            Self.note(end.reason == "error" ? .warn : .info,
                "#\(current.map(String.init) ?? "?") file ended: \(end.reason)\(end.error.map { ", \(AppLog.redacting($0))" } ?? "")")
        case .log(let line) where ["fatal", "error", "warn"].contains(line.level):
            // mpv's warnings and errors, each said once a file: a stream can repeat one per segment.
            let text = Self.said(line)
            if mpvSaid.insert(text).inserted {
                Self.note(line.level == "warn" ? .info : .warn, "mpv \(line.level) \(text)")
            }
        case .property(let name, let value):
            update(name, value)
        default:
            break
        }
        if let report = PlayerReport(event) { self.report(report) }
    }

    /// mpv took `playback`'s load as playlist `entry`, or refused it (`nil`), when it will never
    /// start.
    private func loaded(_ playback: PlaybackId, as entry: Int64?) {
        // Gone when the player closed while it was on its way.
        guard let at = loads.firstIndex(where: { $0.playback == playback && $0.entry == nil }) else { return }
        guard let entry else {
            loads.remove(at: at)
            return
        }
        loads[at].entry = entry
        if startedEarly == entry { started(entry) }
    }

    /// mpv's `start-file` for playlist `entry`. Every load replaces the playlist, and mpv starts
    /// only the newest of the loads it has taken by the time it gets to the next file: the ones
    /// before the file that starts never will, so their playbacks are passed over.
    private func started(_ entry: Int64) {
        guard let at = loads.firstIndex(where: { $0.entry == entry }) else {
            // Its `loadfile` has not answered yet, and is matched when it does. A file stopped
            // as the player closed is matched by nothing.
            startedEarly = entry
            return
        }
        current = loads[at].playback
        loads.removeSubrange(...at)
        startedEarly = nil
    }

    /// The file's first picture is up: the starting screen fades from it.
    private func firstFrame() {
        hasPicture = true
        // The next episode's first frame is up under the last one's: the held frame fades away
        // over it.
        if rollHeld { releaseHold(fade: true) }
        walk?.sawPicture()
        let size = layer.map { "\(Int($0.drawableSize.width))×\(Int($0.drawableSize.height))" } ?? "no layer"
        Self.note(.info, "#\(current.map(String.init) ?? "?") first frame, drawn at \(size)\(elapsed)")
        if let starting, current.map({ $0 >= starting.playback }) ?? true {
            self.starting = nil
        }
        rollOnPictured(at: time.now())
        if stillWatchingAfter > 0, rolledOn >= stillWatchingAfter, !stillWatching {
            stillWatching = true
            if !paused { control(.togglePause) }
        }
        nowPlaying.update()
    }

    private func update(_ name: String, _ value: KaeriPlayer.MpvValue) {
        // The file still playing is an earlier playback's, before the next one's starts on a
        // roll: its place is not this playback's.
        if Self.placeReports.contains(name), let current, let playback, current < playback { return }
        switch name {
        case "time-pos":
            guard let time = value.double else { return }
            playhead = time
            if scrubbing == nil, abs(time - position) >= 0.25 || time < position { position = time }
            if !discussionWatch.reached { discussionWatch.see(position: time, duration: duration) }
            played()
        case "duration":
            duration = value.double
            nowPlaying.update()
        case "pause":
            paused = value.bool ?? paused
            awake.update(playing: !paused)
            nowPlaying.update()
        case "speed":
            guard let now = value.double else { break }
            rate = now
            let asked = speedAsked.map { abs($0 - now) < 0.001 } ?? false
            if asked || !inRoom || !Self.roomNudges.contains(where: { abs($0 - now) < 0.001 }) {
                speed = now
                speedAsked = nil
            }
            nowPlaying.update()
        case "volume":
            volume = value.double ?? volume
            // Reached, or mpv settled somewhere else: a step it clamped or never had.
            if let asked = volumeAsked,
                abs(asked.volume - volume) < 0.01 || asked.at.duration(to: time.now()) >= .seconds(1)
            {
                volumeAsked = nil
            }
        case "chapter-list":
            chapters = value.array.map { Chapter(title: $0["title"].string ?? "", time: $0["time"].double ?? 0) }
        case "track-list":
            tracks = value.array.compactMap(Track.init(mpv:))
            Self.note(.debug, "tracks: \(audioTracks.count) audio, \(subtitleTracks.count) subtitles")
        case "video-params":
            if let aspect = value["aspect"].double, aspect > 0 {
                videoAspect = aspect
            } else if let w = value["dw"].int ?? value["w"].int, let h = value["dh"].int ?? value["h"].int, w > 0, h > 0 {
                videoAspect = Double(w) / Double(h)
            }
            if value["w"].int != nil {
                Self.note(.info, "video \(value["w"].int ?? 0)×\(value["h"].int ?? 0) \(value["pixelformat"].string ?? "")")
            }
        case "osd-dimensions":
            let frame = SubtitleFrame(
                width: value["w"].double ?? 0, height: value["h"].double ?? 0,
                top: value["mt"].double ?? 0, bottom: value["mb"].double ?? 0,
                left: value["ml"].double ?? 0, right: value["mr"].double ?? 0)
            let known = frame.width > 0 && frame.height > 0 ? frame : nil
            if known != subtitleFrame {
                subtitleFrame = known
                relift()
            }
        case "current-tracks/sub":
            subtitleTrackChanges += 1
            let codec = value["codec"].string
            if codec == "ass" {
                // Where an ASS track's lines rest is in its header, read off the main thread.
                enqueue(.subtitleHeader(track: subtitleTrackChanges))
            } else {
                subtitlesPlaced(KaeriKit.subtitlePlacement(codec: codec, header: nil), track: subtitleTrackChanges)
            }
        case "aid":
            audioTrack = value.int
        case "sid":
            subtitleTrack = value.int
        case "paused-for-cache":
            let waiting = value.bool ?? false
            if waiting, bufferingSince == nil { Self.note(.info, "buffering at \(Int(playhead)) s") }
            if !waiting, let since = bufferingSince { Self.note(.info, "buffered after \(AppLog.ms(since: since)) ms") }
            bufferingSince = waiting ? (bufferingSince ?? time.now()) : nil
        case "seeking":
            if value.bool == false {
                position = playhead
                nowPlaying.update()
            }
        default:
            break
        }
    }

    /// The playhead moved: the cards that run on playback time. Not Up Next's countdown while
    /// the viewer scrubs, whose keyframe seeks move the playhead under the finger.
    private func played() {
        if scrubbing == nil, var card = upNext, !card.played,
            let left = card.remaining(at: playhead, duration: duration), left <= 0
        {
            card.played = true
            upNext = card
            // Asked for by someone there when they sought into the ending: not one in a row
            // with nobody watching.
            rollPending = !card.sought
            rolledOn(at: time.now())
            control(.playNext)
        }
        if var note = undo {
            if let from = note.from {
                if playhead - from >= PlayerTiming.undoPlayback || playhead < from - 1 { undo = nil }
            } else {
                note.from = playhead
                undo = note
            }
        }
        if let note = resume, playhead >= note.position + PlayerTiming.resumePlayback || playhead < note.position - 1 {
            resume = nil
        }
    }

    /// A seek, the viewer's or the engine's, to `target`: an Up Next countdown it lands in or past
    /// runs again from its full length there, rather than playing the next episode at once.
    private func restartCountdown(at target: Double) {
        guard var card = upNext, !card.played, let start = card.showsAt(duration: duration) else { return }
        card.restartedAt = target >= start ? target : nil
        upNext = card
    }

    /// The viewer sought: Up Next, if it is up, plays next for someone who is there.
    private func sought() {
        guard var card = upNext, !card.played else { return }
        card.sought = true
        upNext = card
    }

    // MARK: Commands

    /// Steer the playback the player shows, and only it (`Command::Control`): a Play Now or an
    /// Undo sent as an episode rolls on cannot reach the next one. Before the engine has named
    /// one, whatever plays.
    func control(_ command: PlayerCommand) {
        if let playback {
            send(.control(playback: playback, command: command))
        } else {
            send(.player(command))
        }
    }

    // MARK: Reports

    /// Tell the engine, for the playback whose file mpv has.
    /// A `quiet` one, stats for nerds' figures each second, is not logged.
    private func report(_ report: PlayerReport, quiet: Bool = false) {
        guard let target = current ?? opened else {
            Self.note(.debug, "no playback to report \(report) for")
            return
        }
        if report == .closed { closedSaid.insert(target) }
        if !quiet { Self.logReport(report, for: target) }
        send(.playerReport(playback: target, report: report))
    }

    private func reportPower() {
        let power = PowerState.now()
        Self.note(.info, "power: \(power.onBattery ? "battery" : "mains")\(power.lowPower ? ", low power mode" : "")")
        report(.power(onBattery: power.onBattery, lowPower: power.lowPower))
    }

    /// The device's power changed: on battery or off, low power mode.
    public func powerChanged() {
        guard backend != nil else { return }
        reportPower()
        if lowPower() { preview.close() }
    }

    // MARK: The surface

    /// The screen last told to mpv and the engine, for this mpv.
    private var toldDisplay: DisplayInfo?

    /// The screen the surface is on, when it differs from the one last told.
    public func surfaceDisplay(_ display: DisplayInfo) {
        guard backend != nil, display.differs(from: toldDisplay) else { return }
        toldDisplay = display
        let size = layer.map { "\(Int($0.drawableSize.width))×\(Int($0.drawableSize.height))" } ?? "none"
        Self.note(.info, "display \(display.width)×\(display.height) at \(display.scale)×, \(Int(display.refreshRate)) Hz, EDR \(display.edrPotential); surface \(size)")
        enqueue(.display(display))
        report(PlayerReport(display))
    }

    public func surfaceResized() {
        enqueue(.resized)
    }

    /// What the window shows now, as mpv renders it, or nil without an mpv.
    func snapshot() async -> CGImage? {
        await backend?.snapshot()
    }

    private func enqueue(_ item: Work) {
        work?.yield(item)
    }

    /// Wait until mpv has had everything queued for it so far, or until there is no mpv to have
    /// it. What the tests wait on rather than a clock: the queue takes a turn on the main actor
    /// after each call, so a busy main actor can hold it up for seconds, but once the mark is
    /// reached every call before it has gone to mpv.
    func handedOver() async {
        guard let work else { return }
        lastMark += 1
        let mark = lastMark
        await withCheckedContinuation { continuation in
            marks[mark] = continuation
            if case .terminated = work.yield(.mark(mark)) {
                marks.removeValue(forKey: mark)?.resume()
            }
        }
    }

    /// mpv shuts down off the main thread, kept in `ending` for `finished()` only until it has.
    private func shutDown(_ backend: any PlayerBackend) {
        let task = Task.detached { await backend.end() }
        ending.append(task)
        Task { @MainActor [weak self] in
            await task.value
            self?.ending.removeAll { $0 == task }
        }
    }

    /// The mpvs still shutting down, for a test.
    var shuttingDown: Int { ending.count + preview.shuttingDown }

    /// Wait until every mpv this player closed, the preview's too, has shut down: before a
    /// process that played exits, so no mpv thread outlives it.
    public func finished() async {
        let tasks = ending
        ending = []
        for task in tasks { await task.value }
        await preview.finished()
    }

    // MARK: The log

    /// "+412 ms" since the playback was staged, for the log's timings.
    private var elapsed: String {
        since.map { ", +\(AppLog.ms(since: $0)) ms" } ?? ""
    }

    nonisolated static func note(_ level: Level, _ message: String) {
        switch level {
        case .error: AppLog.error("player", message)
        case .warn: AppLog.warn("player", message)
        case .info: AppLog.info("player", message)
        case .debug: AppLog.debug("player", message)
        }
    }

    enum Level { case error, warn, info, debug }

    /// One of mpv's lines as the log says it: its addresses as `AppLog.address` says them, scheme
    /// and host, since a stream's carries its signed token in the path or the query.
    nonisolated static func said(_ line: MpvLogLine) -> String {
        "\(line.prefix): \(AppLog.redacting(line.text))"
    }

    /// What the log says of a report back to the engine: each one but the playhead's and the
    /// other properties that change every frame, values cut short.
    private static func logReport(_ report: PlayerReport, for playback: PlaybackId) {
        switch report {
        case .property(let name, let json):
            guard !["time-pos", "frame-drop-count", "seeking", "paused-for-cache", "demuxer-cache-state"].contains(name) else { return }
            let value = json.count > 120 ? json.prefix(120) + "…" : Substring(json)
            note(.info, "#\(playback) report \(name) = \(value)")
        case .display, .power:
            note(.debug, "#\(playback) report \(report)")
        default:
            note(.info, "#\(playback) report \(report)")
        }
    }

    /// The ops worth a line at info: the ones that change what plays.
    static func loud(_ op: PlayerOp) -> Bool {
        switch op {
        case .open, .load, .stop, .quit, .close, .shaders: true
        default: false
        }
    }

    /// An op as the log says it: names, never header values, paths or queries.
    static func describe(_ op: PlayerOp) -> String {
        switch op {
        case .open(let fullscreen, let speed, let volume):
            "open\(fullscreen ? " full screen" : "")\(speed.map { ", speed \($0)" } ?? "")\(volume.map { ", volume \(Int($0))" } ?? "")"
        case .load(let url, let options):
            "load \(AppLog.address(url)) with \(options.map(\.name).sorted().joined(separator: ", "))"
        case .addSubtitle(_, _, let language): "add a subtitle track (\(language ?? "no language"))"
        case .set(let property, _): "set \(property)"
        case .cycle(let property): "cycle \(property)"
        case .toggleFullscreen: "toggle full screen"
        case .add(let property, let delta): "add \(delta) to \(property)"
        case .seek(let seconds, let absolute): absolute ? "seek to \(Int(seconds)) s" : "seek by \(Int(seconds)) s"
        case .shaders(let paths): paths.isEmpty ? "shaders off" : "shaders: \(paths.map { ($0 as NSString).lastPathComponent }.joined(separator: ", "))"
        case .audioFilter(let add, _): add ? "add an audio filter" : "remove an audio filter"
        case .restateChapters: "restate the chapters"
        case .sample(let properties): "read \(properties.count) properties for the stats"
        case .stop: "stop"
        case .quit: "quit"
        case .close: "close"
        }
    }

    private static func describe(_ item: Work) -> String {
        switch item {
        case .load(_, let url, _): "load \(AppLog.address(url))"
        case .call(.addSubtitle): "add a subtitle track"
        case .call(.set(let property, _)): "set \(property)"
        case .call(let call): "\(call)".prefix(80).description
        case .display: "the display"
        case .resized: "a resize"
        case .mark: "a mark"
        case .trackFile(let kind, _): kind == .audio ? "an audio file" : "a subtitle file"
        case .hold: "the picture to hold"
        case .subtitleHeader: "the subtitle header"
        }
    }

    // MARK: The clock

    private func startTicker() {
        ticker?.cancel()
        ticker = Task { @MainActor [weak self, time] in
            while !Task.isCancelled {
                try? await time.sleep(.milliseconds(250))
                self?.tick()
            }
        }
    }

    /// The ticker's look at the clock, which a test that moves its clock takes at once.
    func tick() {
        let now = time.now()
        clock = now
        if let note = undo, now - note.since >= PlayerTiming.undoPaused { undo = nil }
        expireSkipPrompt(at: now)
        if let alert, now - alert.since >= PlayerTiming.alertStays { self.alert = nil }
        if let copied = statsCopiedAt, now - copied >= PlayerTiming.statsCopied { statsCopiedAt = nil }
    }

    // MARK: What the screens read

    /// Whether the controls are up: after input, while paused, while something holds them.
    public var controlsVisible: Bool {
        pinnedControls || paused || !holds.isEmpty || clock - lastInput < Self.controlsHide
    }

    /// The starting screen's line: "Starting episode 7", and after a while "Finding a source · 4 s".
    public var startingLine: String? { startingLine(note: nil) }

    /// The same, with the engine's note on the job that starts the episode in place of "Finding
    /// a source" when it has one: what the wait is on.
    public func startingLine(note: String?) -> String? {
        guard let starting else {
            return holdsCurtain ? staged.map { L.playerStartingText(episode: $0.episode) } : nil
        }
        return starting.line(at: clock, note: note)
    }

    /// The note on the job starting `episode`, the newest such, from the store's jobs: the engine
    /// calls a play's job "starting ep 7".
    public static func startingNote(in jobs: [Job], episode: String) -> String? {
        jobs.last { $0.activity == "starting ep \(episode)" }?.note
    }

    /// The tests' buffering, as though mpv had waited on its cache this long.
    func bufferingForTests(_ waited: Duration) {
        bufferingSince = time.now() - waited
        clock = time.now()
    }

    #if FIXTURES
    /// The shots' buffering: as though mpv had waited on its cache for two seconds.
    func bufferForShot() {
        bufferingSince = time.now() - .seconds(2)
    }
    #endif

    /// Buffering mid-episode long enough to show the amber line along the picture's top. Not
    /// while stats for nerds shows a file's rows: its Buffer row says it, the one amber mark.
    public var showsBufferingLine: Bool {
        if statsPanel != nil, statsWaitingSince == nil { return false }
        // A roll-on's next episode is slow to come: the line shows over the held frame.
        if rollHeld { return PlayerTiming.showsBufferingLine(since: rollHeldSince, at: clock, starting: false) }
        return PlayerTiming.showsBufferingLine(since: bufferingSince, at: clock, starting: starting != nil)
    }

    /// The skip button has been up long enough to dim.
    public var skipDimmed: Bool {
        guard let skip else { return false }
        return clock - skip.since >= PlayerTiming.skipDims
    }

    /// Up Next is on screen: from the ending, unless cancelled.
    public var upNextShown: Bool {
        guard let card = upNext, !card.cancelled, let at = card.showsAt(duration: duration) else { return false }
        return position >= at
    }

    /// "Plays in 8 s", while the countdown runs, and how far it has run, 0 to 1.
    public var countdown: (seconds: Int, progress: Double)? {
        guard upNextShown, let left = upNext?.remaining(at: position, duration: duration) else { return nil }
        let progress = 1 - left / max(upNext?.countdown ?? PlayerTiming.upNextCountdown, 1)
        return (Int(left.rounded(.up)), min(1, max(0, progress)))
    }

    /// The one card in the corner: the stall prompt, then Undo, then Up Next, then Skip.
    public enum Corner: Equatable { case stall, prompt, undo, upNext, skip }
    public var corner: Corner? {
        if stall != nil { return .stall }
        if let prompt = skipPrompt, prompt.prompt.isCard { return .prompt }
        if undo != nil { return .undo }
        if upNextShown { return .upNext }
        if skip != nil, !(roomDrawsSkip && roomSkip != nil) { return .skip }
        return nil
    }

    /// The seek line's stretches: the engine's openings and endings for the file playing, or
    /// the file's chapters until it has said.
    public var segments: [SeekSegment] {
        if let marks = current.flatMap({ timelines[$0] }) {
            return seekSegments(marks: marks, duration: duration)
        }
        return seekSegments(chapters: chapters, duration: duration)
    }

    /// What the seek preview opens: the `Thumbnails` address, or the stream playing.
    public var previewSource: PreviewSource? {
        let stream = current.flatMap { sources[$0] }
        if let thumbnails { return PreviewSource(url: thumbnails, options: stream?.options ?? [:]) }
        return stream
    }

    /// Whether scrubbing shows frames: not in Low Power Mode.
    public var previewsOn: Bool { !lowPower() }

    /// The chapter at `seconds`, by its name.
    public func chapter(at seconds: Double) -> String? {
        chapters.sorted { $0.time < $1.time }.last { $0.time <= seconds }.map(\.title).flatMap { $0.isEmpty ? nil : $0 }
    }

    public var audioTracks: [Track] { tracks.filter { $0.kind == .audio } }
    public var subtitleTracks: [Track] { tracks.filter { $0.kind == .sub } }

    /// The header's lines: the show, and the episode.
    public var showTitle: String { episode?.show ?? staged?.title ?? starting?.title ?? "" }
    public var episodeLine: String {
        if let episode { return episode.line }
        let number = staged?.episode ?? starting?.episode ?? ""
        let title = staged?.episodeTitle ?? starting?.episodeTitle
        return title.map { L.episodeTitledText(number: number, title: $0) } ?? L.episodeNumberString(number: number)
    }

    // MARK: When it could not play

    /// The episode starting, as the starting screen names it.
    public var startingEpisode: String? { starting?.episode ?? staged?.episode ?? failure?.episode }

    /// Ask the engine for the episode's releases, to pick one: from "Couldn't play episode 7",
    /// or from a start that has shown nothing for 20 s.
    public func chooseSource() {
        input()
        guard let id = staged?.id ?? failure?.id, let episode = startingEpisode else { return }
        choosingSource = true
        sourceChoices = nil
        send(.loadSources(id: id, episode: episode))
    }

    /// Play `candidate` instead: the engine stages it as a playback of its own.
    public func play(_ candidate: SourceCandidate) {
        input()
        guard let id = staged?.id ?? failure?.id, let episode = startingEpisode else { return }
        Self.note(.info, "playing episode \(episode) from the source picked, \(candidate.providerId)")
        choosingSource = false
        sourceChoices = nil
        failure = nil
        walk = nil
        send(.playSource(id: id, episode: episode, providerId: candidate.providerId, sourceId: candidate.id))
    }

    /// Skip the source (or stream) being tried: the walk moves on to the next.
    public func skipSource() {
        input()
        startCommand(.skipSource)
    }

    /// Begin the episode at 0 in place of where it was left. The sources are not asked again;
    /// the line that said where it resumes says so.
    public func playFromBeginning() {
        input()
        guard walk?.fromBeginning == false else { return }
        walk?.fromBeginning = true
        startCommand(.playFromBeginning)
    }

    /// Start the episode again, asking the same sources.
    public func tryAgain() {
        input()
        guard let id = staged?.id ?? failure?.id, let episode = startingEpisode else { return }
        failure = nil
        walk = nil
        send(.play(id: id, episode: episode, fromStart: false))
    }

    /// Play the episode in `translation`: the player's own choice once it has opened, else the
    /// session's translation set and the play asked again, behind the same screen.
    public func startWith(_ translation: KaeriKit.Translation) {
        input()
        guard let id = staged?.id, let episode = startingEpisode else { return }
        if backend != nil {
            control(.choose(.translation(translation)))
        } else {
            // For this play only: Settings and every other title keep theirs.
            send(.play(id: id, episode: episode, fromStart: false, translation: translation))
        }
        walk?.choseTranslation(translation)
    }

    // MARK: Rolling on

    /// A roll-on began: the end of Up next's countdown or Play now, or the engine's own at the end.
    private func rolledOn(at now: ContinuousClock.Instant) {
        rollAwaitsLoad = true
        if let at = rollOnAt, now - at < PlayerTiming.rollOnLapses { return }
        rollOnAt = now
    }

    /// A playback was staged: after a roll-on the starting screen waits out the quiet from the
    /// roll-on, and any other start shows it at once.
    private func stagedRollOn(at now: ContinuousClock.Instant) {
        rollOnTimer?.cancel()
        startingHeld = false
        defer { rollOnAt = nil }
        guard let at = rollOnAt, now - at < PlayerTiming.rollOnLapses else {
            rollOnShowsAt = nil
            startingQuiet = false
            return
        }
        let showsAt = max(at + PlayerTiming.rollOnQuiet, now)
        rollOnShowsAt = showsAt
        startingQuiet = showsAt > now
        guard startingQuiet else { return }
        rollOnTimer = Task { @MainActor [weak self, time] in
            let wait = showsAt - time.now()
            if wait > .zero { try? await time.sleep(wait) }
            guard !Task.isCancelled, let self else { return }
            self.startingQuiet = false
        }
    }

    /// The rolled-on episode's first frame. Inside the quiet the ground goes straight to the
    /// picture; once the starting screen has shown it stays up its 0.6 s.
    private func rollOnPictured(at now: ContinuousClock.Instant) {
        guard let showsAt = rollOnShowsAt else { return }
        rollOnShowsAt = nil
        rollOnTimer?.cancel()
        if startingQuiet {
            // It stays quiet while the ground fades to the picture, then a later start, such as
            // a change of source, shows its starting screen at once again.
            rollOnTimer = Task { @MainActor [weak self, time] in
                try? await time.sleep(PlayerTiming.rollOnPictureFades)
                guard !Task.isCancelled, let self else { return }
                self.startingQuiet = false
            }
            return
        }
        let until = showsAt + PlayerTiming.rollOnScreenHolds
        guard until > now else { return }
        startingHeld = true
        rollOnTimer = Task { @MainActor [weak self, time] in
            let wait = until - time.now()
            if wait > .zero { try? await time.sleep(wait) }
            guard !Task.isCancelled, let self else { return }
            self.startingHeld = false
        }
    }

    /// Give the step line its turn once its hold is over.
    private func holdLine() {
        holdRelease?.cancel()
        guard let at = walk?.releaseAt else { return }
        holdRelease = Task { @MainActor [weak self, time] in
            let wait = at - time.now()
            if wait > .zero { try? await time.sleep(wait) }
            guard !Task.isCancelled, let self else { return }
            self.walk?.release(at: time.now())
            self.clock = time.now()
            self.holdLine()
        }
    }

    /// Done with the sources: back to what the screen showed.
    public func cancelChoosingSource() {
        choosingSource = false
        sourceChoices = nil
    }

    // MARK: The viewer's actions

    /// A tap, pointer movement or key: the controls come up.
    public func poke() {
        lastInput = time.now()
        clock = lastInput
    }

    // MARK: Stats for nerds

    /// I, or the menus' Stats for nerds: the panel up or away.
    public func toggleStats() {
        showStats(!statsShown)
    }

    public func showStats(_ shown: Bool) {
        guard shown != statsShown else { return }
        statsShown = shown
        stats = nil
        statsCopiedAt = nil
        statsWaitingSince = shown ? time.now() : nil
        Self.note(.info, "stats for nerds \(shown ? "up" : "away")")
        guard isPresented else { return }
        control(.stats(shown))
    }

    /// Copy stats: the engine words the lines, and they come back as `Clipboard`.
    public func copyStats() {
        guard statsShown, isPresented else { return }
        control(.copyStats(about: statsAbout()))
    }

    /// What the panel shows now, as its states have it (player-stats.md, States): nothing for
    /// a moment before the file opens, then the rows with dashes, then the waiting line too.
    public var statsPanel: StatsPanelState? {
        guard statsShown, isPresented else { return nil }
        let rows = stats?.rows ?? []
        guard let since = statsWaitingSince else {
            return rows.isEmpty ? nil : StatsPanelState(rows: rows, waitingLine: false)
        }
        let waited = clock - since
        guard waited >= PlayerTiming.statsDashes else { return nil }
        // The engine's dashes when it has said them, which know a file on the device has no
        // Network row; the fixture's before it has.
        let dashes = rows.isEmpty ? playerStatsFixture(state: .waiting).rows : rows
        return StatsPanelState(rows: dashes, waitingLine: waited >= PlayerTiming.statsWaitingLine)
    }

    /// The engine's stats for `playback`: the rows while the panel is up, or the summary alone
    /// as it shuts, which the Mac does not show.
    private func took(_ stats: PlayerStats, for playback: PlaybackId) {
        guard accepts(playback), playback >= (self.playback ?? playback) else { return }
        guard statsShown, !stats.rows.isEmpty else { return }
        self.stats = stats
        if !stats.waiting {
            statsWaitingSince = nil
        } else if statsWaitingSince == nil {
            // A new file, before it opens: the dashes again, after a moment.
            statsWaitingSince = time.now()
        }
    }

    #if FIXTURES
    /// Stats for nerds as a screenshot shows them: the fixture's rows, held, with the engine
    /// never asked; `waited` before the file opened puts up the dashes and the waiting line.
    func stageStats(_ stats: PlayerStats, waited: Duration? = nil, copied: Bool = false) {
        statsShown = true
        self.stats = stats
        statsWaitingSince = waited.map { time.now() - $0 }
        statsCopiedAt = copied ? time.now() + .seconds(60) : nil
        clock = time.now()
    }
    #endif

    /// The system's clipboard.
    public static func pasteboard(_ text: String) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #else
        UIPasteboard.general.string = text
        #endif
    }

    /// Something the viewer did: no longer nobody there.
    func input() {
        poke()
        rolledOn = 0
    }

    /// A tap on the video while the controls are up: they go now.
    public func hideControls() {
        lastInput = time.now() - .seconds(60)
        clock = time.now()
    }

    public func hold(_ reason: String, _ on: Bool) {
        if on { holds.insert(reason) } else { holds.remove(reason) }
        poke()
    }

    // MARK: The episode's discussion

    /// The discussion of the episode on screen, once it has been far enough on (85%, where it
    /// counts as watched) and discussions are on; with the comments the engine counted, when it has.
    public var discussionOffer: (key: DiscussionKey, count: UInt32?)? {
        guard let host = discussionHost, host.enabled(), discussionWatch.reached, let id = staged?.id,
              let number = PlayerDiscussion.episode(episode?.number ?? staged?.episode)
        else { return nil }
        let key = DiscussionKey(media: id, episode: number)
        return (key, host.count(key))
    }

    /// Open the discussion beside the video: the video pauses, and closing it does not resume.
    public func openDiscussion() {
        guard let offer = discussionOffer else { return }
        pause()
        discussionHost?.open(offer.key)
    }

    public func togglePause() {
        input()
        control(.togglePause)
    }

    /// Pause the playing session, if it plays: another device took the episode over. Nothing
    /// while paused already, where a toggle would play it.
    public func pause() {
        guard isPresented, !paused else { return }
        control(.togglePause)
    }

    public func seek(by seconds: Double) {
        input()
        sought()
        control(.seek(seconds))
    }

    public func seek(to seconds: Double) {
        input()
        sought()
        control(.seekTo(seconds))
    }

    /// The finger or pointer on the seek line: keyframe seeks while it moves, an exact one on
    /// release.
    public func scrub(to seconds: Double, pace: Double = 1) {
        if scrubbing == nil { hold("scrub", true) }
        scrubbing = seconds
        scrubPace = pace
        position = seconds
        if !lowPower(), let source = previewSource { preview.show(seconds, of: source) }
        // In a room the playback stays put until the finger lifts: the engine takes every seek
        // the player makes for the viewer's, so each one would move the room (F44). The preview
        // shows the frames meanwhile.
        if inRoom { return }
        // A keyframe seek each half second of movement: mpv drops the ones it cannot keep up with
        // anyway, and the line follows the finger meanwhile.
        if let sent = scrubSent, abs(sent - seconds) < 0.5 { return }
        scrubSent = seconds
        enqueue(.call(.seek(seconds: seconds, mode: .keyframe)))
    }

    /// The pointer over the seek line at `seconds`, or off it: the time, the chapter and the
    /// frame there show above it, as the terminal's thumbnails do. The preview opens on the first
    /// hover of a file.
    public func hover(at seconds: Double?) {
        hovering = seconds
        guard let seconds else { return }
        if !lowPower(), let source = previewSource { preview.show(seconds, of: source) }
    }

    public func endScrub() {
        guard let seconds = scrubbing else { return }
        scrubbing = nil
        scrubSent = nil
        scrubPace = 1
        hold("scrub", false)
        seek(to: seconds)
    }

    /// Play at `target` times normal speed: set outright, whatever the speed is now, as the
    /// speed menus and keys pick it. Not a factor of the speed this side last heard, which could
    /// be the episode before's.
    public func setSpeed(_ target: Double) {
        input()
        guard target > 0 else { return }
        speedAsked = target
        control(.speedTo(target))
    }

    /// Step the volume by `points`, from the step asked for last while mpv has not reported it
    /// yet, held within mpv's 0 to `volume-max`. The engine still sets it: the line shows the
    /// step at once and mpv's report after.
    public func stepVolume(by points: Double) {
        input()
        let from = shownVolume
        let to = min(max(from + points, 0), Self.volumeMax)
        guard to != from else { return }
        volumeAsked = (to, time.now())
        control(.volume(to - from))
    }

    /// Set the volume to `level`, as a drag on the volume line asks: a step from where it shows.
    public func setVolume(_ level: Double) {
        stepVolume(by: level.rounded() - shownVolume)
    }

    public func toggleMute() {
        input()
        muted.toggle()
        enqueue(.call(.set(property: "mute", value: .flag(muted))))
    }

    /// An audio or subtitle track picked, by its `track-list` id, or the subtitles off: the
    /// engine selects it and keeps it for the series (`PlayerCommand::ChooseTrack`).
    public func selectAudio(_ id: Int64) {
        input()
        control(.chooseTrack(kind: .audio, id: id))
    }

    public func selectSubtitle(_ id: Int64?) {
        input()
        control(.chooseTrack(kind: .subtitle, id: id))
    }

    /// A subtitle or audio track from a file the viewer picked, the Mac's Load Subtitle File… and
    /// Load Audio File…: mpv's `sub-add` or `audio-add`, selected. It is mpv's alone, for this
    /// episode, as on Linux: the engine is not told, so nothing is remembered for the series. A
    /// file mpv can't load is said over the video.
    public func loadTrack(_ kind: Track.Kind, from path: String) {
        input()
        guard kind != .video else { return }
        enqueue(.trackFile(kind, path: path))
    }

    /// mpv's command that adds a file as a track of `kind` and selects it.
    static func addCommand(_ kind: Track.Kind) -> String {
        kind == .audio ? "audio-add" : "sub-add"
    }

    /// Say `text` over the video, as the engine's notices are: what the app says there of a
    /// watch party.
    public func say(_ text: String, kind: NoticeKind = .info) {
        alert = PlayerAlert(text: text, kind: kind, since: time.now())
    }

    private func commandFailed() {
        guard alert == nil else { return }
        alert = PlayerAlert(text: L.playerCommandFailed, kind: .alert, since: time.now())
    }

    private func trackFileFailed(_ kind: Track.Kind) {
        let text = kind == .audio ? L.playerAudioFileFailed : L.playerSubtitleFileFailed
        alert = PlayerAlert(text: text, kind: .alert, since: time.now())
    }

    public func takeSkip() {
        input()
        if let to = roomSkip, let room = skipsWithRoom {
            skipsTaken += 1
            skip = nil
            room(to)
            return
        }
        sought()
        skipsTaken += 1
        skip = nil
        control(.takeSkip)
    }

    public func undoSkip() {
        input()
        guard let note = undo else { return }
        undo = nil
        control(.undoSkip(to: note.undoTo))
    }

    public func playNext() {
        input()
        guard var card = upNext, !card.played else { return }
        card.played = true
        upNext = card
        rolledOn(at: time.now())
        control(.playNext)
    }

    public func cancelNext() {
        input()
        guard var card = upNext else { return }
        card.cancelled = true
        upNext = card
        control(.cancelNext)
    }

    public func choose(_ choice: PlayerChoice) {
        input()
        control(.choose(choice))
    }

    public func setUpscaling(_ id: String) {
        input()
        control(.upscaling(id))
    }

    public func setNightMode(_ on: Bool) {
        input()
        control(.nightMode(on))
    }

    /// The next (`1`) or previous (`-1`) episode.
    public func step(_ by: Int64) {
        input()
        control(.step(by))
    }

    public func switchSource() {
        input()
        stall = nil
        nextFile = NextFile(source: nil)
        control(.stallSwitch)
    }

    public func keepWaiting() {
        input()
        stall = nil
        stallWaived = true
        control(.stallWait)
    }

    public func startOver() {
        input()
        resume = nil
        control(.seekTo(0))
    }

    /// "Still watching?": Continue watching.
    public func continueWatching() {
        input()
        stillWatching = false
        if paused { control(.togglePause) }
    }

    /// "Still watching?": Stop.
    public func stopWatching() {
        stillWatching = false
        viewerClosed()
    }

    /// Pinch out to fill the screen, in to fit the picture: mpv's `panscan`.
    public func setFill(_ fill: Bool) {
        input()
        enqueue(.call(.set(property: "panscan", value: .double(fill ? 1 : 0))))
    }

    /// Lift the subtitles clear of controls that take `fraction` of the picture's height while
    /// they are up, and back down with them: `sub-pos`, which libass applies to the dialogue at
    /// the bottom of ASS subtitles and leaves signs where they are. The engine works out how far
    /// (`subtitleLift`): only as far as the track's lines need to clear the controls, nothing for
    /// lines that already sit clear of them, and the whole height while that is not known. The
    /// viewer's Raise is added by the engine (`mpv_subtitle_options`). Eased over the controls'
    /// fade, or at once.
    public func liftSubtitles(_ fraction: Double, animated: Bool) {
        controlsShare = fraction
        let needed = subtitleLift(
            style: subtitleStyle, system: systemCaptions(), controls: fraction, frame: subtitleFrame,
            placement: subtitlePlacement)
        let lift = needed.rounded(toPlaces: 1)
        guard lift != controlsLift else { return }
        let from = controlsLift
        controlsLift = lift
        subtitleTween?.cancel()
        guard animated else {
            enqueue(.call(.set(property: "sub-pos", value: .double(subtitlePosition(lift: lift)))))
            return
        }
        // The standard spring's 0.3 s, as eight steps on an ease-out.
        subtitleTween = Task { @MainActor [weak self] in
            let steps = 8
            for step in 1...steps {
                let t = Double(step) / Double(steps)
                let eased = 1 - pow(1 - t, 3)
                let value = (from + (lift - from) * eased).rounded(toPlaces: 1)
                guard let self else { return }
                self.enqueue(.call(.set(property: "sub-pos", value: .double(self.subtitlePosition(lift: value)))))
                guard step < steps else { break }
                try? await Task.sleep(for: .milliseconds(300 / steps))
                if Task.isCancelled { return }
            }
        }
    }

    /// A new subtitle track, size or full screen: the lift is worked out again, at once.
    private func relift() {
        liftSubtitles(controlsShare, animated: false)
    }

    /// Where the lines of subtitle track `track` rest, once known; dropped for a track since left.
    private func subtitlesPlaced(_ placement: SubtitlePlacement, track: Int) {
        guard track == subtitleTrackChanges, placement != subtitlePlacement else { return }
        subtitlePlacement = placement
        Self.note(.debug, "subtitles rest: \(placement)")
        relift()
    }

    /// `sub-pos` for the controls taking `lift` percent of the picture, with the viewer's Raise.
    private func subtitlePosition(lift: Double) -> Double {
        let option = mpvSubtitleOptions(style: subtitleStyle, system: systemCaptions(), controlsLift: lift)
            .first { $0.name == "sub-pos" }
        return option.flatMap { Double($0.value) } ?? 100
    }

    /// In the background, on iPhone and iPad.
    @ObservationIgnored private var inBackground = false
    /// Whether mpv's video track is off, as last asked.
    @ObservationIgnored private var videoOff = false

    /// The app went to the background, or came back: the audio plays on, and the video track is
    /// off meanwhile unless Picture in Picture shows it.
    public func backgrounded(_ background: Bool) {
        inBackground = background
        followVideoTrack()
    }

    /// The video track off in the background with no Picture in Picture, and on otherwise: no
    /// decoding for a picture nobody sees, and the frames for the floating window when it is
    /// up. Picture in Picture may begin as the app leaves, before or after the app says it has
    /// gone, so both changes come here.
    private func followVideoTrack() {
        let off = inBackground && pictureInPicturePhase == .inline
        guard off != videoOff else { return }
        videoOff = off
        Self.note(.info, "video track \(off ? "off" : "on"): \(inBackground ? "in the background" : "in front"), picture in picture \(pictureInPicturePhase)")
        enqueue(.call(.set(property: "vid", value: .string(off ? "no" : "auto"))))
    }

    // MARK: Subtitle style

    /// The viewer's subtitle style, as the engine keeps it (Settings, Subtitles). A change is
    /// drawn at once by the mpv playing now; the next one starts with it. Observed: the Style
    /// rows and the Playback menu read their sizes and checks from it.
    public var subtitleStyle = SettingsModel.defaultSubtitleStyle {
        didSet { if subtitleStyle != oldValue { subtitleStyleChanged() } }
    }
    /// The system's caption style as it is now; a made-up one in the tests. Nil when the style
    /// does not follow the system.
    @ObservationIgnored var systemCaptionStyle: @MainActor () -> SystemCaptionStyle = { SystemCaptions.current() }

    private func systemCaptions() -> SystemCaptionStyle? {
        subtitleStyle.followSystem ? systemCaptionStyle() : nil
    }

    /// `sub-font` where the style names none: the font the iOS app bundles, which has the Han
    /// glyphs iOS lacks (see `MpvConfiguration.subtitleFallback`), and mpv's own on the Mac.
    static var defaultSubtitleFont: String { KaeriPlayer.SubtitleFont.bundled?.family ?? "sans-serif" }

    /// mpv's options for the subtitles, as the engine words them: the default font is set first,
    /// so a font the viewer chose before is not left behind.
    func subtitleOptions() -> [MpvOption] {
        [MpvOption(name: "sub-font", value: Self.defaultSubtitleFont)]
            + mpvSubtitleOptions(style: subtitleStyle, system: systemCaptions(), controlsLift: controlsLift)
    }

    /// The same as the dictionary mpv's configuration takes at start.
    func captionOptions() -> [String: String] {
        var options: [String: String] = [:]
        for option in subtitleOptions() { options[option.name] = option.value }
        return options
    }

    /// The style or the system's caption style changed: the mpv playing now takes the new look.
    public func subtitleStyleChanged() {
        guard backend != nil else { return }
        let options = subtitleOptions()
        Self.note(.info, "subtitle style: \(subtitleStyle.styled), \(options.first { $0.name == "sub-border-style" }?.value ?? "")")
        for option in options {
            enqueue(.call(.set(property: option.name, value: .string(option.value))))
        }
        // The Raise and the size change how far the subtitles need to lift.
        relift()
    }

    /// The system changed its caption style.
    public func captionStyleChanged() {
        if subtitleStyle.followSystem { subtitleStyleChanged() }
    }

    /// Set one subtitle choice from the player's quick panel: the engine keeps it for the device.
    /// More in Settings…: the app closes the player and opens the Playback pane.
    @ObservationIgnored public var openSubtitleSettings: (@MainActor () -> Void)?
    /// Show downloads, from the starting screen while offline: the app closes the player and opens them.
    @ObservationIgnored public var openDownloads: (@MainActor () -> Void)?
    /// Fix match for a title, from a failed start that matched the wrong show.
    @ObservationIgnored public var openFixMatch: (@MainActor (AnilistId) -> Void)?
    /// Add a plugin store, from a failed start with no source set up.
    @ObservationIgnored public var openPluginStores: (@MainActor () -> Void)?
    @ObservationIgnored public var setSubtitleSetting: (@MainActor (SettingKey, SettingValue) -> Void)?

    #if FIXTURES
    /// "Still watching?" now, as after three episodes in a row: for screenshots.
    public func askStillWatching() {
        stillWatching = true
    }

    /// The picture goes round between `start` and `end` and never reaches the ending: Up Next
    /// and the next episode stay away however long a test takes.
    func loop(from start: Double, to end: Double) {
        enqueue(.call(.set(property: "ab-loop-a", value: .double(start))))
        enqueue(.call(.set(property: "ab-loop-b", value: .double(end))))
    }
    #endif
}

extension Double {
    func rounded(toPlaces places: Int) -> Double {
        let scale = pow(10, Double(places))
        return (self * scale).rounded() / scale
    }
}

extension Track {
    /// A `track-list` entry.
    init?(mpv entry: KaeriPlayer.MpvValue) {
        guard let kind = entry["type"].string.flatMap(Kind.init(rawValue:)), let id = entry["id"].int else { return nil }
        self.init(
            kind: kind, id: id, language: entry["lang"].string, title: entry["title"].string,
            selected: entry["selected"].bool ?? false, external: entry["external"].bool ?? false)
    }
}

// MARK: The Episodes and Sources panel

extension PlayerModel {
    /// The episode playing, as the panel lists its releases for.
    var panelEpisode: (id: AnilistId, episode: String)? {
        if roomNeedsSource, let roomEpisode { return roomEpisode }
        guard let staged else { return nil }
        return (staged.id, staged.episode)
    }

    /// Ask for the playing episode's releases across every source, for the Sources tab. Asked
    /// again only for another episode, after a listing that asked no source, or when `again`.
    public func loadPanelReleases(again: Bool = false) {
        guard let (id, episode) = panelEpisode else { return }
        if !again, panelReleases?.id == id, panelReleases?.episode == episode, panelReleases?.failed == nil { return }
        #if FIXTURES
        if holdsPanelAsk { return }
        #endif
        panelReleases = PanelReleases(id: id, episode: episode, asked: time.now())
        send(.loadSources(id: id, episode: episode))
    }

    /// Play `candidate` from the playhead, for this episode only: the engine finds it while the
    /// episode plays on, and says how it goes on `PlayerSwitch`.
    public func switchTo(_ candidate: SourceCandidate) {
        input()
        if roomNeedsSource, let plays = roomPlays {
            // Nothing plays to switch from: the room plays it at its place.
            Self.note(.info, "playing a release of \(candidate.providerId) in the room")
            plays(candidate)
            return
        }
        guard let (id, episode) = panelEpisode else { return }
        let name = candidate.providerName.isEmpty ? candidate.providerId : candidate.providerName
        Self.note(.info, "switching episode \(episode) to a release of \(candidate.providerId)")
        panelSwitch = PanelSwitch(
            target: SwitchTarget(providerId: candidate.providerId, name: name, release: candidate.id),
            phase: .asked, since: time.now(), candidate: candidate)
        send(.switchSource(id: id, episode: episode, providerId: candidate.providerId, sourceId: candidate.id))
    }

    /// Play the episode in the other version, from the playhead: the engine finds it while the
    /// episode plays on, and says how it goes on `PlayerSwitch`.
    public func switchTo(version: KaeriKit.Translation) {
        input()
        // One on its way finishes first: the engine finds a single version at a time.
        if let pending = versionSwitch, pending.failed == nil { return }
        guard version != (menus?.translation ?? .sub) else {
            versionSwitch = nil
            return
        }
        Self.note(.info, "switching to the \(version == .dub ? "dub" : "sub")")
        versionSwitch = VersionSwitch(to: version, phase: .asked, since: time.now())
        control(.choose(.translation(version)))
    }

    /// The source a start found: what plays now. Another source than the one before lets go of
    /// the release picked on that one, so Playing now never names one source with another's
    /// release.
    private func startFound(_ source: String) {
        if source != playingSource { playingRelease = nil }
        playingSource = source
    }

    /// Another stream of the source playing, from the playhead.
    public func switchTo(stream: MenuSource) {
        input()
        guard !stream.current else { return }
        panelSwitch = PanelSwitch(
            target: SwitchTarget(providerId: "", name: playingSource ?? "", stream: stream.id),
            phase: .asked, since: time.now())
        control(.choose(.source(stream.id)))
    }

    /// Play another episode of the title from the panel: where the history left it, or from
    /// the beginning.
    public func playEpisode(_ number: String, fromStart: Bool) {
        input()
        guard fromStart, let id = staged?.id else {
            control(.choose(.episode(number)))
            return
        }
        send(.play(id: id, episode: number, fromStart: true))
    }

    /// Try the failed pick again.
    public func retrySwitch() {
        guard let failed = panelSwitch else { return }
        if let candidate = failed.candidate {
            switchTo(candidate)
        } else if let stream = failed.target.stream, let row = menus?.sources.first(where: { $0.id == stream }) {
            switchTo(stream: row)
        }
    }

    /// What the engine says of a switch.
    func switched(_ state: SourceSwitch) {
        let now = time.now()
        switch state {
        case .finding(let to):
            Self.note(.info, "switch: finding \(to.providerId)")
            if let version = to.translation {
                trackVersion(version, .finding, at: now)
            } else {
                track(SwitchTarget(to), .finding, at: now)
            }
        case .loading(let to, let at):
            Self.note(.info, "switch: loading \(to.providerId) at \(Int(at)) s, holding the picture")
            if let version = to.translation {
                trackVersion(version, .loading, at: now)
            } else {
                track(SwitchTarget(to), .loading, at: now)
            }
            nextFile = NextFile(source: to.name.isEmpty ? nil : to.name, translation: to.translation)
            hold(at: at)
        case .landed(let to, let at):
            Self.note(.info, "switch: landed on \(to.providerId) at \(Int(at)) s")
            let target = SwitchTarget(to)
            playingSource = to.name
            if let release = to.release {
                // While the tab loads the row that listed it has it; else the pick, if it is this one.
                playingRelease = panelReleases?.release(to.providerId, release)
                    ?? panelSwitch?.candidate.flatMap { $0.providerId == to.providerId && $0.id == release ? $0 : nil }
            } else if to.stream == nil || to.providerId != playingRelease?.providerId {
                // The other version, or a stream of another source the engine moved to: the
                // release picked before is not what plays.
                playingRelease = nil
            }
            if to.translation != nil {
                versionSwitch = nil
                // The other version's releases are the ones to list now.
                if panelReleases != nil { loadPanelReleases(again: true) }
            } else if panelSwitch?.on(target) ?? true {
                panelSwitch = nil
            }
            // Any starting screen still up over its file names it.
            nextFile = nil
            if !to.name.isEmpty { walk?.playsFrom(to.name) }
            if let version = to.translation { walk?.choseTranslation(version) }
            releaseHold(fade: true)
            if !panelOpen, to.release != nil {
                say(L.noticePlayingFromSource(source: to.name, clock: PlayerClock.label(at)))
            }
        case .failed(let to, let at, let text, let reason):
            Self.note(.warn, "switch: \(to.providerId) did not start at \(Int(at)) s\(reason.map { ": \(AppLog.redacting($0.text))" } ?? "")")
            if let version = to.translation {
                trackVersion(version, .failed(text.text), at: now)
                // Nothing else says it while the panel is closed.
                if !panelOpen { say(text.text) }
            } else {
                track(SwitchTarget(to), .failed(text.text), at: now)
            }
            // Back on what played before, in the version it played in.
            nextFile = nil
            walk?.playsFrom(playingSource)
            if let version = to.translation { walk?.choseTranslation(version == .dub ? .sub : .dub) }
            releaseHold(fade: true)
        }
    }

    /// A later file of the play started: its starting screen counts from now and names where
    /// it comes from. The first file a switch loads is the switch's; one after it, before the
    /// switch lands or fails, is another stream or the way back, from a source not yet said.
    /// A file nothing announced is the source playing's.
    private func anotherFile() {
        var source = playingSource
        var translation: KaeriKit.Translation?
        if var next = nextFile {
            source = next.started ? nil : next.source
            translation = next.started ? nil : next.translation
            next.started = true
            nextFile = next
        }
        walk?.anotherFile(at: time.now(), from: source, translation: translation)
    }

    /// The row's switch moves on to `phase`; a switch the panel did not pick (a stream from the
    /// old menu, a pick on another device's remote) gets a row of its own.
    private func track(_ target: SwitchTarget, _ phase: PanelSwitch.Phase, at now: ContinuousClock.Instant) {
        if var known = panelSwitch, known.on(target) {
            known.phase = phase
            panelSwitch = known
        } else {
            panelSwitch = PanelSwitch(target: target, phase: phase, since: now)
        }
    }

    /// The switch to the other version moves on to `phase`; one picked elsewhere (the start's
    /// switch, a remote) is tracked from now.
    private func trackVersion(_ version: KaeriKit.Translation, _ phase: VersionSwitch.Phase, at now: ContinuousClock.Instant) {
        if var known = versionSwitch, known.to == version {
            known.phase = phase
            versionSwitch = known
        } else {
            versionSwitch = VersionSwitch(to: version, phase: phase, since: now)
        }
    }

    /// Hold what is on screen: mpv is asked for it before the switch's load, which comes next
    /// in the queue and clears it.
    private func hold(at: Double) {
        holding = true
        holdAt = at
        heldRelease?.cancel()
        holdSerial += 1
        enqueue(.hold(holdSerial))
    }

    /// Hold the last episode's frame through a roll-on: the starting screen stays away, and the
    /// loading line shows over the frame after a second, until the next episode's first frame.
    private func holdForRoll() {
        Self.note(.info, "roll-on: holding the last frame")
        rollAwaitsLoad = false
        rollHeld = true
        rollHeldSince = time.now()
        // Its starting screen never shows: nothing of the quiet or the screen's hold is left.
        rollOnShowsAt = nil
        rollOnTimer?.cancel()
        startingQuiet = false
        startingHeld = false
        heldRelease?.cancel()
        holdSerial += 1
        enqueue(.hold(holdSerial))
    }

    /// mpv's picture for hold `serial`, if that hold is still on.
    fileprivate func took(_ image: CGImage?, forHold serial: Int) {
        guard pictureHeld, serial == holdSerial, let image else {
            if pictureHeld, serial == holdSerial { Self.note(.info, "\(rollHeld ? "roll-on" : "switch"): no picture to hold") }
            return
        }
        heldPicture = HeldPicture(image: image, serial: serial, roll: rollHeld)
    }

    /// Let the held picture go: the new picture is up (or the old one again), and the held one
    /// crossfades away over it before it is dropped.
    func releaseHold(fade: Bool) {
        guard pictureHeld || heldPicture != nil else { return }
        holding = false
        rollHeld = false
        rollHeldSince = nil
        holdAt = nil
        heldRelease?.cancel()
        guard fade else {
            heldPicture = nil
            return
        }
        heldRelease = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(400))
            guard !Task.isCancelled, let self, !self.pictureHeld else { return }
            self.heldPicture = nil
        }
    }

    /// Another episode: its releases and picks are its own.
    func panelEpisodeChanged() {
        panelReleases = nil
        panelSwitch = nil
        playingRelease = nil
        versionSwitch = nil
    }
}

/// Where the next file of a play comes from, as a switch's Loading said it: its source's name
/// (`nil` when the engine moves on by itself, and says where only once it plays) and the version
/// it plays in, when the switch is to the other one.
private struct NextFile {
    var source: String?
    var translation: KaeriKit.Translation?
    /// mpv has started the file: one after it is not the switch's own.
    var started = false
}
