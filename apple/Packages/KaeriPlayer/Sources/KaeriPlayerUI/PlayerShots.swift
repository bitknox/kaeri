// The player's states on the Fixtures app's Playing scene, for screenshots set beside the
// boards (apple/scripts/shots.sh). Testing only: the release app has none of this.

#if FIXTURES
import KaeriKit
import KaeriStore
import Foundation

/// A state of the player a screenshot shows.
public enum PlayerShot: String, CaseIterable, Sendable {
    /// The banner under "Starting episode 7" (T2, M4).
    case starting
    /// The starting screen on the engine's made-up start: `KAERI_START_STATE` (or
    /// `-KaeriStartState`) names the state, `KAERI_START_AT` the seconds to hold it at,
    /// `KAERI_START_DETAILS=1` opens Details. With the still clock on (`-KaeriStillAt 0`) the
    /// events are said at once, each at its moment on that clock, and the screen is held at the
    /// seconds asked for without waiting for them.
    case startFixture = "start-fixture"
    /// Playing, with the controls up (MacPlayer, PhonePlayer), round and round Part A.
    case playing
    /// Playing, with the controls left to fade 2 s after the last input, as they do: for the
    /// Mac's click test (apple/MacPlayerTests), which brings them back with the pointer. Round
    /// and round Part A, as `playing` is.
    case fading
    /// The opening's skip, with the controls hidden (PhonePlayerSkip).
    case skip
    /// Up Next counting down from the ending (MacPlayer, PhonePlayerUpNext).
    case upNext = "up-next"
    /// "Still watching?" (PhonePlayerStillWatching).
    case stillWatching = "still-watching"
    /// The stall prompt, counting up.
    case stall
    /// Buffering mid-episode: the amber line along the picture's top, the controls hidden.
    case buffering
    /// Scrubbing at half speed, with the frame there from the hidden mpv, the time and the
    /// chapter.
    case scrubbing
    /// Picture in Picture: the app browsing, with the system's floating window over it on
    /// iPhone and iPad; on the Mac the main window, and the frame the floating window shows, as
    /// the feed copied it.
    case pictureInPicture = "picture-in-picture"
    /// "Couldn't play episode 7", with Choose source and Close.
    case couldntPlay = "couldnt-play"
    /// Playing, paused, with the Subtitles and audio menu open over it and the last subtitle
    /// track picked, which a long list scrolls into view.
    case tracks
    /// Playing, paused, with the Speed menu open (on iPhone and iPad, Picture and sound).
    case speed
    /// Playing, paused, with the Picture and sound menu open: upscaling and night mode.
    case picture
    /// Playing, paused, with the Episodes menu open, the playing episode's sources under it.
    case episodes
    /// Stats for nerds over the episode playing, with the controls up: the engine's rows for
    /// the generated file, which is on the device, so no Network row.
    case stats
    /// The same with the controls gone: the panel stays.
    case statsHidden = "stats-hidden"
    /// Opened before the file: the dashes, and "Waiting for the stream".
    case statsWaiting = "stats-waiting"
    /// A stream playing well, from the fixture: the Network and Display rows.
    case statsStream = "stats-stream"
    /// A stream held waiting for data: the buffer in amber, with the buffering line.
    case statsBuffering = "stats-buffering"
    /// An HDR picture tone-mapped for an SDR display, from the fixture.
    case statsHdr = "stats-hdr"
    /// Paused, from the fixture: nothing in amber.
    case statsPaused = "stats-paused"
    /// Just after Copy stats: "Copied" in its place.
    case statsCopied = "stats-copied"
    /// A torrent playing well, from the fixture: the swarm's Network, Peers, Pieces and
    /// Uploaded rows after Buffer.
    case statsTorrent = "stats-torrent"

