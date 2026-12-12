// The player the app hosts for the engine: its ops carried out on mpv, mpv's events reported back,
// and what the player's screens show. After Apple's PlayerModel.swift, on main's hosted.rs.

package app.kaeri.player

import app.kaeri.i18n.Strings
import android.content.Context
import android.util.Log
import android.view.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import app.kaeri.engine.core.AnilistId
import app.kaeri.engine.model.PrivateTitle
import app.kaeri.engine.model.Command
import app.kaeri.engine.model.Ending
import app.kaeri.engine.model.Event
import app.kaeri.engine.ffi.mpvSubtitleOptions
import app.kaeri.engine.model.NoticeKind
import app.kaeri.engine.model.SubtitleStyle
import app.kaeri.engine.model.SystemCaptionStyle
import app.kaeri.engine.model.PlayerChoice
import app.kaeri.engine.model.PlayerCommand
import app.kaeri.engine.model.PlayerEnd
import app.kaeri.engine.model.PlayerOp
import app.kaeri.engine.model.PlayerReport
import app.kaeri.engine.model.PlayerStats
import app.kaeri.engine.model.StatsAbout
import app.kaeri.engine.model.StatsFixture
import app.kaeri.engine.model.PlayerUi
import app.kaeri.engine.model.SkipEdge
import app.kaeri.engine.model.SkipKind
import app.kaeri.engine.model.SkipMarkStep
import app.kaeri.engine.model.SkipMarkView
import app.kaeri.engine.model.SkipPrompt
import app.kaeri.engine.model.TimeRange
import app.kaeri.engine.model.TimelineMark
import app.kaeri.engine.core.SourceCandidate
import app.kaeri.engine.model.TrackKind
import app.kaeri.store.text

/** The screen the player is on: its size in pixels, its density and refresh rate. */
data class DisplayInfo(val width: Int, val height: Int, val scale: Double, val refreshHz: Double?)

/** What the device runs on, for the engine's upscaling. */
data class PowerState(val onBattery: Boolean, val lowPower: Boolean)

/**
 * The app's one player, for the life of the process: the activity only lends it a surface, so a
 * rotation, a fold or Picture in Picture never touches mpv (the spike's AS9). Every call is made
 * on the main thread.
 *
 * - The engine's `PlayerOps` run on mpv in order, one op to one call, on a coroutine of their own
 *   that awaits each: nothing waits on mpv from the main thread.
 * - mpv's events become the engine's `PlayerReport`s, for the playback whose file mpv has: a `Load`
 *   belongs to its playback from mpv's `start-file` on, and what comes before it to the playback
 *   before.
 * - `Quit`, and the viewer closing the player, report `Ended { Quit }` and then `Closed`; `Close`
 *   says nothing. Either way mpv shuts down, and every op after it for those playbacks is refused,
 *   until the engine opens a player again.
 * - The engine's `PlayerUi` is kept here until it says otherwise, with the cards' timing: the Up
 *   Next countdown runs on the playhead from `ending_at`, and sends `PlayNext` at zero.
 * - A file that loads but shows no picture while mpv is not waiting for data is a hardware decoder
 *   that stalled: mpv decodes in software from then on (the spike's AS5).
 *
 * @param send hands the engine a command.
 * @param backend makes the mpv for each player opened.
 * @param scope the main thread's, for as long as the process.
 * @param now the clock the cards and the starting screen keep time by, in milliseconds: the
 *   system's, or in the fixtures flavour a still shot's held clock ([PlayerTime]).
 */