    /// Skip intro (skip-intro-and-invites board): the marking bar at each step and with each
    /// line, drawn from the engine's fixture views over the playing episode.
    case markStart = "mark-start"
    case markEnd = "mark-end"
    case markReview = "mark-review"
    case markShort = "mark-short"
    case markLong = "mark-long"
    case markReplaces = "mark-replaces"
    case markShares = "mark-shares"
    case markNoEntry = "mark-noentry"
    case markEditing = "mark-editing"
    case markPreviewing = "mark-previewing"
    /// "Was that the opening?", "Wrong ending times?" and the sharing question.
    case promptOpening = "prompt-opening"
    case promptWrong = "prompt-wrong"
    case promptShare = "prompt-share"
    /// More > Skip times, with one time from each origin.
    case skipTimes = "skip-times"

    /// Found skip times (found-skip-times board): the states of `FoundSkipFixture`, drawn from the
    /// engine's scenes over the playing episode, with the times moved into the clip.
    case foundSkip = "found-skip"
    case foundControls = "found-controls"
    case foundPrompt = "found-prompt"
    case foundSaved = "found-saved"
    case foundNever = "found-never"
    case foundReview = "found-review"
    case foundNudged = "found-nudged"
    case foundUndo = "found-undo"
    case foundPanel = "found-panel"
    case foundPanelPaused = "found-panel-paused"
    /// Scripted motion for recordings (the board's prototypes A to C): the scene plays itself a
    /// second and a half after it is up, so a recording started before the launch catches it.
    case foundMotionA = "found-motion-a"
    case foundMotionB = "found-motion-b"
    case foundMotionC = "found-motion-c"
    /// The Episodes and Sources panel (player panel board), with made-up sources and releases:
    /// Episodes with the next episode revealed, Sources with a source's releases open, a switch
    /// to one of them finding, loading over the held picture, landed and failed, and a recording
    /// that opens the panel and goes through a switch that lands and one that fails. Live asks
    /// the testing engine for the episode's real releases and switches to one of them.
    case panelEpisodes = "panel-episodes"
    case panelSources = "panel-sources"
    case panelFinding = "panel-finding"
    case panelLoading = "panel-loading"
    case panelLanded = "panel-landed"
    case panelFailed = "panel-failed"
    case panelMotion = "panel-motion"
    case panelLive = "panel-live"
    /// The Sources tab while the SourcesLoading scene's sources answer one by one: the panel
    /// opens on it as the shot is up, and asks 5 s later, at the moment `panelAsksAt` says.
    case panelSourcesLoading = "panel-sources-loading"
    /// The same tab, open on episode 7 as its sources answer, when the next episode plays 3 s after
    /// it asked, at the moment `panelAsksAt` says: the tab asks again for episode 8.
    case panelNextEpisode = "panel-next-episode"
    /// The same tab asking for an episode that has not aired (900002's sixth), at the moment
    /// `panelAsksAt` says: the engine asks no source, and the tab says why.
    case panelSourcesFailed = "panel-sources-failed"

    /// The engine's fixture for a found times' shot.
    var found: FoundSkipFixture? {
        switch self {
        case .foundSkip: .skip
        case .foundControls: .controls
        case .foundPrompt: .prompt
        case .foundSaved: .saved
        case .foundNever: .never
        case .foundReview: .review
        case .foundNudged: .nudged
        case .foundUndo: .undo
        case .foundPanel: .panel
        case .foundPanelPaused: .panelPaused
        default: nil
        }
    }

    /// Past 85% of the episode, the controls up with the discussion offered.
    case discussion
    /// The same, with the discussion opened beside the video.
    case discussionOpen = "discussion-open"

    /// The episode played past 90% and rolled on in the same window, by the file's end
    /// (`roll-end`) or by Next (`roll-next`, what N, Up next and the panel send), then paused a
    /// few seconds into the next one with the Episodes tab open: what the next episode is
    /// recorded as, and that it is not finished.
    case rollEnd = "roll-end"
    case rollNext = "roll-next"

    /// The launch argument that names one: `-KaeriPlayerShot up-next`.
    public static let argument = "-KaeriPlayerShot"

    public static func named(in arguments: [String]) -> PlayerShot? {
        guard let index = arguments.firstIndex(of: argument), arguments.indices.contains(index + 1) else { return nil }
        return PlayerShot(rawValue: arguments[index + 1])
    }

    /// The launch argument that draws a menu's row as if the pointer were over it, by its title:
    /// `-KaeriPlayerPointer 1.5×`.
    public static let pointerArgument = "-KaeriPlayerPointer"

    static func pointed(in arguments: [String]) -> String? {
        guard let index = arguments.firstIndex(of: pointerArgument), arguments.indices.contains(index + 1) else { return nil }
        return arguments[index + 1]
    }

    /// The launch argument that gives an Episodes row the keyboard's focus, by its episode
    /// number: `-KaeriPlayerFocus 3`. Rows take focus only with keyboard navigation on, which
    /// `-AppleKeyboardUIMode 2` turns on for the one process.
    public static let focusArgument = "-KaeriPlayerFocus"

    static func focusedEpisode(in arguments: [String]) -> String? {
        guard let index = arguments.firstIndex(of: focusArgument), arguments.indices.contains(index + 1) else { return nil }
        return arguments[index + 1]
    }

    /// The menu a shot opens.
    var menu: PlayerMenu? {
        switch self {
        case .tracks: .tracks
        case .speed: .speed
        case .picture: .picture
        case .episodes: .episodes
        default: nil
        }
    }
}

extension PlayerModel {
    /// A launch argument or environment variable of the starting screen's shot.
    private static func startParameter(_ name: String) -> String? {
        let arguments = ProcessInfo.processInfo.arguments
        if let index = arguments.firstIndex(of: "-KaeriStart" + name.capitalized), arguments.indices.contains(index + 1) {
            return arguments[index + 1]
        }
        return ProcessInfo.processInfo.environment["KAERI_START_" + name.uppercased()]
    }

    /// The made-up start named by the launch, its events said as the engine says them and held at
    /// the second asked for.
    func stageStartFixture(store: AppStore) async -> Bool {
        let states: [String: StartingFixture] = [
            "title-lookup": .titleLookup, "sources-loading": .sourcesLoading, "asking-first": .askingFirst,
            "asking-pinned": .askingPinned, "source-missed": .sourceMissed, "source-failed": .sourceFailed,
            "sources-resting": .sourcesResting, "slow": .slow, "finding-peers": .findingPeers,
            "peers-known": .peersKnown, "found": .found, "fetching-subtitles": .fetchingSubtitles,
            "another-stream": .anotherStream, "buffering-torrent": .bufferingTorrent,
            "buffering-direct": .bufferingDirect, "offline": .offline, "offline-timed-out": .offlineTimedOut,
            "failed-no-episode": .failedNoEpisode,
            "failed-no-match": .failedNoMatch, "failed-unreached": .failedUnreached, "failed-no-sources": .failedNoSources, "failed-not-aired": .failedNotAired,
        ]
        guard let state = Self.startParameter("state").flatMap({ states[$0] }) else { return false }
        let hold = Self.startParameter("at").flatMap(Double.init) ?? 2
        if Self.startParameter("details") == "1" { startDetailsOpen = true }
        if testingStillClockNowMs() != nil {
            let began = ContinuousClock.now
            // A still: the clock steps to each event's moment and stops at the shot's, at once. It
            // counts from where it stands: a scene held by -KaeriStillAt goes on to that first.
            testingStillClockHold(atMs: testingStillClockNowMs() ?? 0)
            let nought = testingStillClockNowMs() ?? 0
            for fixture in startingFixture(state: state) where fixture.atMs <= UInt64(hold * 1000) {
                await stepStill(to: nought + fixture.atMs)
                store.apply(fixture.event)
            }
            await stepStill(to: nought + UInt64(hold * 1000))
            // The motion the events set off, on the wall clock. A phone's home indicator, which the
            // player hides, fades only a few seconds after the screen is up: a shot taken by the
            // wall clock has always seen it gone, so a still waits for it too.
            try? await Task.sleep(for: .seconds(1))
            #if os(iOS)
            try? await Task.sleep(until: began + .seconds(4))
            #endif
            if Self.startParameter("choose") == "1" { chooseSource() }
            try? await Task.sleep(for: .milliseconds(400))
            return isPresented
        }
        let began = ContinuousClock.now
        for fixture in startingFixture(state: state) {
            let at = began + .milliseconds(Int(fixture.atMs))
            guard at <= began + .seconds(hold) else { break }
            if at > .now { try? await Task.sleep(until: at) }
            store.apply(fixture.event)
        }
        try? await Task.sleep(until: began + .seconds(hold))
        if Self.startParameter("choose") == "1" { chooseSource() }
        try? await Task.sleep(for: .milliseconds(400))
        return isPresented
    }