class PlayerModel(
    private val send: (Command) -> Unit,
    private val backend: () -> PlayerBackend,
    private val scope: CoroutineScope,
    private val now: () -> Long = PlayerTime::now,
    private val power: () -> PowerState = { PowerState(onBattery = false, lowPower = false) },
    /** The hardware decoding mpv starts with: none in the emulator (AS5). */
    private val hwdec: String = MpvSetup.defaultHwdec,
    /**
     * The screen the player is on, as the window has it before any surface: said as the player
     * opens, so the engine's first upscaling chain is chosen for it, and no compute shaders on
     * GLES, rather than stepped down from a guess a moment later.
     */
    private val display: () -> DisplayInfo? = { null },
    /** The system's caption style as it is now, or null while captions are off; a made-up one in the tests. */
    private val systemCaptionStyle: () -> SystemCaptionStyle? = { null },
    /** The app's, for the few notices the player words itself: a switch that landed while the panel was closed. */
    private val context: Context? = null,
) {
    // Wiring

    private var mpv: PlayerBackend? = null
    private var work: Channel<Work>? = null
    private var worker: Job? = null
    private var ticker: Job? = null
    private var watchdog: Job? = null

    /** What the session player and the notification follow: called when what they show changes. */
    var onSessionChange: (() -> Unit)? = null

    private sealed interface Work {
        data class Call(val call: MpvCall) : Work
        /**
         * Copy the picture on screen for hold [serial], before the switch's load clears it; at the
         * file's end only once mpv's last frames have shown ([settle]).
         */
        data class Hold(val serial: Int, val settle: Boolean = false) : Work
        /** Copy the picture near the file's end, for a roll that comes after the file is gone. */
        data class EndFrame(val file: Int) : Work
    }

    // The player

    /** Whether the player is up: from the playback staged, or the engine's Open, until it closes. */
    var isPresented by mutableStateOf(false)
        private set

    /** Whether there is an mpv now, to draw into the surface. */
    var hasMpv by mutableStateOf(false)
        private set

    /** The window fills the screen: the engine's Open and its cycles. A phone's player always does. */
    var fullScreen by mutableStateOf(false)
        private set

    /** The newest playback the engine has spoken of, whose file the player shows or is opening. */
    var playback by mutableStateOf<ULong?>(null)
        private set

    /** The playback whose Open made this player. */
    private var opened: ULong? = null

    /** Loads sent to mpv whose files have not started, oldest first. */
    private val loads = ArrayDeque<PendingLoad>()

    /** A `START_FILE` read before its load's answer named the entry it is for. */
    private var startedEarly: Long? = null

    /** A first frame came while [startedEarly] waited: it is the file's, once the start is matched. */
    private var restartedEarly = false

    /** The playback whose file mpv has now. */
    private var current: ULong? by mutableStateOf(null)

    /** What each playback's Load opened, for the seek preview and for opening it again. */
    private val sources = mutableMapOf<ULong, MpvCall.Load>()

    /** Where previews are read from instead of the stream, when the engine says so. */
    var thumbnails by mutableStateOf<String?>(null)
        private set

    /** Every playback up to this one is over: its ops are refused. */
    private var closedThrough: ULong? = null

    /**
     * The viewer closed the player: every op is refused until the engine stages a playback again,
     * so one it was still finding cannot bring the player back up.
     */
    private var closedByViewer = false

    /** The app's window was finished (Back, a swipe away) and no new one has started. */
    private var windowFinished = false

    /**
     * The app asked the engine to play, and the player is not up yet: Back now is the viewer
     * leaving before it opened, which [backBeforeShown] takes, as the player's own screen is not
     * there to.
     */
    var playAsked by mutableStateOf(false)
        private set
    private var askedWait: kotlinx.coroutines.Job? = null

    /**
     * A playback has been staged that has said nothing yet: the one on screen, if any, is older,
     * and stopping is for the staged one, which only a Stop for whatever plays reaches.
     */
    private var stagedAhead = false

    /** The playbacks the engine has been told this player closed for. */
    private val closedSaid = mutableSetOf<ULong>()

    /** The hardware decoding the mpv now open started with, or was moved to. */
    var decoding by mutableStateOf(hwdec)
        private set

    /** The last value set of each property, and the shaders, to set again on an mpv opened in its place. */
    private val settings = linkedMapOf<String, MpvCall>()

    // The surface

    private var surface: Surface? = null
    private var surfaceSize: Pair<Int, Int>? = null
    private val surfaced = MutableStateFlow(false)

    /**
     * Bumped when the surface has to be made again: an mpv whose decoder stalled holds the one
     * there is, and a new SurfaceView gives the next mpv its own.
     */
    var surfaceGeneration by mutableIntStateOf(0)
        private set

    // What the engine says

    var staged by mutableStateOf<StagedPlayback?>(null)
        private set

    /** Whether private mode is on: the engine says it as it changes, and once as it starts. */
    var privateMode by mutableStateOf(false)
        private set

    /** Whether the show staged last is always private on this device. */
    var stagedAlwaysPrivate by mutableStateOf(false)
        private set

    /**
     * Whether this playback is private: the top bar says Private, and the system's media controls
     * say only "Playing in Kaeri", with no title, episode or art.
     */
    val playsPrivately: Boolean
        get() = privateMode || stagedAlwaysPrivate
    var starting by mutableStateOf<StartingScreen?>(null)
        private set

    /** The title playing or about to, kept past the start screen, so the Episodes panel can look its table up. */
    var titleOnScreen by mutableStateOf<AnilistId?>(null)
        private set
    var episode by mutableStateOf<EpisodeOnScreen?>(null)
        private set
    var menus by mutableStateOf<PlayerMenus?>(null)
        private set
    var skip by mutableStateOf<SkipOffer?>(null)
        private set
    var undo by mutableStateOf<UndoOffer?>(null)
        private set

    /** The marking bar as the engine says it, `null` while it is closed. */
    var marking by mutableStateOf<SkipMarkView?>(null)
        private set

    /** The prompt about the skip times on the video: Was that the opening, Wrong times. */
    var skipPrompt by mutableStateOf<SkipPromptOffer?>(null)
        private set

    /** The question asked on the first Save: share the times with AniSkip. */
    var asksToShare by mutableStateOf(false)
        private set
    var upNext by mutableStateOf<UpNextCard?>(null)
        private set
    var stall by mutableStateOf<StallCard?>(null)
        private set
    var resume by mutableStateOf<ResumeNote?>(null)
        private set

    /**
     * The next playback starts from the beginning, wherever it was left: "Play from the start". The
     * engine opens it at its resume point and says so, and this seeks back once the file is in.
     */
    private var fromStart = false
    private var startOverOnLoad = false

    /** The next playback starts from the beginning: call before asking the engine to play it. */
    fun playFromStart() {
        fromStart = true
    }
    /** What was done to the skip times, said once on the video. */
    var skipNotice by mutableStateOf<SkipNoticeOffer?>(null)
        private set

    var alert by mutableStateOf<PlayerAlert?>(null)
        private set
    var upscaler by mutableStateOf<String?>(null)
        private set
    var hdr by mutableStateOf<String?>(null)
        private set

    /** The playback never played: "Couldn't play episode 7", with Choose source and Close. */
    var failure by mutableStateOf<PlaybackFailure?>(null)
        private set

    /** What the start is doing, from the play being staged until its first frame. */
    var progress by mutableStateOf<StartProgress?>(null)
        private set

    /** Whether the device has no network, as the engine last said. */
    var offline by mutableStateOf(false)
        private set

    /** The engine's last alert since this episode began to start: why, should it never play. */
    private var failedWith: String? = null
    private var failedMsg: app.kaeri.engine.model.Msg? = null

    /** The viewer asked for the episode's releases; [sourceChoices] is null until they come. */
    var choosingSource by mutableStateOf(false)
        private set
    var sourceChoices by mutableStateOf<List<SourceCandidate>?>(null)
        private set

    /** With no release listed, what each source said, by the name it goes by. */
    var sourceMisses by mutableStateOf<List<app.kaeri.engine.model.MissedListing>>(emptyList())
        private set

    /** The player closed before a frame: waiting for the engine to say whether it failed. */
    private var verdictPending = false

    /** "Still watching?": the episodes rolled on in a row with nobody there, which pauses. */
    var stillWatching by mutableStateOf(false)
        private set

    /** Skips the viewer has taken, for the haptic that answers each. */
    var skipsTaken by mutableIntStateOf(0)
        private set

    /** After how many episodes in a row with nobody there it asks, as the engine last said: `0` is never. */
    var stillWatchingAfter by mutableIntStateOf(PlayerTiming.STILL_WATCHING_AFTER)
        private set

    /** Keep waiting was answered: no stall card until this stall ends. */
    private var stallWaived = false

    // What mpv says

    /** The playhead, to a quarter of a second: what the screens read. */
    var position by mutableStateOf(0.0)
        private set

    /** The playhead as mpv last said it. */
    var playhead = 0.0
        private set
    var duration by mutableStateOf<Double?>(null)
        private set

    /** How often this file's length changed: a stream that grows as it is read never settles. */
    private var durationChanges = 0

    /** The playhead went past this file's length, so the length is not the file's end. */
    private var passedDuration = false

    /**
     * The length Up Next counts from: none once it has kept changing, or the playhead has passed
     * it, so a stream that grows as it is read never seems to be near its end.
     */
    private val knownDuration: Double?
        get() = duration.takeIf { durationChanges <= DURATION_CHANGES_MAX && !passedDuration }
    var paused by mutableStateOf(false)
        private set
    /** The rate playing now: what mpv says. */
    var speed by mutableStateOf(1.0)
        private set
    /**
     * The speed the viewer chose: what the Speed list checks and a held 2× goes back to. In a room
     * the drift nudge plays at 1.05× or 0.95× for a few seconds to close a gap, then 1×; that rate
     * shows in [speed] but nobody chose it, so it never lands here.
     */
    var chosenSpeed by mutableStateOf(1.0)
        private set
    var volume by mutableStateOf(100.0)
        private set
    var chapters by mutableStateOf<List<Chapter>>(emptyList())
        private set

    /**
     * The openings and endings the engine marked, once it has said; until then the file's
     * chapters stand in. They are the times skipping uses.
     */
    var timeline by mutableStateOf<List<TimelineMark>?>(null)
        private set

    /** What the player holds of the file, in seconds of it, as the engine last said. */
    var buffered by mutableStateOf<List<TimeRange>>(emptyList())
        private set
    var tracks by mutableStateOf<List<Track>>(emptyList())
        private set
    var audioTrack by mutableStateOf<Long?>(null)
        private set
    var subtitleTrack by mutableStateOf<Long?>(null)
        private set

    /** mpv is waiting for data, since then. */
    var bufferingSince by mutableStateOf<Long?>(null)
        private set

    /** The file playing has put a picture up. */
    var hasPicture by mutableStateOf(false)
        private set

    /** The video's aspect, width over height, once mpv knows it. */
    var aspect by mutableStateOf<Double?>(null)
        private set

    /**
     * Stats for nerds' short lines as the engine last said them, for the TV's Info panel: "1080p ·
     * HEVC 10-bit · hardware decoding", the source, the dropped frames and the upscaling. Empty
     * until the engine knows the picture.
     */
    var statsSummary by mutableStateOf<List<String>>(emptyList())
        private set

    // Stats for nerds

    /** Stats for nerds is up: remembered while the app runs, so every playback after opens with it. */
    var statsShown by mutableStateOf(false)
        private set

    /** The panel's stats as the engine last said them while it was up. */
    var stats by mutableStateOf<PlayerStats?>(null)
        private set

    /** Since when the panel has had no file's figures, while it has none: opened, or a file started, before the file opened. */
    var statsWaitingSince by mutableStateOf<Long?>(null)
        private set

    /** When Copy stats last put the lines on the clipboard, for "Copied". */
    var statsCopiedAt by mutableStateOf<Long?>(null)
        private set

    /** Puts Copy stats' lines on the clipboard: the system's, set by the screen, or the tests' own. */
    var copyText: (String) -> Unit = {}

    /** The app, the system and the device, for Copy stats. */
    var statsAbout: () -> StatsAbout = { StatsAbout(appVersion = "", system = "", device = "") }

    // The viewer

    /** Now, a few times a second while the player is up: what the cards' timing reads. */
    var clock by mutableLongStateOf(now())
        private set

    /** The last tap, drag or key: the controls hide a while after it. */
    var lastInput by mutableLongStateOf(now())
        private set

    /** What keeps the controls up: scrubbing, a sheet open, TalkBack. */
    var holds by mutableStateOf<Set<String>>(emptySet())
        private set

    /** Scrubbing, at this time: the seek line follows the finger, not mpv. */
    var scrubbing by mutableStateOf<Double?>(null)
        private set
    private var scrubSent: Double? = null

    /** Episodes rolled on in a row since the viewer last did anything. */
    var rolledOn = 0
        private set
    private var rollPending = false

    /** PlayNext went, or the engine rolled on by itself: the next staged play is a roll-on. */
    private var rollingOn = false

    /**
     * A roll-on's start: until here only the ground shows and the starting screen waits, so a next
     * episode warmed during the ending goes from the ground straight to its picture (the waiting
     * rule). Null for every other start, which shows the starting screen at once.
     */
    var rollOnQuietUntil by mutableStateOf<Long?>(null)
        private set

    /** The model's clock, for the starting screen's waits. */
    internal fun elapsed(): Long = now()

    /**
     * TalkBack or Switch Access is on: the controls stay up, Up Next waits for the viewer rather
     * than counting down, and the skip stays at full strength (T4, T5).
     */
    var assisted by mutableStateOf(false)

    /**
     * How long a note stays, for the system's accessibility timeout: the given milliseconds, or
     * longer. The note with a button also stays past its playback seconds while [assisted].
     */
    var noticeMillis: (Long) -> Long = { it }

    /** The title's art, from the starting screen, for the media session: the cover, and the banner. */
    var coverUrl by mutableStateOf<String?>(null)
        private set
    var bannerUrl by mutableStateOf<String?>(null)
        private set

    /**
     * The activity is in Picture in Picture, or on its way into it: the window shows the video
     * alone, and the cards, the controls and the sheets are not drawn.
     */
    var inPip by mutableStateOf(false)

    /** The app is in the background, playing audio only. */
    var background = false
        private set

    // The engine's events

    /** One of the engine's events: the player's ops and interface, and the playback around them. */
    fun apply(event: Event) {
        when (event) {
            is Event.PlayerOps -> for (op in event.ops) apply(op, event.playback)
            is Event.PlayerUi -> apply(event.ui, event.playback)
            is Event.PlayerTimeline -> if (accepts(event.playback)) timeline = event.marks
            is Event.PlayerSkipMark -> if (accepts(event.playback)) {
                marking = event.view
                if (event.view != null) poke()
            }
            is Event.PlayerSkipPrompt -> if (accepts(event.playback)) {
                val prompt = event.prompt
                // Said in the log, so a card that never showed can be told from one never sent.
                when {
                    prompt != null -> note("#${event.playback} skip card shown: ${logName(prompt)}")
                    skipPrompt != null -> note("#${event.playback} skip card gone: ${logName(skipPrompt!!.prompt)}")
                }
                asksToShare = prompt == SkipPrompt.Share
                skipPrompt = prompt?.takeIf { it != SkipPrompt.Share }?.let { SkipPromptOffer(it, now()) }
                promptHeld = 0L
            }
            is Event.PlayerSkipNotice -> if (accepts(event.playback)) skipNotice = SkipNoticeOffer(event.notice, now())
            is Event.PlayerBuffered -> if (accepts(event.playback)) buffered = event.ranges
            is Event.PlaybackStaged -> {
                if (windowFinished) {
                    // Back (or a swipe away) beat the engine to it: nobody is here to watch it.
                    note("#${event.id} refused: the app closed before the player opened")
                    closedByViewer = true
                    send(Command.Player(PlayerCommand.Stop))
                    return
                }
                notAsked()
                closedByViewer = false
                stagedAhead = true
                failure = null
                failedWith = null
                failedMsg = null
                choosingSource = false
                sourceChoices = null
                verdictPending = false
                // A play staged anew, as the episode started again in the other version is when
                // nothing played yet: no switch of it is on its way.
                versionSwitch = null
                if (staged?.id != event.id || staged?.episode != event.episode) panelEpisodeChanged()
                staged = StagedPlayback(event.id, event.title, event.episode, event.episodeTitle)
                stagedAlwaysPrivate = event.alwaysPrivate
                titleOnScreen = event.id
                // Said again for a play already starting, it changes nothing.
                val again = progress?.let { it.id == event.id && it.episode == event.episode } == true
                if (!again) {
                    progress = StartProgress(event.id, event.episode, now(), event.resume)
                    rollOnQuietUntil = if (rollingOn) now() + RollOnStart.QUIET else null
                    // A roll staged into a player still up (the room's Up next) keeps its last frame too.
                    if (rollingOn || inRoom || upNext?.played == true) holdForRoll()
                }
                rollingOn = false
                present()
                changed()
            }
            is Event.PlaybackEnded -> when {
                // Not when the viewer sought into the ending: someone was there.
                event.rollingOn -> {
                    rollPending = upNext?.sought != true
                    rollingOn = true
                    holdForRoll()
                }
                mpv == null && event.ending == Ending.Failed && isPresented && startingEpisode != null -> {
                    // It never played: no stream was found, or none showed a frame. Say so where the
                    // viewer is looking, with another source to choose, rather than vanish.
                    verdictPending = false
                    val told = event.failure
                    failure = PlaybackFailure(
                        staged?.id, startingEpisode!!, failedWith?.let(PlaybackFailure::reason), told?.text ?: failedMsg,
                        why = told?.why, trail = progress, endedAt = now(), asked = told?.asked.orEmpty(),
                        unreached = told?.unreached.orEmpty(), heldBack = told?.heldBack.orEmpty(),
                    )
                    progress = null
                    failedWith = null
                    failedMsg = null
                    // A roll's held frame goes under the failure as it comes up, as any start's would.
                    if (rollHeld) releaseHold(fade = true)
                    // A release build's logcat says why too, as the engine's own log is the app's.
                    note("couldn't play episode ${failure?.episode}" + (failure?.reason?.let { ": $it" } ?: ""))
                }
                mpv == null -> {
                    // Nothing was opened for it, or it played elsewhere, or it is simply over.
                    verdictPending = false
                    dismiss()
                }
            }
            // Every source's row while the Sources tab asks, whole each time one changes.
            is Event.SourcesProgress -> panelReleases?.let {
                if (it.id == event.id && it.episode == event.episode) {
                    val now = now()
                    panelReleases = it.said(event.rows, now)
                    clock = now
                }
            }
            // No source was asked: why, in place of the rows, and the loading ends.
            is Event.SourcesFailed -> panelReleases?.let {
                if (it.id == event.id && it.episode == event.episode) {
                    panelReleases = it.copy(failed = event.why)
                    clock = now()
                }
            }
            is Event.Sources -> {
                panelReleases?.let { if (it.id == event.id && it.episode == event.episode) panelReleases = it.copy(candidates = event.candidates) }
                if (choosingSource) {
                    sourceChoices = event.candidates
                    sourceMisses = event.missed
                }
            }
            is Event.PlayerSwitch -> if (accepts(event.playback)) switched(event.state)
            // The summary the engine says as it changes, and the panel's rows while it is up.
            is Event.PlayerStats -> if (accepts(event.playback) && event.playback >= (playback ?: event.playback)) {
                statsSummary = event.stats.summary
                tookStats(event.stats)
            }
            // Copy stats' lines, as the engine words them.
            is Event.Clipboard -> if (statsShown) {
                copyText(event.text)
                statsCopiedAt = now()
                clock = now()
            }
            // The playback staged found nothing; the one before plays on.
            Event.PlaybackKept -> {
                starting = null
                progress = null
                rollingOn = false
                if (rollHeld) releaseHold(fade = true)
            }
            is Event.StartingStep -> {
                val step = event.step
                if (isPresented && step is app.kaeri.engine.model.StartStep.Found && staged?.let { it.id == event.id && it.episode == event.episode } == true) {
                    step.source?.let { startFound(it) }
                }
                progress = progress?.takeIf { it.id == event.id && it.episode == event.episode }?.heard(event.step, event.line, now()) ?: progress
            }
            is Event.Connectivity -> offline = event.offline
            is Event.Private -> if (privateMode != event.v1) {
                privateMode = event.v1
                changed()
            }
            is Event.AlwaysPrivate -> {
                val title = event.title
                if (title is PrivateTitle.Show && title.id == staged?.id && stagedAlwaysPrivate != event.on) {
                    stagedAlwaysPrivate = event.on
                    changed()
                }
            }
            // The alerts that come while the player is up: the one before a failed ending says why.
            is Event.Toast -> if (event.v1.kind == NoticeKind.ALERT) {
                if (isPresented) {
                    failedWith = event.v1.text
                    failedMsg = event.v1.msg
                } else {
                    // The play asked for failed before it was staged: nothing is opening.
                    notAsked()
                }
            }
            else -> {}
        }
    }

    internal fun apply(op: PlayerOp, playback: ULong) {
        if (!accepts(playback)) {
            note("#$playback refused ${describe(op)}: ${if (closedByViewer) "the viewer closed the player" else "that playback is over"}")
            sayClosed(playback)
            return
        }
        enter(playback)
        if (loud(op)) note("#$playback ${describe(op)}")
        if (op is PlayerOp.Seek) restartCountdown(if (op.absolute) op.seconds else playhead + op.seconds)
        when (val step = HostedStep.of(op)) {
            is HostedStep.Open -> open(playback, step.fullScreen, step.speed, step.volume)
            is HostedStep.Call -> {
                if (mpv == null) {
                    note("#$playback refused ${describe(op)}: no player is open")
                    return
                }
                val call = step.call
                if (call is MpvCall.Load) {
                    // The next file plays, not paused as the roll left mpv.
                    thaw()
                    loads.addLast(PendingLoad(playback))
                    sources[playback] = call
                    hasPicture = false
                    timeline = null
                    buffered = emptyList()
                }
                if (call is MpvCall.Set) settings[call.property] = call
                if (call is MpvCall.Shaders) settings["glsl-shaders"] = call
                enqueue(call)
            }
            is HostedStep.FullScreen -> fullScreen = step.on ?: !fullScreen
            HostedStep.Quit -> close(reporting = true)
            // A file that never showed a frame may be a playback that failed: the starting screen
            // stays up for the engine's verdict, which follows the close.
            HostedStep.Close -> close(reporting = false, awaitingVerdict = !hasPicture)
        }
    }

    internal fun apply(ui: PlayerUi, playback: ULong) {
        if (!accepts(playback)) {
            sayClosed(playback)
            return
        }
        enter(playback)
        val now = now()
        when (ui) {
            is PlayerUi.Starting -> {
                note("#$playback starting episode ${ui.episode}")
                failedWith = null
                failedMsg = null
                // At the end the engine says the next episode is starting a moment before it says
                // the roll: the last frame is held from here, so the starting screen never shows
                // over it, not even for a frame with animations off (U1).
                if (endSaid && hasPicture) holdForRoll()
                starting = StartingScreen(playback, ui.id, ui.title, ui.episode, ui.episodeTitle, ui.coverUrl, ui.bannerUrl, now)
                ui.id?.let { titleOnScreen = it }
                ui.coverUrl?.let { coverUrl = it }
                ui.bannerUrl?.let { bannerUrl = it }
                present()
                changed()
            }
            is PlayerUi.Episode -> {
                episode = EpisodeOnScreen(ui.number, ui.label, ui.title, ui.show, ui.translation)
                changed()
            }
            is PlayerUi.Menus -> menus = PlayerMenus(ui.episodes, ui.sources, ui.translation, ui.upscaling, ui.toneMapping, ui.nightMode)
            is PlayerUi.Skip -> skip = SkipOffer(ui.kind, ui.to, now)
            PlayerUi.SkipCleared -> skip = null
            is PlayerUi.AutoSkipped -> undo = UndoOffer(ui.kind, ui.undoTo, from = null, since = now)
            is PlayerUi.UpNext -> {
                note("#$playback up next: episode ${ui.next.number}, auto ${ui.auto}, from ${ui.endingAt ?: "near the end"}, ${ui.countdown} s")
                stillWatchingAfter = ui.stillWatchingAfter.toInt()
                val before = upNext
                upNextFor = playback
                upNext = UpNextCard(
                    ui.next, ui.auto, ui.endingAt, ui.countdown.toDouble(), ui.stillWatchingAfter.toInt(),
                    cancelled = before?.next?.number == ui.next.number && before.cancelled,
                    played = before?.next?.number == ui.next.number && before.played,
                    restartedAt = before?.takeIf { it.next.number == ui.next.number }?.restartedAt,
                    sought = before?.next?.number == ui.next.number && before.sought,
                )
            }
            PlayerUi.UpNextCleared -> upNext = null
            is PlayerUi.Stall -> {
                note("#$playback stalled ${ui.seconds} s${if (stallWaived) ", waived" else ""}")
                if (!stallWaived) stall = StallCard(ui.seconds.toLong(), now)
            }
            PlayerUi.StallCleared -> {
                stall = null
                stallWaived = false
            }
            is PlayerUi.Resumed -> if (fromStart) {
                fromStart = false
                startOverOnLoad = true
            } else {
                resume = ResumeNote(ui.position)
            }
            is PlayerUi.Picture -> {
                upscaler = ui.upscaler
                hdr = ui.hdr
            }
            is PlayerUi.Thumbnails -> thumbnails = ui.url
            is PlayerUi.Alert -> alert = PlayerAlert(ui.text, ui.kind, now)
        }
    }

    /**
     * Whether ops and interface for [playback] are still taken: not once it is over, nor any at all
     * once the viewer has closed the player, until a playback is staged again.
     */
    private fun accepts(playback: ULong): Boolean =
        !closedByViewer && (closedThrough?.let { playback > it } ?: true)

    /**
     * Tell the engine this player is closed for [playback], once: what it says to a player that is
     * gone is refused, and a playback that opened one here, as the next episode found after the
     * viewer closed it can, ends as closed rather than waiting on it.
     */
    private fun sayClosed(playback: ULong) {
        if (!closedSaid.add(playback)) return
        send(Command.PlayerReport(playback, PlayerReport.Closed))
    }

    /** The engine speaks of [playback]: a newer one starts with none of the last one's cards. */
    private fun enter(playback: ULong) {
        if (this.playback?.let { playback > it } == false) return
        this.playback = playback
        stagedAhead = false
        skip = null
        undo = null
        marking = null
        skipPrompt = null
        asksToShare = false
        skipNotice = null
        upNext = null
        stall = null
        stallWaived = false
        resume = null
        alert = null
        // The engine's player starts shut for a playback of its own: open it again, waiting.
        if (statsShown) {
            stats = null
            statsWaitingSince = now()
            control(PlayerCommand.Stats(true))
        }
        if (rollPending) {
            rollPending = false
            rolledOn += 1
        }
    }

    // Opening and closing

    private fun present() {
        if (isPresented) return
        isPresented = true
        clock = now()
        lastInput = clock
        startTicker()
        changed()
    }

    private fun open(playback: ULong, fullScreen: Boolean, speed: Double?, volume: Double?) {
        if (mpv == null) {
            opened = playback
            this.fullScreen = fullScreen
            start(hwdec)
            report(PlayerReport.Power(power().onBattery, power().lowPower))
            display()?.let(::surfaceDisplay)
        }
        speed?.let { enqueue(MpvCall.Set("speed", MpvValue.Real(it))) }
        volume?.let { enqueue(MpvCall.Set("volume", MpvValue.Real(it))) }
        // Opened with the app in the background: the audio alone until it comes back.
        if (background) enqueue(MpvCall.Set("vid", MpvValue.Text("no")))
        present()
    }

    /** A new mpv, decoding with [decoding], and the worker that carries out what is asked of it. */
    private fun start(decoding: String) {
        val mpv = try {
            backend()
        } catch (e: LinkageError) {
            // libmpv did not load: an Error, which the catches below would let through.
            Log.e(TAG, "the player library did not load: $e")
            failedToStart(e.message)
            return
        }
        this.mpv = mpv
        this.decoding = decoding
        hasMpv = true
        mpv.listener = { event -> handle(event, mpv) }
        val work = Channel<Work>(Channel.UNLIMITED)
        this.work = work
        worker = scope.launch {
            try {
                mpv.begin(decoding, captionOptions())
            } catch (e: Throwable) {
                // An early close cancels the start; that is not a failure to report.
                if (e is kotlinx.coroutines.CancellationException) throw e
                if (e !is Exception && e !is LinkageError) throw e
                Log.e(TAG, "mpv did not start: $e")
                failed(mpv, e.message)
                return@launch
            }
            note("mpv started, decoding with $decoding")
            surface?.let { surface ->
                mpv.attach(surface)
                surfaceSize?.let { (w, h) -> mpv.resize(w, h) }
            }
            for (item in work) {
                when (item) {
                    is Work.Hold -> took(if (item.settle) settledCopy() else copy(), item.serial)
                    is Work.EndFrame -> tookEnd(copy(), item.file)
                    is Work.Call -> try {
                        when (val call = if (item.call is MpvCall.Load) ready(item.call) else item.call) {
                            is MpvCall.Load -> loadedAs(mpv, mpv.load(call))
                            else -> mpv.perform(call).forEach(::report)
                        }
                    } catch (e: Exception) {
                        if (e is kotlinx.coroutines.CancellationException) throw e
                        Log.w(TAG, "mpv refused ${item.call::class.simpleName}: $e")
                        // A file that would not load leaves the starting screen waiting for ever.
                        if (item.call is MpvCall.Load) {
                            failed(mpv, e.message)
                            return@launch
                        }
                    }
                }
            }
        }
    }

    /**
     * A Load, once there is a surface to decode into: a MediaCodec opened before one is there
     * wedges mpv ("Both surface and native_window are NULL"), as mpv-android found. One that waits
     * longer than [PlayerTiming.SURFACE_WAIT] opens anyway, decoding in software.
     */
    private suspend fun ready(load: MpvCall.Load): MpvCall.Load {
        if (!zeroCopy(decoding) || surfaced.value || background) return load
        val came = withTimeoutOrNull(PlayerTiming.SURFACE_WAIT) { surfaced.first { it } }
        if (came != null) return load
        note("no surface to decode into yet: this file decodes in software")
        return load.copy(options = load.options + ("hwdec" to "no"))
    }

    /** Whether [hwdec] may decode into the surface itself, which needs one to be there. */
    private fun zeroCopy(hwdec: String): Boolean =
        hwdec.split(',').map(String::trim).any { it == "mediacodec" || it == "auto" || it == "yes" }

    /**
     * The viewer closed the player: its back arrow, the drag down, the back gesture.
     *
     * Nothing the engine says brings it back up until it stages another playback: a playback still
     * being found, the first or the next after Play now or an Episodes pick, is stopped, and should
     * its player open all the same, it is told the player closed.
     */
    fun viewerClosed() {
        input()
        closedByViewer = true
        if (failure != null) {
            // Nothing is playing: the screen only said so.
            dismiss()
            return
        }
        if (mpv == null) {
            if (isPresented) {
                // Nothing opened yet: stop what is being found.
                stopFinding()
                dismiss()
            }
            return
        }
        close(reporting = true)
        // The file on screen is closed; the next one staged since is still being found.
        if (stagedAhead) send(Command.Player(PlayerCommand.Stop))
    }

    /** The app's window is starting: a playback staged from now on has somewhere to show. */
    fun hostStarted() {
        windowFinished = false
    }

    /**
     * The app asked the engine to play. Until the engine stages it, or for
     * [PlayerTiming.ASKED_WAIT] should it never, Back stops it: see [backBeforeShown].
     */
    fun asked() {
        windowFinished = false
        playAsked = true
        askedWait?.cancel()
        askedWait = scope.launch {
            delay(PlayerTiming.ASKED_WAIT)
            playAsked = false
        }
    }

    /**
     * Back that no screen of the player's took: a Play asked for whose player is not up yet, or one
     * that came up a moment before its screen was drawn. A player that is up closes, as its own
     * Back does, and the app stays (true). One not up yet is stopped, and so is a playback staged
     * for it later, as the app goes behind (false): the Back is the system's then.
     * On Android 12 and later that Back does not finish the activity, so [hostFinished] never runs.
     */
    fun backBeforeShown(): Boolean {
        note("back before the player was drawn: ${if (isPresented) "closing it" else "stopping the play asked for"}")
        notAsked()
        if (isPresented) {
            viewerClosed()
            return true
        }
        hostFinished()
        return false
    }

    private fun notAsked() {
        playAsked = false
        askedWait?.cancel()
        askedWait = null
    }

    /**
     * The app's window was finished with nothing playing yet, say Back a moment after Play: what is
     * being found stops, and a playback staged after this is stopped too. With a file open the
     * audio goes on, as it does for Home.
     */
    fun hostFinished() {
        windowFinished = true
        if (mpv != null) return
        if (isPresented) viewerClosed() else send(Command.Player(PlayerCommand.Stop))
    }

    /**
     * Stop what the engine is finding for this player: aimed at the playback on screen, unless one
     * has been staged since that has said nothing yet. Aimed at the one before, a Stop would miss
     * it, so it goes to whatever plays, which is the one staged last.
     */
    private fun stopFinding() {
        if (stagedAhead || playback == null) send(Command.Player(PlayerCommand.Stop)) else control(PlayerCommand.Stop)
    }

    /** Close mpv and the player. [reporting]: say the file ended by quitting, and that the player closed, first. */
    private fun close(reporting: Boolean, awaitingVerdict: Boolean = false) {
        note(if (reporting) "closing: the file ended by quitting" else "closing: the playback is over")
        if (reporting) {
            report(PlayerReport.Ended(PlayerEnd.QUIT))
            report(PlayerReport.Closed)
        }
        teardown(awaitingVerdict)
    }

    /** mpv would not start, or went away by itself: the player is gone. */
    private fun failed(mpv: PlayerBackend, why: String? = null) {
        if (mpv !== this.mpv) return
        failedToStart(why)
    }

    /**
     * mpv could not start: the card says so where the viewer is looking, set before the player
     * comes down, with the way on, rather than a flash and a close.
     */
    private fun failedToStart(why: String?) {
        val episode = startingEpisode
        val card = if (isPresented && episode != null) PlaybackFailure(staged?.id, episode, why?.let(PlaybackFailure::reason)) else null
        report(PlayerReport.Closed)
        teardown(showing = card != null)
        if (card != null) {
            starting = null
            progress = null
            failure = card
            if (rollHeld) releaseHold(fade = true)
            changed()
        }
    }

    private fun stopMpv() {
        watchdog?.cancel()
        watchdog = null
        work?.close()
        work = null
        worker?.cancel()
        worker = null
        mpv?.let { gone ->
            gone.listener = null
            scope.launch { withContext(NonCancellable) { gone.end() } }
        }
        mpv = null
        hasMpv = false
    }

    private fun teardown(awaitingVerdict: Boolean = false, showing: Boolean = false) {
        stopMpv()
        // mpv is gone with its pause; the next one starts unpaused.
        rollFrozen = false
        thawedAt = null
        endSaid = false
        flowWait?.cancel()
        flowWait = null
        closedThrough = listOfNotNull(playback, current, opened, loads.maxOfOrNull { it.playback }).maxOrNull()
        opened = null
        current = null
        loads.clear()
        startedEarly = null
        restartedEarly = false
        sources.clear()
        startOverOnLoad = false
        settings.clear()
        thumbnails = null
        // The failure card goes up in its place, and stays until the viewer closes it.
        if (showing) return
        if (!awaitingVerdict || !isPresented) {
            dismiss()
            return
        }
        // mpv is gone; the screen waits a moment for how the playback ended.
        verdictPending = true
        scope.launch {
            delay(PlayerTiming.VERDICT_WAIT)
            if (verdictPending) {
                verdictPending = false
                dismiss()
            }
        }
    }

    /** The player comes down, with everything it showed. */
    private fun dismiss() {
        isPresented = false
        stats = null
        statsWaitingSince = null
        statsCopiedAt = null
        failure = null
        failedWith = null
        failedMsg = null
        choosingSource = false
        sourceChoices = null
        verdictPending = false
        fullScreen = false
        staged = null
        starting = null
        rollingOn = false
        rollOnQuietUntil = null
        titleOnScreen = null
        progress = null
        panelEpisodeChanged()
        playingSource = null
        panelOpen = false
        releaseHold(fade = false)
        episode = null
        menus = null
        skip = null
        undo = null
        marking = null
        skipPrompt = null
        asksToShare = false
        skipNotice = null
        upNext = null
        stall = null
        resume = null
        alert = null
        stillWatching = false
        coverUrl = null
        bannerUrl = null
        timeline = null
        resetFile()
        ticker?.cancel()
        ticker = null
        holds = emptySet()
        scrubbing = null
        changed()
    }

    private fun resetFile() {
        fileEnded = false
        endSaid = false
        endFile += 1
        endFrame = null
        // A switch loads the episode again where it was: the seek line stays there meanwhile.
        position = if (holding) holdAt ?: 0.0 else 0.0
        playhead = position
        if (!holding) duration = null
        durationChanges = 0
        passedDuration = false
        paused = false
        chapters = emptyList()
        buffered = emptyList()
        tracks = emptyList()
        audioTrack = null
        subtitleTrack = null
        bufferingSince = null
        hasPicture = false
        aspect = null
        statsSummary = emptyList()
    }

    // mpv's events

    private fun handle(event: MpvEvent, from: PlayerBackend) {
        if (from !== mpv) return
        when (event.id) {
            MpvNative.Event.START_FILE -> {
                started(event.entry)
                note("#$current mpv started the file")
                val keepPause = paused
                resetFile()
                paused = keepPause
            }
            // A frame of the file being replaced, while the next is loading, is not the next one's.
            MpvNative.Event.PLAYBACK_RESTART -> {
                if (!hasPicture && loads.isEmpty()) firstFrame() else if (startedEarly != null) restartedEarly = true
            }
            MpvNative.Event.FILE_LOADED -> {
                note("#$current file loaded")
                // From here, not from the Load: a slow network, or a torrent still finding its
                // peers, is no stalled decoder.
                if (!hasPicture) watch(from)
            }
            MpvNative.Event.END_FILE -> {
                fileEnded = true
                note("#$current file ended: ${event.value["reason"].string}")
                // The file kept open at its end, now replaced: its end was said already. A quit or
                // an error is still news.
                if (endSaid && event.value["reason"].string == "stop") return
            }
            MpvNative.Event.SHUTDOWN -> {
                note("mpv went away by itself")
                failed(from)
                return
            }
            MpvNative.Event.LOG_MESSAGE -> disabledHook(event)?.let { report(PlayerReport.HookDisabled(it)) }
            MpvNative.Event.PROPERTY_CHANGE -> {
                if (event.name == "eof-reached") return reachedEnd(event.value.bool == true)
                if (event.name == "container-fps") {
                    fileFps = event.value.double?.takeIf { it > 0 && it.isFinite() }
                    return
                }
                if (event.name == "pause" && quietPause(event.value.bool)) return
                update(event.name ?: return, event.value)
            }
        }
        reportOf(event)?.let(::report)
        // After the engine hears the file is in, which a seek waits for.
        if (event.id == MpvNative.Event.FILE_LOADED && startOverOnLoad) {
            startOverOnLoad = false
            control(PlayerCommand.SeekTo(0.0))
        }
    }

    /**
     * mpv took the oldest load not yet answered as playlist [entry], which its `START_FILE` will
     * name. A start read before this answer is matched now.
     */
    private fun loadedAs(from: PlayerBackend, entry: Long?) {
        if (from !== mpv) return
        val load = loads.firstOrNull { !it.answered } ?: return
        load.answered = true
        load.entry = entry
        if (entry != null && startedEarly == entry) {
            val restarted = restartedEarly
            started(entry)
            if (restarted && !hasPicture && loads.isEmpty()) firstFrame()
        }
    }

    /**
     * mpv's `START_FILE` for playlist [entry]. Every load replaces the playlist, and mpv starts
     * only the newest of the loads it has taken by the time it gets to the next file, so the loads
     * before the one that starts never will: they go with it, as mpv-host's book does. With no
     * entry named, the loads start in the order they were sent.
     */
    private fun started(entry: Long?) {
        val at = entry?.let { id -> loads.indexOfFirst { it.entry == id } } ?: -1
        when {
            at >= 0 -> {
                current = loads[at].playback
                repeat(at + 1) { loads.removeFirst() }
                startedEarly = null
                restartedEarly = false
            }
            // Its load has not answered yet; it is matched when it does.
            entry != null && loads.any { !it.answered } -> {
                startedEarly = entry
                restartedEarly = false
            }
            // An mpv that names no entries, for a load or a start: oldest first.
            entry == null || loads.firstOrNull()?.let { it.answered && it.entry == null } == true ->
                loads.removeFirstOrNull()?.let { current = it.playback }
            // A file no load here is waiting for: one stopped as the player closed.
            else -> {}
        }
    }

    /** The file's first picture is up: the starting screen fades from it. */
    private fun firstFrame() {
        hasPicture = true
        // An episode with no resume point started at its beginning anyway.
        fromStart = false
        watchdog?.cancel()
        watchdog = null
        note("#$current first frame")
        val starting = starting
        if (starting != null && (current?.let { it >= starting.playback } != false)) this.starting = null
        progress = null
        // The roll-on's start is over: a later wait in this episode shows the starting screen at once.
        rollOnQuietUntil = null
        // The next episode's first frame is up: once its pictures move, the last one crossfades
        // away over it (U1). A decoder still starting can hold the first frame a while, and the
        // crossfade would run out over it unseen.
        if (rollHeld) awaitFlow()
        if (stillWatchingAfter > 0 && rolledOn >= stillWatchingAfter && !stillWatching) {
            stillWatching = true
            if (!paused) control(PlayerCommand.TogglePause)
        }
        changed()
    }

    private fun update(name: String, value: MpvValue) {
        when (name) {
            "time-pos" -> {
                val time = value.double ?: return
                playhead = time
                if (flowWait != null) flowed(time)
                duration?.let { if (time > it + 1) passedDuration = true }
                if (scrubbing == null && (kotlin.math.abs(time - position) >= 0.25 || time < position)) position = time
                played()
            }
            "duration" -> {
                val before = duration
                duration = value.double
                if (duration != before) durationChanges++
                // The media session hears of whole seconds only: a stream whose length grows as it
                // is read sends this many times a second, and each rebuilds the session's metadata.
                val after = duration
                if ((before == null) != (after == null) || (before != null && after != null && kotlin.math.abs(after - before) >= 1.0)) {
                    changed()
                }
            }
            "pause" -> {
                paused = value.bool ?: paused
                changed()
            }
            "speed" -> {
                speed = value.double ?: speed
                if (!isRoomNudge(speed)) chosenSpeed = speed
                changed()
            }
            "volume" -> volume = value.double ?: volume
            "chapter-list" -> chapters = value.array.map(Chapter::of)
            "track-list" -> tracks = value.array.mapNotNull(Track::of)
            "video-params" -> {
                val w = value["dw"].double ?: value["w"].double
                val h = value["dh"].double ?: value["h"].double
                if (w != null && h != null && h > 0) aspect = w / h
            }
            "aid" -> audioTrack = value.long
            "sid" -> subtitleTrack = value.long
            "paused-for-cache" -> {
                val waiting = value.bool ?: false
                bufferingSince = if (waiting) bufferingSince ?: now() else null
                changed()
            }
            "seeking" -> if (value.bool == false) {
                position = playhead
                changed()
            }
        }
    }

    /**
     * The playhead moved: the cards that run on playback time. Not Up Next's countdown while the
     * viewer scrubs, whose keyframe seeks move the playhead under the finger.
     */
    private fun played() {
        // Near the file's end, its picture is copied once: a roll after the file is gone holds it.
        val ends = knownDuration
        if (ends != null && endFrameFor != endFile && loads.isEmpty() && playhead >= ends - END_FRAME_BEFORE_S) {
            endFrameFor = endFile
            work?.trySend(Work.EndFrame(endFile))
        }
        val card = upNext
        // Not while a file is replacing this one: the playhead is still the old file's.
        if (card != null && !card.played && !assisted && scrubbing == null && loads.isEmpty()) {
            val left = card.remaining(playhead, knownDuration)
            if (left != null && left <= 0) {
                upNext = card.copy(played = true)
                // Asked for by someone there when they sought into the ending: not one in a row with
                // nobody watching.
                rollPending = !card.sought
                rollingOn = true
                holdForRoll()
                control(PlayerCommand.PlayNext)
            }
        }
        undo?.let { note ->
            val from = note.from
            if (from == null) {
                undo = note.copy(from = playhead)
            } else if ((!assisted && playhead - from >= PlayerTiming.UNDO_PLAYBACK) || playhead < from - 1) {
                undo = null
            }
        }
        resume?.let { note ->
            if ((!assisted && playhead >= note.position + PlayerTiming.RESUME_PLAYBACK) || playhead < note.position - 1) resume = null
        }
    }

    /**
     * A seek, the viewer's or the engine's, to [target]: an Up Next countdown it lands in or past runs
     * again from its full length there, rather than playing the next episode at once.
     */
    private fun restartCountdown(target: Double) {
        val card = upNext ?: return
        if (card.played) return
        val start = card.showsAt(knownDuration) ?: return
        upNext = card.copy(restartedAt = target.takeIf { it >= start })
    }

    /** The viewer sought: Up Next, if it is up, plays next for someone who is there. */
    private fun sought() {
        val card = upNext ?: return
        if (!card.played) upNext = card.copy(sought = true)
    }

    // The decoder watchdog

    /**
     * Once the file has loaded, while mpv decodes in hardware: a file that has no picture for
     * [PlayerTiming.FIRST_FRAME_WATCHDOG] while mpv is not waiting for data has a decoder that
     * stalled, which takes mpv's core with it (AS5). mpv is asked to decode in software; if it
     * cannot even answer that, a new mpv takes over, on a new surface, where the file was.
     */
    private fun watch(mpv: PlayerBackend) {
        if (decoding == "no") return
        watchdog?.cancel()
        watchdog = scope.launch {
            var waited = 0L
            while (isActive && !hasPicture) {
                delay(500)
                waited = if (bufferingSince != null) 0 else waited + 500
                if (waited >= PlayerTiming.FIRST_FRAME_WATCHDOG) break
            }
            if (hasPicture || mpv !== this@PlayerModel.mpv) return@launch
            Log.w(TAG, "no picture ${PlayerTiming.FIRST_FRAME_WATCHDOG} ms after the load, decoding with $decoding: decoding in software")
            if (mpv.decodeInSoftware(timeoutMs = 2_000)) {
                decoding = "no"
                return@launch
            }
            replace()
        }
    }

    /** A new mpv in place of one that stopped answering, decoding in software, where the file was. */
    private fun replace() {
        val playing = current ?: loads.firstOrNull()?.playback ?: return
        val load = sources[playing] ?: return
        Log.w(TAG, "mpv stopped answering: opening #$playing again in a new mpv")
        val kept = settings.values.toList()
        val at = playhead
        stopMpv()
        // The stalled mpv holds the surface; the screen makes a new one for the next.
        surfaceGeneration += 1
        surface = null
        surfaced.value = false
        start("no")
        loads.clear()
        startedEarly = null
        restartedEarly = false
        loads.addLast(PendingLoad(playing))
        val options = load.options + ("hwdec" to "no") + if (at > 1) mapOf("start" to at.toString()) else emptyMap()
        enqueue(MpvCall.Load(load.url, options))
        kept.forEach(::enqueue)
    }

    // Commands

    /**
     * Steer the playback the player shows, and only it (`Command::Control`): a Play now or an Undo
     * sent as an episode rolls on cannot reach the next one. Before the engine has named one,
     * whatever plays.
     */
    private fun control(command: PlayerCommand) {
        val playback = playback
        send(if (playback != null) Command.Control(playback, command) else Command.Player(command))
    }

    // Reports

    /** Tell the engine, for the playback whose file mpv has. */
    private fun report(report: PlayerReport) {
        val target = current ?: opened ?: return
        if (report == PlayerReport.Closed) closedSaid += target
        send(Command.PlayerReport(target, report))
    }

    /** The device's power changed: on battery or off, power saver. */
    fun powerChanged() {
        if (mpv == null) return
        val power = power()
        report(PlayerReport.Power(power.onBattery, power.lowPower))
    }

    // The surface

    /** The SurfaceView's surface is there: mpv draws into it. */
    fun surfaceCreated(surface: Surface) {
        this.surface = surface
        surfaced.value = true
        mpv?.attach(surface)
    }

    /** The surface is [width] × [height] now: mpv's android context is told every time. */
    fun surfaceChanged(width: Int, height: Int) {
        surfaceSize = width to height
        mpv?.resize(width, height)
    }

    /** The surface is going: mpv lets it go before this returns. Playback carries on without a picture. */
    fun surfaceDestroyed() {
        surface = null
        surfaced.value = false
        mpv?.detach()
    }

    /** The screen the surface is on. libplacebo has no compute shaders on GLES, Android's path. */
    fun surfaceDisplay(display: DisplayInfo) {
        if (mpv == null) return
        display.refreshHz?.let { enqueue(MpvCall.Set("display-fps-override", MpvValue.Real(it))) }
        report(
            PlayerReport.Display(
                display.width.toUInt(), display.height.toUInt(), display.scale, display.refreshHz,
                edrHeadroom = null, compute = false,
            ),
        )
    }

    private fun enqueue(call: MpvCall) {
        work?.trySend(Work.Call(call))
    }

    // The clock

    private fun startTicker() {
        ticker?.cancel()
        ticker = scope.launch {
            while (isActive) {
                delay(250)
                tick()
            }
        }
    }

    private fun tick() {
        val now = now()
        if (!resting(now)) clock = now
        undo?.let { if (!assisted && now - it.since >= noticeMillis(PlayerTiming.UNDO_PAUSED)) undo = null }
        alert?.let { if (now - it.since >= noticeMillis(PlayerTiming.ALERT_STAYS)) alert = null }
        statsCopiedAt?.let { if (now - it >= PlayerTiming.STATS_COPIED) statsCopiedAt = null }
        skipNotice?.let { if (now - it.since >= noticeMillis(PlayerTiming.ALERT_STAYS)) skipNotice = null }
        // A question holds for 12 s of playback: a pause waits, and a screen reader never times it out.
        val since = promptTickedAt
        promptTickedAt = now
        if (skipPrompt != null && !paused && !assisted && since != null) promptHeld += now - since
        skipPrompt?.let {
            if (!assisted && promptHeld >= it.stays) {
                noteSkipAnswer("timed out")
                closeSkipPrompt()
            }
        }
    }

    /** When the card's clock last ran, and how long it has been up while playing. */
    private var promptTickedAt: Long? = null
    private var promptHeld = 0L

    /**
     * Whether nothing on screen keeps time: a playback that failed and says so, or a pause nobody
     * has touched since the controls would have hidden, with no card counting. The clock then
     * stands still, so an idle player does not recompose four times a second for as long as it
     * sits there; a key ([poke]) or anything that changes the state moves it on again.
     */
    private fun resting(now: Long): Boolean = failure != null ||
        paused && starting == null && panelReleases?.busy != true && (panelSwitch == null || panelSwitch?.failed != null) && (versionSwitch == null || versionSwitch?.failed != null) && progress == null && stall == null && upNext == null && skip == null && undo == null &&
        alert == null && skipNotice == null && skipPrompt == null && marking == null && holds.isEmpty() && scrubbing == null &&
        statsCopiedAt == null && (!statsShown || statsWaitingSince == null) && now - lastInput >= PlayerTiming.CONTROLS_HIDE

    // What the screens read

    /** Whether the controls are up: after input, while paused, while something holds them. */
    val controlsVisible: Boolean
        get() = paused || assisted || holds.isNotEmpty() || clock - lastInput < PlayerTiming.CONTROLS_HIDE

    /** The starting screen's line: "Starting episode 7", and after a while "Finding a source · 4 s". */
    fun startingLine(context: Context, note: String? = null): String? = starting?.line(context, clock, note)

    /**
     * The thin buffering line along the video's top edge: mid-episode, once mpv has waited for data
     * [PlayerTiming.BUFFERING_AFTER], or while the engine says the stream has stalled. It goes the
     * moment playback goes on; the starting screen says its own wait.
     */
    val showsBuffering: Boolean
        get() {
            // A roll's next episode loading under its held last frame: the same wait, over that frame.
            rollHeldAt?.let { at -> return failure == null && clock - at >= PlayerTiming.BUFFERING_AFTER }
            if (starting != null || !hasPicture) return false
            if (stall != null) return true
            val since = bufferingSince ?: return false
            return clock - since >= PlayerTiming.BUFFERING_AFTER
        }

    /** The skip button has been up long enough to dim. */
    val skipDimmed: Boolean get() = !assisted && skip?.let { clock - it.since >= PlayerTiming.SKIP_DIMS } ?: false

    /** The playback whose Up next [upNext] is. */
    private var upNextFor: ULong? = null

    /**
     * Up Next is on screen: from the ending, unless cancelled, and only against its own episode's
     * file. The next episode's card comes while mpv still has the last one, whose end is not its.
     */
    val upNextShown: Boolean
        get() {
            val card = upNext ?: return false
            if (card.cancelled) return false
            if (upNextFor != null && upNextFor != current) return false
            val at = card.showsAt(knownDuration) ?: return false
            return position >= at
        }

    /** "Plays in 8 s", while the countdown runs, and how far it has run, 0 to 1. */
    val countdown: Pair<Int, Float>?
        get() {
            if (!upNextShown || assisted) return null
            val card = upNext ?: return null
            val left = card.remaining(position, knownDuration) ?: return null
            val progress = 1 - left / maxOf(card.countdown, 1.0)
            return kotlin.math.ceil(left).toInt() to progress.toFloat().coerceIn(0f, 1f)
        }

    /** The one card in the corner: the stall prompt, the skip times prompt, then Undo, then Up Next, then Skip. */
    enum class Corner { Stall, Prompt, Undo, UpNext, Skip }

    val corner: Corner?
        get() = when {
            stall != null -> Corner.Stall
            skipPrompt != null -> Corner.Prompt
            undo != null -> Corner.Undo
            upNextShown -> Corner.UpNext
            skip != null -> Corner.Skip
            else -> null
        }

    /**
     * The stretch being marked, for the seek line at half water: from the start to the playhead on
     * the End step, and between the two edges on the review.
     */
    val provisional: Pair<Double, Double>?
        get() {
            val view = marking ?: return null
            val start = view.start ?: return null
            return when (view.step) {
                SkipMarkStep.END -> start to maxOf(start, position)
                SkipMarkStep.REVIEW -> view.end?.let { minOf(start, it) to maxOf(start, it) }
                SkipMarkStep.START -> null
            }
        }

    /** The seek line's stretches: the engine's marks once it has said, else the file's chapters. */
    val segments: List<SeekSegment>
        get() = timeline?.let { markedSegments(it, duration) } ?: seekSegments(chapters, duration)

    /** What the seek preview opens: the `Thumbnails` address, or the stream playing, with the options that reach it. */
    val previewSource: MpvCall.Load?
        get() {
            val stream = current?.let { sources[it] } ?: return thumbnails?.let { MpvCall.Load(it, emptyMap()) }
            val reaching = stream.options.filterKeys { name ->
                listOf("header", "user-agent", "referrer", "cookie", "-lavf-o", "tls-").any { it in name }
            }
            return MpvCall.Load(thumbnails ?: stream.url, reaching)
        }

    /** The chapter at [seconds], by its name. */
    fun chapter(seconds: Double): String? =
        chapters.sortedBy { it.time }.lastOrNull { it.time <= seconds }?.title?.takeIf { it.isNotEmpty() }

    val audioTracks: List<Track> get() = tracks.filter { it.kind == Track.Kind.Audio }
    val subtitleTracks: List<Track> get() = tracks.filter { it.kind == Track.Kind.Subtitle }

    /** The header's lines: the show, and the episode. */
    val showTitle: String get() = episode?.show ?: staged?.title ?: starting?.title ?: ""
    fun episodeLine(context: Context): String {
        episode?.let { return it.line }
        val number = staged?.episode ?: starting?.episode ?: ""
        val title = staged?.episodeTitle ?: starting?.episodeTitle
        return if (title != null) Strings.episodeNumberTitleText(context, number, title) else Strings.episodeNumberPlain(context, number)
    }

    /** The episode alone, "Episode 7", for a row whose width goes to the show's title. */
    fun episodeLabel(context: Context): String =
        episode?.label ?: Strings.episodeNumberPlain(context, staged?.episode ?: starting?.episode ?: "")

    /** The title playing, for the art and the way back. */
    val titleId: AnilistId? get() = staged?.id ?: starting?.id

    /** Whether what starts is the built-in demo, which gets its credit line on the starting screen. */
    val startingDemo: Boolean get() = titleId == DEMO_ANILIST_ID

    /** The episode starting, as the starting screen names it. */
    val startingEpisode: String? get() = starting?.episode ?: staged?.episode ?: failure?.episode

    // The Episodes and Sources panel

    /** The panel is open: a switch that lands while it is closed says so in a notice. */
    var panelOpen by mutableStateOf(false)

    /** The panel's tab. It opens on Episodes, or on Sources from the TV's Source button. */
    var panelTab by mutableStateOf(PanelTab.Episodes)

    /** The episode's releases across every source, as the panel last asked for them. */
    var panelReleases by mutableStateOf<PanelReleases?>(null)
        private set

    /** The switch picked in the panel, from the pick until it lands, or its failure until the next pick. */
    var panelSwitch by mutableStateOf<PanelSwitch?>(null)
        private set

    /** The source the episode plays from: what the start found, then what each switch landed on. */
    var playingSource by mutableStateOf<String?>(null)
        private set

    /** The release playing, when one was picked in the panel and landed. */
    var playingRelease by mutableStateOf<SourceCandidate?>(null)
        private set

    /** The switch to the other version, subtitled or dubbed, from the pick until it lands, or its failure until the next pick. */
    var versionSwitch by mutableStateOf<VersionSwitch?>(null)
        private set

    /** Bumped as a switch lands: the Sources tab scrolls back to Playing now. */
    var landings by mutableIntStateOf(0)
        private set

    /**
     * A switch is loading (from its Loading until Landed or Failed): the starting screen stays away
     * and the seek line stays at [holdAt].
     */
    var holding by mutableStateOf(false)
        private set

    /** Where the switch loads at, while holding. */
    private var holdAt: Double? = null

    /** The picture held over the video while a switch loads, and for the crossfade after it. */
    var heldPicture by mutableStateOf<HeldPicture?>(null)
        private set

    /**
     * Up next rolls on (U1): the last frame stays over the video until the next episode's first
     * frame, then crossfades away over it. Never black or empty between them.
     */
    var rollHeld by mutableStateOf(false)
        private set

    /** The last hold was a roll's, whose crossfade is the standard curve; a switch's is a plain fade. */
    var heldForRoll by mutableStateOf(false)
        private set

    /** When the roll's hold began, while it holds: its loading counts from here. */
    private var rollHeldAt by mutableStateOf<Long?>(null)

    /**
     * Whether the starting screen is up: a start under way with no picture to show, or a failure.
     * A roll's held frame stands in for it while the next episode loads (U1).
     */
    val startingUp: Boolean
        get() = failure != null || !rollHeld && (starting != null || !hasPicture && !holding)

    /** A picture is held over the video: a switch's or a roll's. */
    val holdsPicture: Boolean
        get() = holding || rollHeld

    /** The file's picture near its end, for a roll after the file is gone (mpv shows black then). */
    private var endFrame: android.graphics.Bitmap? = null

    /** Which file [endFrame] was asked for; a count of the files started. */
    private var endFrameFor = -1
    private var endFile = 0

    /** mpv ended the file: what is on the surface is no longer its picture. */
    private var fileEnded = false

    /**
     * A roll paused mpv itself so the picture under the held copy stops where the copy was taken:
     * a copy takes a while, and the video playing on under it would step back at zero. Neither the
     * model nor the engine hears this pause.
     */
    private var rollFrozen = false

    /** When the roll's pause was undone: mpv's late word of it, either way, is not news either. */
    private var thawedAt: Long? = null

    private var holdSerial = 0
    private var heldRelease: Job? = null

    /**
     * mpv reached the file's end and keeps it open there, its last frame on screen (keep-open):
     * the engine was told the file ended, as mpv's own end of file told it when it unloaded it.
     */
    private var endSaid = false

    /** The file's frame rate as it says it (mpv's `container-fps`), for the end's copies; null when it says none. */
    private var fileFps: Double? = null

    /** A roll's next episode is up and its pictures are awaited moving before the crossfade. */
    private var flowFrom: Double? = null
    private var flowFrames = 0
    private var flowWait: Job? = null

    /**
     * Copies the picture on screen, from the screen showing the video: set by the phone's and the
     * TV's player while their surface is up. With none, a switch shows no held picture.
     */
    var snapshot: (suspend () -> android.graphics.Bitmap?)? = null

    /** The episode playing, as the panel lists its releases for. */
    private val panelEpisode: Pair<AnilistId, String>?
        get() = staged?.let { it.id to it.episode }

    /** Open the panel on [tab]. */
    fun openPanel(tab: PanelTab = PanelTab.Episodes) {
        panelTab = tab
        panelOpen = true
        input()
    }

    /** Close the panel: the controls come back. */
    fun closePanel() {
        if (!panelOpen) return
        panelOpen = false
        poke()
    }

    /**
     * Ask for the playing episode's releases across every source, for the Sources tab. Asked again
     * only for another episode, after a listing that asked no source, or when [again].
     */
    fun loadPanelReleases(again: Boolean = false) {
        val (id, episode) = panelEpisode ?: return
        if (!again && panelReleases?.let { it.id == id && it.episode == episode && it.failed == null } == true) return
        val now = now()
        panelReleases = PanelReleases(id, episode, null, asked = now)
        clock = now
        send(Command.LoadSources(id, episode))
    }

    /**
     * Play [candidate] from the playhead, for this episode only: the engine finds it while the
     * episode plays on, and says how it goes on `PlayerSwitch`.
     */
    fun switchTo(candidate: SourceCandidate) {
        input()
        val (id, episode) = panelEpisode ?: return
        val name = candidate.providerName.ifEmpty { candidate.providerId }
        note("switching episode $episode to a release of ${candidate.providerId}")
        panelSwitch = PanelSwitch(SwitchTarget(candidate.providerId, name, release = candidate.id), PanelSwitch.Phase.Asked, now(), candidate)
        clock = now()
        send(Command.SwitchSource(id, episode, candidate.providerId, candidate.id))
    }

    /** Another stream of the source playing, from the playhead. */
    fun switchTo(stream: app.kaeri.engine.model.MenuSource) {
        input()
        if (stream.current) return
        panelSwitch = PanelSwitch(SwitchTarget("", playingSource.orEmpty(), stream = stream.id), PanelSwitch.Phase.Asked, now())
        clock = now()
        control(PlayerCommand.Choose(PlayerChoice.Source(stream.id)))
    }

    /**
     * Play the episode in the other version, from the playhead: the engine finds it while the
     * episode plays on, and says how it goes on `PlayerSwitch`.
     */
    fun switchTo(version: app.kaeri.engine.core.Translation) {
        input()
        // One on its way finishes first: the engine finds a single version at a time.
        if (versionSwitch?.let { it.failed == null } == true) return
        if (version == (menus?.translation ?: app.kaeri.engine.core.Translation.SUB)) {
            versionSwitch = null
            return
        }
        note("switching to the ${if (version == app.kaeri.engine.core.Translation.DUB) "dub" else "sub"}")
        versionSwitch = VersionSwitch(version, PanelSwitch.Phase.Asked, now())
        clock = now()
        control(PlayerCommand.Choose(PlayerChoice.Translation(version)))
    }

    /**
     * The source a start found: what plays now. Another source than the one before lets go of the
     * release picked on that one, so Playing now never names one source with another's release.
     */
    private fun startFound(source: String) {
        if (source != playingSource) playingRelease = null
        playingSource = source
    }

    /** Play another episode of the title from the panel: where the history left it, or from the beginning. */
    fun playEpisode(number: String, fromStart: Boolean) {
        input()
        val id = staged?.id
        if (!fromStart || id == null) {
            control(PlayerCommand.Choose(PlayerChoice.Episode(number)))
            return
        }
        send(Command.Play(id, number, true))
    }

    /** Mark an episode of the title playing watched, from its revealed row. */
    fun markWatched(number: String) {
        input()
        val id = staged?.id ?: return
        send(Command.SetWatched(id, listOf(number), true))
    }

    /** Try the failed pick again. */
    fun retrySwitch() {
        val failed = panelSwitch ?: return
        val candidate = failed.candidate
        val stream = failed.target.stream
        when {
            candidate != null -> switchTo(candidate)
            stream != null -> menus?.sources?.firstOrNull { it.id == stream }?.let { switchTo(it) }
        }
    }

    /** What the engine says of a switch. */
    private fun switched(state: app.kaeri.engine.model.SourceSwitch) {
        val now = now()
        clock = now
        when (state) {
            is app.kaeri.engine.model.SourceSwitch.Finding -> {
                note("switch: finding ${state.to.providerId}")
                val version = state.to.translation
                if (version != null) trackVersion(version, PanelSwitch.Phase.Finding, now) else track(SwitchTarget(state.to), PanelSwitch.Phase.Finding, now)
            }
            is app.kaeri.engine.model.SourceSwitch.Loading -> {
                note("switch: loading ${state.to.providerId} at ${state.at.toInt()} s, holding the picture")
                val version = state.to.translation
                if (version != null) trackVersion(version, PanelSwitch.Phase.Loading, now) else track(SwitchTarget(state.to), PanelSwitch.Phase.Loading, now)
                hold(state.at)
            }
            is app.kaeri.engine.model.SourceSwitch.Landed -> {
                note("switch: landed on ${state.to.providerId} at ${state.at.toInt()} s")
                val target = SwitchTarget(state.to)
                playingSource = state.to.name
                val release = state.to.release
                if (release != null) {
                    // Found among its source's releases, said already while slower sources are still asked.
                    playingRelease = panelReleases?.of(state.to.providerId)?.firstOrNull { it.id == release }
                        ?: panelSwitch?.candidate?.takeIf { it.providerId == state.to.providerId && it.id == release }
                } else if (state.to.stream == null || state.to.providerId != playingRelease?.providerId) {
                    // The other version, or a stream of another source the engine moved to: the
                    // release picked before is not what plays.
                    playingRelease = null
                }
                if (state.to.translation != null) {
                    versionSwitch = null
                    // The other version's releases are the ones to list now.
                    if (panelReleases != null) loadPanelReleases(again = true)
                } else if (panelSwitch?.on(target) != false) {
                    panelSwitch = null
                }
                landings += 1
                releaseHold(fade = true)
                if (!panelOpen && state.to.release != null && context != null) {
                    alert = PlayerAlert(Strings.noticePlayingFromSource(context, state.to.name, PlayerClock.label(state.at)), NoticeKind.INFO, now)
                }
            }
            is app.kaeri.engine.model.SourceSwitch.Failed -> {
                note("switch: ${state.to.providerId} did not start at ${state.at.toInt()} s")
                val version = state.to.translation
                if (version != null) {
                    trackVersion(version, PanelSwitch.Phase.Failed(state.text), now)
                    // Nothing else says it while the panel is closed.
                    if (!panelOpen && context != null) alert = PlayerAlert(state.text.text(context), NoticeKind.ALERT, now)
                } else {
                    track(SwitchTarget(state.to), PanelSwitch.Phase.Failed(state.text), now)
                }
                releaseHold(fade = true)
            }
        }
    }

    /**
     * The row's switch moves on to [phase]; a switch the panel did not pick (a stream from the
     * old menu, a pick from a remote) gets a row of its own.
     */
    private fun track(target: SwitchTarget, phase: PanelSwitch.Phase, now: Long) {
        val known = panelSwitch
        panelSwitch = if (known != null && known.on(target)) known.copy(phase = phase) else PanelSwitch(target, phase, now)
    }

    /** The switch to the other version moves on to [phase]; one picked elsewhere (a remote) is tracked from now. */
    private fun trackVersion(version: app.kaeri.engine.core.Translation, phase: PanelSwitch.Phase, now: Long) {
        val known = versionSwitch
        versionSwitch = if (known != null && known.to == version) known.copy(phase = phase) else VersionSwitch(version, phase, now)
    }

    /** Hold what is on screen: the picture is copied before the switch's load, which comes next in the queue and clears it. */
    private fun hold(at: Double) {
        holding = true
        heldForRoll = false
        holdAt = at
        heldRelease?.cancel()
        holdSerial += 1
        work?.trySend(Work.Hold(holdSerial))
    }

    /** The picture on screen now, or null without a surface or past [HOLD_WAIT]. */
    private suspend fun copy(): android.graphics.Bitmap? =
        snapshot?.let { take -> withTimeoutOrNull(HOLD_WAIT) { runCatching { take() }.getOrNull() } }

    /** Where the end's copies are compared: off the main thread. A test compares them in place. */
    internal var compareOn: kotlin.coroutines.CoroutineContext = kotlinx.coroutines.Dispatchers.Default

    /**
     * The picture at the file's end, once the surface has settled on it: mpv says its end with its
     * last frames still on their way to the surface (a busy emulator trails by over 150 ms), so it
     * is copied until two copies in a row match. A still picture matches at once. Past
     * [END_SETTLE_MAX] the newest copy stands.
     */
    private suspend fun settledCopy(): android.graphics.Bitmap? {
        val until = now() + END_SETTLE_MAX
        val gap = copyGap()
        var newest = copy() ?: return null
        while (true) {
            val left = until - now()
            if (left <= 0) break
            delay(minOf(gap, left))
            val next = copy() ?: return newest
            val same = next === newest || withContext(compareOn) { next.sameAs(newest) }
            if (next !== newest) newest.recycle()
            newest = next
            if (same) break
        }
        return newest
    }

    /**
     * The gap between the end's copies: a frame and a half of the file's frame rate, so two copies
     * never both fall within one frame's time; [END_COPY_GAP] when the file says no rate.
     */
    private fun copyGap(): Long =
        fileFps?.let { (1_500.0 / it).roundToLongOrNull() }?.coerceIn(END_COPY_GAP_MIN, END_COPY_GAP_MAX) ?: END_COPY_GAP

    private fun Double.roundToLongOrNull(): Long? = takeIf { it.isFinite() }?.let { kotlin.math.round(it).toLong() }

    /** The picture for hold [serial], if that hold is still on. */
    private fun took(bitmap: android.graphics.Bitmap?, serial: Int) {
        if (!holdsPicture || serial != holdSerial) return
        if (bitmap == null) {
            val end = endFrame
            if (rollHeld && end != null) {
                heldPicture = HeldPicture(end, serial)
                return
            }
            note(if (rollHeld) "roll: no picture to hold" else "switch: no picture to hold")
            rollHeld = false
            thaw()
            return
        }
        heldPicture = HeldPicture(bitmap, serial)
    }

    /** The picture near file [file]'s end, kept while that file is the one up. */
    private fun tookEnd(bitmap: android.graphics.Bitmap?, file: Int) {
        if (bitmap != null && file == endFile) endFrame = bitmap
    }

    /**
     * Up next rolls on: keep the last frame over the video. While the file still plays its picture
     * is copied before the next episode's load; once mpv ended it, the copy from near its end.
     */
    private fun holdForRoll() {
        if (rollHeld || holding || mpv == null) return
        val playing = hasPicture && loads.isEmpty() && !fileEnded
        val end = endFrame
        if (!playing && end == null) return
        rollHeld = true
        rollHeldAt = now()
        heldForRoll = true
        heldRelease?.cancel()
        holdSerial += 1
        if (playing) {
            // Stop the picture first, then copy it: the copy is what stays on screen.
            // At the end mpv is already still on the last frame.
            if (!paused && !endSaid) {
                rollFrozen = true
                enqueue(MpvCall.Set("pause", MpvValue.Flag(true)))
            }
            work?.trySend(Work.Hold(holdSerial, settle = endSaid))
        } else {
            heldPicture = HeldPicture(end!!, holdSerial)
        }
        note("roll: holding the last frame")
    }

    /**
     * mpv's `eof-reached`: at the end, the file stays with its last frame up, and the engine hears
     * that it ended once, as before; a seek back plays on, and a later end is said again.
     */
    private fun reachedEnd(reached: Boolean) {
        if (!reached) {
            endSaid = false
            return
        }
        if (endSaid || current == null) return
        endSaid = true
        note("#$current reached its end, last frame kept")
        report(PlayerReport.Ended(PlayerEnd.EOF))
    }

    /** Hold the roll's frame until the next episode's pictures move, or [FLOW_WAIT] at most. */
    private fun awaitFlow() {
        if (paused) return releaseHold(fade = true)
        flowFrom = null
        flowFrames = 0
        flowWait?.cancel()
        flowWait = scope.launch {
            delay(FLOW_WAIT)
            letRollGo()
        }
    }

    /** The next episode's playhead at [time]: two frames past its first, the crossfade runs. */
    private fun flowed(time: Double) {
        val from = flowFrom
        if (from == null || time < from) {
            flowFrom = time
            return
        }
        if (time > from) {
            flowFrom = time
            flowFrames += 1
        }
        if (flowFrames >= 2) letRollGo()
    }

    private fun letRollGo() {
        flowWait?.cancel()
        flowWait = null
        if (rollHeld) releaseHold(fade = true)
    }

    /** Undo the roll's own pause of mpv, if it made one. */
    private fun thaw() {
        if (!rollFrozen) return
        rollFrozen = false
        thawedAt = now()
        enqueue(MpvCall.Set("pause", MpvValue.Flag(false)))
    }

    /**
     * Whether mpv's `pause` [value] is only the echo of the roll's own pause: while it holds, and
     * after it is undone until mpv says unpaused or [THAW_QUIET] passes (mpv may fold the two into
     * one word, or none).
     */
    private fun quietPause(value: Boolean?): Boolean {
        if (rollFrozen) return true
        val at = thawedAt ?: return false
        if (now() - at >= THAW_QUIET) {
            thawedAt = null
            return false
        }
        if (value == false) thawedAt = null
        return true
    }

    /**
     * Let the held picture go: the new picture is up (or the old one again), and the held one
     * crossfades away over it before it is dropped.
     */
    private fun releaseHold(fade: Boolean) {
        thaw()
        flowWait?.cancel()
        flowWait = null
        if (!holding && !rollHeld && heldPicture == null) return
        holding = false
        rollHeld = false
        rollHeldAt = null
        holdAt = null
        heldRelease?.cancel()
        if (!fade) {
            heldPicture = null
            return
        }
        // The new stream's first frame shows from here, or the old one's again: hasPicture says so.
        heldRelease = scope.launch {
            delay(HELD_FADE)
            if (!holdsPicture) heldPicture = null
        }
    }

    /** Another episode: its releases and picks are its own. */
    private fun panelEpisodeChanged() {
        panelReleases = null
        panelSwitch = null
        playingRelease = null
        versionSwitch = null
    }

    // When it could not play

    /** Ask the engine for the episode's releases, to pick one: from "Couldn't play episode 7", or a start that waits. */
    fun chooseSource() {
        input()
        val id = staged?.id ?: failure?.id ?: return
        val episode = startingEpisode ?: return
        choosingSource = true
        sourceChoices = null
        send(Command.LoadSources(id, episode))
    }

    /** Play [candidate] instead: the engine stages it as a playback of its own. */
    fun play(candidate: SourceCandidate) {
        input()
        val id = staged?.id ?: failure?.id ?: return
        val episode = startingEpisode ?: return
        choosingSource = false
        sourceChoices = null
        failure = null
        // A new start: its trail and clock begin again, as on the other platforms.
        progress = null
        send(Command.PlaySource(id, episode, candidate.providerId, candidate.id))
    }

    /** Skip the source being asked or the stream being opened. */
    fun skipSource() {
        input()
        startCommand(PlayerCommand.SkipSource)
    }

    /** Begin the episode starting at 0 instead of where it was left; the resume line goes. */
    fun playFromBeginning() {
        input()
        progress = progress?.fromTheBeginning()
        startCommand(PlayerCommand.PlayFromBeginning)
    }

    /**
     * Switch to the other translation: the player restarts behind the screen. Before the player
     * has opened a stream, or after the start failed, there is nothing to restart: the episode is
     * asked for again in that translation, so the switch is a way out of a start that found
     * nothing in this translation. It goes for this play and title only, as a pick in the player
     * does; Settings and every other title keep theirs.
     */
    fun chooseTranslation(translation: app.kaeri.engine.core.Translation) {
        input()
        if (failure == null && menus != null) {
            startCommand(PlayerCommand.Choose(app.kaeri.engine.model.PlayerChoice.Translation(translation)))
            return
        }
        val id = staged?.id ?: failure?.id ?: return
        val episode = startingEpisode ?: return
        send(Command.Play(id, episode, fromStart = false, translation = translation))
    }

    /** Ask for the same episode again, from "Couldn't play episode 7". */
    fun tryAgain() {
        input()
        val id = staged?.id ?: failure?.id ?: return
        val episode = startingEpisode ?: return
        send(Command.Play(id, episode, fromStart = false))
    }

    /** A command for the play being started: whatever is being found, or the playback once it has one. */
    private fun startCommand(command: PlayerCommand) {
        if (stagedAhead || playback == null) send(Command.Player(command)) else control(command)
    }

    fun cancelChoosingSource() {
        choosingSource = false
        sourceChoices = null
    }

    // The viewer's actions

    /** A tap, drag or key: the controls come up. */
    fun poke() {
        lastInput = now()
        clock = lastInput
    }

    /** A key on the TV's remote or a phone's: somebody is there, for "Still watching?". */
    fun viewerThere() = input()

    /** Something the viewer did: no longer nobody there. */
    private fun input() {
        poke()
        rolledOn = 0
    }

    /** A tap on the video while the controls are up: they go now. */
    fun hideControls() {
        lastInput = now() - 60_000
        clock = now()
    }

    /**
     * Holds the controls up for [reason], or lets them go, after which they stay the usual 3 s.
     * Letting go of a hold nobody took changes nothing, so a control that says "not held" as it
     * leaves the screen with the fading controls does not bring them back.
     */
    fun hold(reason: String, on: Boolean) {
        if ((reason in holds) == on) return
        holds = if (on) holds + reason else holds - reason
        poke()
    }

    fun togglePause() {
        input()
        control(PlayerCommand.TogglePause)
    }

    /** Play, or pause, whichever it is not: the media session's play and pause. */
    fun setPlaying(playing: Boolean) {
        if (paused == !playing) return
        togglePause()
    }

    fun seekBy(seconds: Double) {
        input()
        sought()
        control(PlayerCommand.Seek(seconds))
    }

    fun seekTo(seconds: Double) {
        input()
        sought()
        control(PlayerCommand.SeekTo(seconds))
    }

    /**
     * Watching in a room: the room keeps everyone at one place, so the seek line moves only the
     * bubble and the time while the finger is down, and the room hears one seek, on release
     * (F44b). Set by the player screen from the room's own view.
     */
    var inRoom = false

    /**
     * The finger on the seek line: keyframe seeks while it moves, an exact one on release. In a
     * room, the exact one on release alone: each keyframe seek moved the room under the finger.
     */
    fun scrub(seconds: Double) {
        if (scrubbing == null) hold("scrub", true)
        scrubbing = seconds
        position = seconds
        if (inRoom) return
        // A keyframe seek each half second of movement: mpv drops the ones it cannot keep up with.
        scrubSent?.let { if (kotlin.math.abs(it - seconds) < 0.5) return }
        scrubSent = seconds
        enqueue(MpvCall.Seek(seconds, SeekMode.Keyframe))
    }

    /** mpv's own word on [names], as JSON, "-" for none or no player: what a test build's check reads. */
    suspend fun readMpv(names: List<String>): List<Pair<String, String>> =
        names.map { name -> name to (mpv?.read(name) ?: "-") }

    fun endScrub() {
        val seconds = scrubbing ?: return
        scrubbing = null
        scrubSent = null
        hold("scrub", false)
        seekTo(seconds)
    }

    /**
     * A drag that ended without the finger letting go: the seek line left the screen under it
     * (a layout change, the room's side closing). Nothing is sought, so nothing moves, the room
     * least of all; the line and the time go back to the player's (F64). A release is [endScrub].
     */
    fun cancelScrub() {
        if (scrubbing == null) return
        scrubbing = null
        scrubSent = null
        hold("scrub", false)
        position = playhead
    }

    /**
     * Play at [target] times normal speed: set outright, whatever the speed is now, as the speed
     * menu picks it. Not a factor of the speed this side last heard, which the engine multiplies
     * by whatever plays then.
     */
    fun playAt(target: Double) {
        input()
        if (target <= 0) return
        control(PlayerCommand.SpeedTo(target))
    }

    /** An audio or subtitle track, by its `track-list` id, or the subtitles off: kept for the series. */
    fun selectAudio(id: Long) {
        input()
        control(PlayerCommand.ChooseTrack(TrackKind.AUDIO, id))
    }

    fun selectSubtitle(id: Long?) {
        input()
        control(PlayerCommand.ChooseTrack(TrackKind.SUBTITLE, id))
    }

    // Marking skip times

    /** Open the marking bar for [kind], or the kind the playhead suggests. */
    fun beginMarking(kind: SkipKind? = null) {
        input()
        control(PlayerCommand.BeginSkipMark(kind))
    }

    fun setMarkKind(kind: SkipKind) {
        input()
        control(PlayerCommand.SetSkipMarkKind(kind))
    }

    fun markEdge() {
        input()
        control(PlayerCommand.MarkSkipEdge)
    }

    /** Move an edge, or the playhead on the first two steps, by [byMs]. */
    fun nudgeEdge(edge: SkipEdge, byMs: Long) {
        input()
        control(PlayerCommand.NudgeSkipEdge(edge, byMs))
    }

    fun previewEdges() {
        input()
        control(PlayerCommand.PreviewSkipEdges)
    }

    fun saveMark() {
        input()
        control(PlayerCommand.SaveSkipMark)
    }

    /** Back one step, then close. */
    fun cancelMark() {
        input()
        control(PlayerCommand.CancelSkipMark)
    }

    fun clearMySkip(kind: SkipKind) {
        input()
        control(PlayerCommand.ClearMySkip(kind))
    }

    fun reportSkip(kind: SkipKind) {
        input()
        noteSkipAnswer("report")
        control(PlayerCommand.ReportSkip(kind))
    }

    fun dismissSkipPrompt() {
        noteSkipAnswer("closed")
        closeSkipPrompt()
    }

    private fun closeSkipPrompt() {
        skipPrompt = null
        control(PlayerCommand.DismissSkipPrompt)
    }

    /** The card's answer, or its time running out, in the log. */
    private fun noteSkipAnswer(answer: String) {
        val offer = skipPrompt ?: return
        note("#${playback ?: "?"} skip card answered: $answer, on ${logName(offer.prompt)}")
    }

    /** On a found card the engine answers with the card that says what happened. */
    fun neverAskWasOpening() {
        noteSkipAnswer("don't ask again")
        if (skipPrompt?.prompt !is SkipPrompt.FoundEdges) skipPrompt = null
        control(PlayerCommand.NeverAskWasOpening)
    }

    /** Yes on the card: the found times become yours and are shared; the engine says Saved. */
    fun confirmFoundSkip(kind: SkipKind) {
        input()
        noteSkipAnswer("yes")
        control(PlayerCommand.ConfirmFoundSkip(kind))
    }

    /** Adjust on the card or a found row: the review opens on the found stretch. */
    fun adjustFoundSkip(kind: SkipKind) {
        input()
        noteSkipAnswer("adjust")
        skipPrompt = null
        control(PlayerCommand.AdjustFoundSkip(kind))
    }

    fun answerShare(share: Boolean) {
        note("#${playback ?: "?"} skip card answered: ${if (share) "share" else "don't share"}, on share skip times")
        asksToShare = false
        control(PlayerCommand.AnswerShareSkipTimes(share))
    }

    // Stats for nerds

    /** The More menu's Stats for nerds, or the TV's Show live stats: the panel up or away. */
    fun toggleStats() = showStats(!statsShown)

    fun showStats(shown: Boolean) {
        if (shown == statsShown) return
        statsShown = shown
        stats = null
        statsCopiedAt = null
        statsWaitingSince = if (shown) now() else null
        clock = now()
        note("stats for nerds ${if (shown) "up" else "away"}") // i18n-skip
        if (isPresented) control(PlayerCommand.Stats(shown))
    }

    /** Copy stats: the engine words the lines, and they come back as `Clipboard`. */
    fun copyStats() {
        if (!statsShown || !isPresented) return
        control(PlayerCommand.CopyStats(statsAbout()))
    }

    /**
     * What the panel shows now (player-stats.md, States): nothing for a moment before the file
     * opens, then the rows with dashes, then the waiting line too.
     */
    val statsPanel: StatsPanelState?
        get() {
            if (!statsShown || !isPresented) return null
            val rows = stats?.rows.orEmpty()
            val since = statsWaitingSince ?: return if (rows.isEmpty()) null else StatsPanelState(rows, waitingLine = false)
            val waited = clock - since
            if (waited < PlayerTiming.STATS_DASHES) return null
            // The engine's dashes when it has said them, which know a file on the device has no
            // Network row; the fixture's before it has.
            val dashes = rows.ifEmpty { waitingRows }
            return StatsPanelState(dashes, waitingLine = waited >= PlayerTiming.STATS_WAITING_LINE)
        }

    /** The rows with dashes, as the engine words them before it knows the stream. */
    private val waitingRows by lazy {
        runCatching { app.kaeri.engine.ffi.playerStatsFixture(StatsFixture.WAITING).rows }.getOrDefault(emptyList())
    }

    /** The engine's stats: the rows while the panel is up, which leave the dashes once the file is known. */
    private fun tookStats(stats: PlayerStats) {
        if (!statsShown || stats.rows.isEmpty()) return
        this.stats = stats
        if (!stats.waiting) {
            statsWaitingSince = null
        } else if (statsWaitingSince == null) {
            // A new file, before it opens: the dashes again, after a moment.
            statsWaitingSince = now()
        }
    }

    /**
     * Stats for nerds as a screenshot shows them: [stats] held, with the engine never asked;
     * [waited] before the file opened puts up the dashes and the waiting line.
     */
    fun stageStats(stats: PlayerStats, waited: Long? = null, copied: Boolean = false) {
        statsShown = true
        this.stats = stats
        statsWaitingSince = waited?.let { now() - it }
        statsCopiedAt = if (copied) now() + 60_000 else null
        clock = now()
    }

    fun takeSkip() {
        input()
        sought()
        skipsTaken += 1
        skip = null
        control(PlayerCommand.TakeSkip)
    }

    fun undoSkip() {
        input()
        val note = undo ?: return
        undo = null
        control(PlayerCommand.UndoSkip(note.undoTo))
    }

    fun playNext() {
        input()
        val card = upNext ?: return
        if (card.played) return
        upNext = card.copy(played = true)
        rollingOn = true
        holdForRoll()
        control(PlayerCommand.PlayNext)
    }

    fun cancelNext() {
        input()
        val card = upNext ?: return
        upNext = card.copy(cancelled = true)
        control(PlayerCommand.CancelNext)
    }

    fun choose(choice: PlayerChoice) {
        input()
        control(PlayerCommand.Choose(choice))
    }

    fun setUpscaling(id: String) {
        input()
        control(PlayerCommand.Upscaling(id))
    }

    fun setNightMode(on: Boolean) {
        input()
        control(PlayerCommand.NightMode(on))
    }

    /** The next (`1`) or previous (`-1`) episode. */
    fun step(by: Long) {
        input()
        control(PlayerCommand.Step(by))
    }

    fun switchSource() {
        input()
        stall = null
        control(PlayerCommand.StallSwitch)
    }

    /**
     * Esc's answer to the corner card, before it closes anything: Up next is cancelled and the
     * stall prompt keeps waiting. False when no card takes it, so Esc goes on to close.
     */
    fun answerCard(): Boolean = when (corner) {
        Corner.UpNext -> { cancelNext(); true }
        Corner.Stall -> { keepWaiting(); true }
        else -> false
    }

    fun keepWaiting() {
        input()
        stall = null
        stallWaived = true
        control(PlayerCommand.StallWait)
    }

    fun startOver() {
        input()
        resume = null
        control(PlayerCommand.SeekTo(0.0))
    }

    /** "Still watching?": Continue watching. */
    fun continueWatching() {
        input()
        stillWatching = false
        if (paused) control(PlayerCommand.TogglePause)
    }

    /** "Still watching?": Stop. */
    fun stopWatching() {
        stillWatching = false
        viewerClosed()
    }

    /**
     * Lift the subtitles to [percent] of the picture's height from its top, above the controls
     * while they are up: `sub-pos`, which libass applies to the dialogue and leaves signs alone.
     */
    fun liftSubtitles(percent: Double) {
        controlsLift = (100.0 - percent).coerceIn(0.0, 50.0)
        subtitleStyleChanged()
    }

    /** The app went to the background, or came back: the audio plays on, the video track is off meanwhile. */
    fun backgrounded(background: Boolean) {
        if (this.background == background) return
        this.background = background
        if (mpv == null) return
        note(if (background) "in the background: the audio plays on, the video track off" else "back: the video track on")
        enqueue(MpvCall.Set("vid", MpvValue.Text(if (background) "no" else "auto")))
    }

    // Subtitle style

    /** The viewer's subtitle style, from the engine's settings; the player draws with it. */
    var subtitleStyle: SubtitleStyle? = null
        set(value) {
            if (field == value) return
            field = value
            subtitleStyleChanged()
        }

    /** The percent of the picture's height the controls take while they are up; 0 with them hidden. */
    private var controlsLift = 0.0

    /** mpv's options for the subtitles: the engine's, from the style, the system's caption style and the lift. */
    fun captionOptions(): Map<String, String> {
        val style = subtitleStyle ?: return emptyMap()
        val system = if (style.followSystem) systemCaptionStyle() else null
        return mpvSubtitleOptions(style, system, controlsLift).associate { it.name to it.value }
    }

    /**
     * The style, the system's caption style or the lift changed: the mpv playing now takes the new
     * look; the next one starts with it.
     */
    fun subtitleStyleChanged() {
        if (mpv == null) return
        val options = captionOptions()
        note("subtitle style: ${options["sub-ass-override"]}, ${options["sub-border-style"]}")
        for ((name, value) in options.toSortedMap()) enqueue(MpvCall.Set(name, MpvValue.Text(value)))
    }

    /** "Still watching?" now, as after three episodes in a row: for screenshots. */
    fun askStillWatching() {
        stillWatching = true
    }

    private fun changed() {
        onSessionChange?.invoke()
    }

    companion object {
        /** The demo's title id, `kaeri_core::demo::DEMO_ANILIST_ID`. */
        val DEMO_ANILIST_ID: AnilistId = 4_294_000_001u

        const val TAG = "player"

        /** How long the held picture stays over the new one once a switch lands: the crossfade's length. */
        const val HELD_FADE = 400L

        /** How long after a roll undoes its pause mpv's late word of that pause is still ignored. */
        const val THAW_QUIET = 1_000L

        /** How long a roll's held frame waits for the next episode's pictures to move. */
        const val FLOW_WAIT = 1_000L

        /**
         * The longest a hold at the file's end goes on copying the picture until two copies in a
         * row match; the surface shows mpv's last frame meanwhile, and the next file's load waits.
         */
        const val END_SETTLE_MAX = 600L

        /** The gap between those copies for a file that says no frame rate: a frame and a half at 24 fps. */
        const val END_COPY_GAP = 63L

        /** The bounds of that gap from a file's own rate: a very fast or a very slow one. */
        const val END_COPY_GAP_MIN = 16L
        const val END_COPY_GAP_MAX = 200L

        /** How near the file's end its picture is copied, for a roll after mpv ended the file. */
        const val END_FRAME_BEFORE_S = 0.5

        /**
         * How long a switch's load waits for the picture to be copied before it goes ahead without
         * one: a copy takes tens of milliseconds on a phone, and over 300 on a busy emulator.
         */
        const val HOLD_WAIT = 600L

        /** A file whose length changed more often than this is still being written, or a live stream. */
        private const val DURATION_CHANGES_MAX = 5

        /** The ops worth a line in the log: the ones that change what plays. */
        private fun loud(op: PlayerOp): Boolean = op is PlayerOp.Open || op is PlayerOp.Load || op == PlayerOp.Stop ||
            op == PlayerOp.Quit || op == PlayerOp.Close || op is PlayerOp.Shaders

        /** An op as the log says it: names, never header values, paths or queries. */
        private fun describe(op: PlayerOp): String = when (op) {
            is PlayerOp.Open -> "open${if (op.fullscreen) " full screen" else ""}"
            is PlayerOp.Load -> "load a stream with ${op.options.map { it.name }.sorted().joinToString()}"
            is PlayerOp.AddSubtitle -> "add a subtitle track (${op.language ?: "no language"})"
            is PlayerOp.Set -> "set ${op.property}"
            is PlayerOp.Cycle -> "cycle ${op.property}"
            PlayerOp.ToggleFullscreen -> "toggle full screen"
            is PlayerOp.Add -> "add ${op.delta} to ${op.property}"
            is PlayerOp.Seek -> if (op.absolute) "seek to ${op.seconds.toInt()} s" else "seek by ${op.seconds.toInt()} s"
            is PlayerOp.Shaders -> if (op.paths.isEmpty()) "shaders off" else "shaders: ${op.paths.joinToString { it.substringAfterLast('/') }}"
            is PlayerOp.AudioFilter -> if (op.add) "add an audio filter" else "remove an audio filter"
            PlayerOp.RestateChapters -> "restate the chapters"
            is PlayerOp.Sample -> "read ${op.properties.size} properties for the stats"
            PlayerOp.Stop -> "stop"
            PlayerOp.Quit -> "quit"
            PlayerOp.Close -> "close"
        }

        private fun note(message: String) {
            Log.i(TAG, message)
        }

        /** What the log calls a skip card. */
        private fun logName(prompt: SkipPrompt): String = when (prompt) {
            is SkipPrompt.WasOpening -> "was that the opening"
            is SkipPrompt.WrongTimes -> "wrong ${prompt.kind.name.lowercase()} times"
            is SkipPrompt.FoundEdges -> "found ${prompt.kind.name.lowercase()}, episode ${prompt.episode}"
            is SkipPrompt.FoundSaved -> "found ${prompt.kind.name.lowercase()} saved, episode ${prompt.episode}"
            is SkipPrompt.FoundNever -> "found, never ask"
            is SkipPrompt.Share -> "share skip times"
        }
    }
}

/** A load sent to mpv, and the playlist entry mpv made for it once it answered. */
internal class PendingLoad(val playback: ULong) {
    var entry: Long? = null
    var answered = false
}

/**
 * The room's drift nudge: 1× ± kaeri-room's NUDGE_STEP (crates/kaeri-room/src/drift.rs), set as
 * the speed itself. The Speed list never offers these, and a held 2× is 2×.
 */
internal const val ROOM_NUDGE_STEP = 0.05

internal fun isRoomNudge(speed: Double): Boolean = kotlin.math.abs(kotlin.math.abs(speed - 1.0) - ROOM_NUDGE_STEP) < 1e-9