    /// Step the still clock on to `ms`, through each moment on the way where a step line waiting
    /// out the last one's hold takes its place, as the wall clock would pass it.
    private func stepStill(to ms: UInt64) async {
        for _ in 0..<64 {
            guard let release = walk?.releaseAt, let now = testingStillClockNowMs() else { break }
            let left = max(0, (release - time.now()) / .milliseconds(1))
            let due = now + UInt64(left.rounded(.up))
            guard due < ms else { break }
            await holdStill(at: due)
        }
        await holdStill(at: ms)
    }

    /// Hold the still clock at `ms`, wait until it is there (at most a second), and let what waits
    /// on it, and the ticker, see the moment.
    private func holdStill(at ms: UInt64) async {
        testingStillClockHold(atMs: ms)
        let until = ContinuousClock.now + .seconds(1)
        while (testingStillClockNowMs() ?? ms) < ms, ContinuousClock.now < until {
            try? await Task.sleep(for: .milliseconds(5))
        }
        // The waits on the still clock (a held line's release among them) look every 20 ms.
        try? await Task.sleep(for: .milliseconds(40))
        tick()
    }

    /// Play the first Continue row, the Playing scene's episode 7, and bring the player to
    /// `shot`. False when it did not get there in time.
    public func stage(_ shot: PlayerShot, store: AppStore) async -> Bool {
        guard let item = store.continuing.queue(store.titles).all.first else { return false }
        if shot == .couldntPlay {
            // As the engine says it when no source answered: staged, then ended, failed.
            apply(.playbackStaged(id: item.id, title: item.entry.title, episode: String(item.episode), episodeTitle: nil, speed: 1))
            apply(.playbackEnded(watched: false, ending: .failed, rollingOn: false))
            try? await Task.sleep(for: .seconds(1.5))
            return failure != nil
        }
        if shot == .startFixture { return await stageStartFixture(store: store) }
        holdsCurtain = shot == .starting || shot == .statsWaiting
        store.send(.play(id: item.id, episode: String(item.episode)))
        guard await waited(30, { self.isPresented && self.hasPicture && self.duration != nil }) else { return false }
        var there = true
        switch shot {
        case .starting:
            // The banner's art.
            try? await Task.sleep(for: .seconds(1))
        case .couldntPlay, .startFixture:
            break
        case .playing:
            seek(to: 31)
            there = await waited(10) { self.position >= 31.5 }
            loopPartA()
            pinnedControls = true
        case .tracks, .speed, .picture, .episodes:
            seek(to: 31)
            there = await waited(10) { self.position >= 31.5 && !self.subtitleTracks.isEmpty && self.menus != nil }
            togglePause()
            if shot == .tracks, let last = subtitleTracks.last { selectSubtitle(last.id) }
            pinnedControls = true
            pointedRow = PlayerShot.pointed(in: ProcessInfo.processInfo.arguments)
            // The episode table is cached by the title's page in use; the shot has had none.
            if shot == .episodes {
                store.loadEpisodes(item.id)
                _ = await waited(10) { episodeText(rows: store.titles.episodes[item.id] ?? []) == .present }
            }
            try? await Task.sleep(for: .seconds(0.5))
            if let menu = shot.menu { requestMenu(menu) }
        case .panelEpisodes, .panelSources, .panelFinding, .panelLoading, .panelLanded, .panelFailed, .panelMotion, .panelLive:
            there = await stagePanel(shot, id: item.id, episode: String(item.episode), store: store)
        case .panelSourcesLoading:
            seek(to: 31)
            there = await waited(10) { self.position >= 31.5 && self.menus != nil }
            togglePause()
            pinnedControls = true
            // Scrolled to the other sources where the panel is too short for them all.
            panelShot = PanelShot(tab: .sources, scroll: PanelSources.others)
            // Open and settled first, so the pictures show the rows and not the panel sliding in.
            holdsPanelAsk = true
            requestMenu(.episodes)
            let asks = Date.now.addingTimeInterval(5)
            panelAsksAt = Int((asks.timeIntervalSince1970 * 1000).rounded())
            // For pictures taken from outside the app, where its accessibility is out of reach.
            Self.note(.info, "shot: the panel asks at \(panelAsksAt ?? 0)")
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(asks.timeIntervalSinceNow))
                self.holdsPanelAsk = false
                self.loadPanelReleases()
                // The rows make the tab tall enough to scroll: the other sources to the top once
                // they are in, where the panel is too short for them all.
                _ = await self.waited(2) { self.panelReleases?.rows != nil }
                self.panelShot = PanelShot(tab: .sources, scroll: PanelSources.others, serial: 1)
            }
        case .panelNextEpisode, .panelSourcesFailed:
            seek(to: 31)
            there = await waited(10) { self.position >= 31.5 && self.menus != nil }
            togglePause()
            pinnedControls = true
            panelShot = PanelShot(tab: .sources, scroll: PanelSources.others)
            holdsPanelAsk = true
            requestMenu(.episodes)
            let asks = Date.now.addingTimeInterval(5)
            let moment = shot == .panelNextEpisode ? asks.addingTimeInterval(3) : asks
            panelAsksAt = Int((moment.timeIntervalSince1970 * 1000).rounded())
            Self.note(.info, "shot: the panel's moment is at \(panelAsksAt ?? 0)")
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(asks.timeIntervalSinceNow))
                if shot == .panelNextEpisode {
                    self.holdsPanelAsk = false
                    self.loadPanelReleases()
                    _ = await self.waited(2) { self.panelReleases?.rows != nil }
                    self.panelShot = PanelShot(tab: .sources, scroll: PanelSources.others, serial: 1)
                    try? await Task.sleep(for: .seconds(moment.timeIntervalSinceNow))
                    // What N, Up Next and a media key send, with the tab open.
                    self.control(.playNext)
                    // The other sources to the top again once episode 8's are in, if they come.
                    _ = await self.waited(3) { self.panelReleases?.episode == "8" && self.panelReleases?.rows != nil }
                    self.panelShot = PanelShot(tab: .sources, scroll: PanelSources.others, serial: 2)
                } else {
                    // Still held, so nothing else asks: one ask, for an episode not out yet.
                    let (id, episode): (AnilistId, String) = (900_002, "6")
                    self.panelReleases = PanelReleases(id: id, episode: episode, asked: self.time.now())
                    self.send(.loadSources(id: id, episode: episode))
                }
            }
        case .fading:
            seek(to: 31)
            there = await waited(10) { self.position >= 31.5 }
            loopPartA()
        case .skip:
            seek(to: 7)
            there = await waited(10) { self.skip != nil && self.position >= 7.5 }
            hideControls()
        case .upNext:
            seek(to: 43.5)
            there = await waited(10) { self.upNextShown && self.countdown != nil && self.position >= 44 }
            // The Mac's board has the controls up with the card, the iPhone's has them hidden.
            #if os(macOS)
            pinnedControls = true
            #else
            hideControls()
            #endif
        case .markStart, .markEnd, .markReview, .markShort, .markLong, .markReplaces, .markShares, .markNoEntry,
            .markEditing, .markPreviewing, .promptOpening, .promptWrong, .promptShare, .skipTimes:
            seek(to: 31)
            there = await waited(10) { self.position >= 31.5 }
            togglePause()
            pinnedControls = true
            guard let playback else { break }
            switch shot {
            case .promptOpening: apply(.playerSkipPrompt(playback: playback, prompt: .wasOpening(start: 30, end: 120)))
            case .promptWrong: apply(.playerSkipPrompt(playback: playback, prompt: .wrongTimes(kind: .ending)))
            case .promptShare: apply(.playerSkipPrompt(playback: playback, prompt: .share))
            case .skipTimes:
                apply(.playerTimeline(playback: playback, marks: [
                    TimelineMark(kind: .recap, start: 0, end: 8, origin: .file),
                    TimelineMark(kind: .opening, start: 10, end: 28, origin: .yours),
                    TimelineMark(kind: .ending, start: 38, end: 46, origin: .aniSkip),
                ]))
                toggleSkipTimes()
            default:
                let state: SkipMarkFixture = switch shot {
                case .markStart: .start
                case .markEnd: .end
                case .markShort: .tooShort
                case .markLong: .tooLong
                case .markReplaces: .replaces
                case .markShares: .shares
                case .markNoEntry: .noEntry
                case .markEditing: .editing
                case .markPreviewing: .previewing
                default: .review
                }
                // The fixture's times (1:31 to 3:01) lie beyond the 46 s test clip: the same view
                // with its edges moved into the clip, so the seek line shows the start tick and
                // the stretch.
                var view = skipMarkFixture(state: state)
                if view.start != nil { view.start = 10 }
                if view.end != nil { view.end = view.check == .tooShort ? 13 : state == .tooLong ? 44 : 28 }
                view.length = (view.end ?? 0) - (view.start ?? 0)
                apply(.playerSkipMark(playback: playback, view: view))
            }
        case .foundSkip, .foundControls, .foundPrompt, .foundSaved, .foundNever, .foundReview, .foundNudged,
            .foundUndo, .foundPanel, .foundPanelPaused:
            there = await stageFound(shot)
        case .foundMotionA, .foundMotionB, .foundMotionC:
            there = await stageFoundMotion(shot)
        case .discussion, .discussionOpen:
            seek(to: (duration ?? 46) * 0.86)
            there = await waited(10) { self.discussionOffer != nil && self.paused == false }
            pinnedControls = true
            if shot == .discussionOpen {
                try? await Task.sleep(for: .seconds(1))
                openDiscussion()
                try? await Task.sleep(for: .seconds(1.5))
            }
        case .rollEnd, .rollNext:
            let first = episode?.number
            let length = duration ?? 60
            seek(to: length * 0.9)
            there = await waited(10) { self.position >= length * 0.9 + 0.3 }
            if shot == .rollNext { control(.playNext) } else { seek(to: length - 0.5) }
            there = await waited(60) {
                self.episode?.number != nil && self.episode?.number != first && self.hasPicture && self.position >= 4
            } && there
            togglePause()
            store.loadEpisodes(item.id)
            _ = await waited(10) { store.titles.episodes[item.id]?.isEmpty == false }
            try? await Task.sleep(for: .seconds(1))
            pinnedControls = true
            panelShot = PanelShot(tab: .episodes)
            requestMenu(.episodes)
            try? await Task.sleep(for: .seconds(1.5))
            Self.note(.info, "shot: rolled from \(first ?? "?") to \(episode?.number ?? "?") at \(position)")
        case .stillWatching:
            seek(to: 33)
            there = await waited(10) { self.position >= 33.5 }
            askStillWatching()
            togglePause()
            there = await waited(10) { self.paused } && there
        case .stall:
            seek(to: 33)
            there = await waited(10) { self.position >= 33.5 }
            if let playback { apply(.playerUi(playback: playback, ui: .stall(seconds: 9))) }
            hideControls()
        case .buffering:
            seek(to: 33)
            there = await waited(10) { self.position >= 33.5 }
            bufferForShot()
            hideControls()
        case .scrubbing:
            seek(to: 24)
            there = await waited(10) { self.position >= 24.5 }
            // The finger held over the line, slowed to half speed: never let go.
            scrub(to: 9, pace: 0.5)
            there = await waited(10) { self.preview.ready } && there
        case .stats, .statsHidden:
            seek(to: 31)
            there = await waited(10) { self.position >= 31.5 }
            showStats(true)
            there = await waited(10) { self.statsWaitingSince == nil && self.statsPanel != nil } && there
            if shot == .stats { pinnedControls = true } else { hideControls() }
        case .statsWaiting:
            stageStats(playerStatsFixture(state: .waiting), waited: .seconds(5))
        case .statsStream, .statsBuffering, .statsHdr, .statsPaused, .statsCopied, .statsTorrent:
            seek(to: 31)
            there = await waited(10) { self.position >= 31.5 }
            let fixture: StatsFixture = switch shot {
            case .statsBuffering: .buffering
            case .statsHdr: .hdr
            case .statsPaused: .paused
            case .statsTorrent: .torrent
            default: .playing
            }
            if shot == .statsPaused {
                togglePause()
                pinnedControls = true
            } else if shot == .statsBuffering {
                bufferForShot()
                hideControls()
            } else {
                hideControls()
            }
            stageStats(playerStatsFixture(state: fixture), copied: shot == .statsCopied)
        case .pictureInPicture:
            seek(to: 31)
            there = await waited(10) { self.position >= 31.5 }
            togglePictureInPicture()
            there = await waited(10) { self.pictureInPicturePhase == .active } && there
            // The floating window's first frames at its own size.
            try? await Task.sleep(for: .seconds(1.5))
        }
        // The fades.
        try? await Task.sleep(for: .milliseconds(700))
        return there
    }

    /// The board's motion prototypes A to C over the playing episode, with the times in the clip
    /// (opening 10 to 28 s). A: Skip opening is pressed, playback lands, and 3 s later the card
    /// arrives. B: Yes, and the answer crossfades in the card. C: Adjust opens the review, which
    /// plays the edges. The script starts 1.5 s after the scene is up.
    private func stageFoundMotion(_ shot: PlayerShot) async -> Bool {
        guard let playback else { return false }
        holdsPromptsForShot = true
        let ask = SkipPrompt.foundEdges(kind: .opening, episode: 3)
        var there = true
        switch shot {
        case .foundMotionA:
            seek(to: 8.5)
            there = await waited(10) { abs(self.position - 8.5) < 1.5 }
            apply(.playerTimeline(playback: playback, marks: [TimelineMark(kind: .opening, start: 10, end: 28, origin: .found)]))
            apply(.playerUi(playback: playback, ui: .skip(kind: .opening, to: 28)))
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(1.5 + 0.6))
                self.seek(to: 28)
                self.apply(.playerUi(playback: playback, ui: .skipCleared))
                try? await Task.sleep(for: .seconds(3))
                self.apply(.playerSkipPrompt(playback: playback, prompt: ask))
            }
        case .foundMotionB:
            seek(to: 30)
            there = await waited(10) { abs(self.position - 30) < 1.5 }
            apply(.playerUi(playback: playback, ui: .skipCleared))
            apply(.playerSkipPrompt(playback: playback, prompt: ask))
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(1.5 + 1))
                self.apply(.playerSkipPrompt(playback: playback, prompt: .foundSaved(kind: .opening, episode: 3)))
                try? await Task.sleep(for: .seconds(4))
                self.apply(.playerSkipPrompt(playback: playback, prompt: nil))
            }
        default:
            seek(to: 30)
            there = await waited(10) { abs(self.position - 30) < 1.5 }
            apply(.playerTimeline(playback: playback, marks: [TimelineMark(kind: .opening, start: 10, end: 28, origin: .found)]))
            apply(.playerUi(playback: playback, ui: .skipCleared))
            apply(.playerSkipPrompt(playback: playback, prompt: ask))
            let review = foundSkipScene(state: .review).mark
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(1.5 + 1))
                self.apply(.playerSkipPrompt(playback: playback, prompt: nil))
                if var view = review {
                    view.start = 10
                    view.end = 28
                    view.length = 18
                    self.apply(.playerSkipMark(playback: playback, view: view))
                }
                self.seek(to: 7)
            }
        }
        return there
    }

    /// A found times' fixture over the playing episode. The scene's 1:31 to 3:00 opening lies
    /// beyond the clip, so its times are moved into it: the opening to 10 to 28 s, the ending
    /// to 40 to 52 s, and the playhead with them.
    private func stageFound(_ shot: PlayerShot) async -> Bool {
        guard let state = shot.found, let playback else { return false }
        let scene = foundSkipScene(state: state)
        func fit(_ t: Double) -> Double {
            switch t {
            case ..<91: max(0, 10 - (91 - t) * 0.2)
            case ..<180: 10 + (t - 91) * 18 / 89
            case ..<1290: 28 + (t - 180) * 12 / 1110
            default: 40 + (t - 1290) * 12 / 89
            }
        }
        seek(to: fit(scene.position))
        var there = await waited(10) { abs(self.position - fit(scene.position)) < 1.5 }
        holdsPromptsForShot = true
        // The paused panel is the board's episode with nothing found yet.
        apply(.playerTimeline(playback: playback, marks: (scene.paused != nil ? [] : scene.marks).map {
            TimelineMark(kind: $0.kind, start: fit($0.start), end: fit($0.end), origin: $0.origin)
        }))
        // The playing episode's own skip offer is not the scene's.
        if scene.ui.isEmpty { apply(.playerUi(playback: playback, ui: .skipCleared)) }
        if scene.paused != nil { skipFindPause = { scene.paused } }
        for ui in scene.ui {
            switch ui {
            case .skip(let kind, let to): apply(.playerUi(playback: playback, ui: .skip(kind: kind, to: fit(to))))
            case .autoSkipped(let kind, let undoTo): apply(.playerUi(playback: playback, ui: .autoSkipped(kind: kind, undoTo: fit(undoTo))))
            default: apply(.playerUi(playback: playback, ui: ui))
            }
        }
        if var view = scene.mark {
            view.start = view.start.map(fit)
            view.end = view.end.map(fit)
            view.length = (view.end ?? 0) - (view.start ?? 0)
            apply(.playerSkipMark(playback: playback, view: view))
        }
        if let prompt = scene.prompt { apply(.playerSkipPrompt(playback: playback, prompt: prompt)) }
        if scene.panel { toggleSkipTimes() }
        if scene.controls { pinnedControls = true } else { hideControls() }
        if scene.mark != nil || scene.panel || scene.controls { togglePause() }
        there = await waited(10) { self.paused == (scene.mark != nil || scene.panel || scene.controls) } && there
        return there
    }

    /// Out of Picture in Picture by the player's own toggle, 10 s after it is in it (within
    /// `seconds`), as the floating window's return button does: whether the picture came back
    /// into the player on the same playback within 10 s. For apple/scripts/pip-check.sh, which
    /// cannot press the window's buttons in the Simulator, and shoots the window meanwhile.
    public func returnFromPictureInPicture(within seconds: Int) async -> Bool {
        guard await waited(seconds, { self.pictureInPicturePhase == .active }) else { return false }
        try? await Task.sleep(for: .seconds(10))
        guard pictureInPicturePhase == .active else { return false }
        togglePictureInPicture()
        return await waited(10) { self.pictureInPicturePhase == .inline && self.inMainWindow && self.hasPicture }
    }

    /// Round and round Part A (20–42 s), from 22 s to 40 s: the episode is a minute long, so a
    /// click test that started at 31 s would otherwise meet Up Next at 42 s and the next episode
    /// ten seconds later, and a click made while that one starts does nothing.
    private func loopPartA() {
        loop(from: 22, to: 40)
    }

    func waited(_ seconds: Int, _ condition: @MainActor () -> Bool) async -> Bool {
        let deadline = ContinuousClock.now + .seconds(seconds)
        while !condition() {
            guard ContinuousClock.now < deadline else { return false }
            try? await Task.sleep(for: .milliseconds(50))
        }
        return true
    }
}
#endif
