// The fixtures flavour's launch: the testing engine on a scene, each launch in a directory of its
// own, steered by intent extras under the names of the Apple app's -Kaeri* arguments:
//
//   scene     watching (the default), sourceless (watching with no source set up), fresh, playing
//             or sourcesloading (playing, with six more sources that answer at set times)
//   media     what the playing scene streams: a path or URL on the device
//   section   the destination to open on: continue, calendar, seasonal, library or search
//   watched   episodes to mark watched once the engine is up: 900006:8, or 900001:1,2,3, with more
//             titles joined by / (900006:1,2/900002:1), oldest first
//   title     a title page to open, by id
//   query     a search to run, on Search
//   page      a page over the destination, by its route: settings, settings/playback
//   downloads any value: three downloads seeded, one finished, whose file is the fixtures' clip
//             in the app's download folder, one running and one waiting
//   notify    any value: two new-episode notifications posted for fixture titles, grouped, as the
//             periodic check posts them (the notification permission granted first)
//   check     seconds: the new-episode check run once that many seconds from now, as the periodic
//             work runs it, 0 for at once; kill the app first to have it start a quiet engine
//   widgets   which widgets to offer the launcher to pin, joined by commas: continue-small,
//             continue-wide, airing-small, airing-wide (the launcher asks before each); and the
//             widgets' record made at once, with its art
//   tv        a Play on TV scene, on the two fake TVs: paired, picker, code or remote (TvScene)
//   cast      a casting scene, on Bedroom and the made-up TVs with Chromecast built in: picker,
//             searching, none, blocked, starting, preparing, fixed, level, failed, never, network, codec,
//             deeplink, upnext, undo, audio, lost, taken or bar; and on the cast session: chooser,
//             connecting, connected, dialog, opening, playing, paused, waiting, mini or joining; and the
//             cast states: reconnecting, reconnectingmini, rejoin, giveup, giveupmini, fallback,
//             fallbackopen, stopwait, stopwaitopen, stopped, stoppedopen or dialogplaying (CastScene)
//   castat    milliseconds after episode 7 plays that a cast states scene runs its steps, for a
//             recording to start first; the scene counts as reached once episode 7 plays
//   discussion an episode number of the first fixture whose discussion opens in its sheet
//   sheet     a sheet to open: torrent, join, kitsu, update or show (from A2); match, match-fix,
//             match-found or match-empty open the match picker on the first fixture (unsure scene)
//   player    a player state to shoot (from A3)
//   found     flow or settings: the found skip times demo, the engine's part scripted, for recording motion
//   panel     live: the player panel's Sources tab lists made-up sources, and a switch to one
//             lands or fails as scripted (PanelDemo), on the playing scene
//             sources: episode 7 plays and the panel opens on Sources once its picture is up,
//             for the sourcesloading scene's sources answering one by one
//   start     a made-up start (StartingFixture, as `slow` or `failed-no-episode`) said to the real
//             player screen on its own clock; `details` 1 opens Details, `startdelay` ms waits first
//   code      a tracker whose device-code sheet opens, with a made-up code that expires in 15 minutes
//   expires   seconds the `code` sheet's code has left, 0 for one already expired
//   day       days after today the calendar opens on, for a day with broadcasts: the fixtures'
//             own day has none
//   medium    read, watch or both: what Kaeri is for, chosen as Settings would once the engine is up
//             (the reading scenes); page=read/series/a%3A900301 opens a series' page over Read
//   series    a sheet or menu the series' page opens once it has loaded: chapter, read-from,
//             group, tracking, read-again, send, where-stop, choose, status or download
//   credits   start, end, both, two, parts, missing or broken: each layout of the chapter the
//             reader opens comes with a credit page skipped at its start, its end or both, two at
//             its start, two parts, a missing part, or a page that cannot be read (CreditsStage)
//   creditshot what the reader shows once they have come: line, chrome, shown, shownchrome, kept,
//             parts or end (CreditShot)
//   groups    set: the series' source lists three groups, and its rows show a chapter in parts
//             and chapters from other groups (GroupsStage); downloaded: the same, with the
//             chapter in parts downloaded
//   chapterwait ms a chapter opened from another waits before the engine hears of it, to see the
//             reader's pressed and loading states on chapters that open at once here
//   openwait  ms the reader's first open waits before the engine hears of it, to see the opening
//             plate, which comes at 600 ms, on works that open at once here
//   readerat  ms after the engine is up that a reader scene opens, so a recording of its opening
//             starts on a settled app, past the splash screen
//   room      the room on the testing engine's fake room (FfiRoomScene, as before-play, watching,
//             wait-loading, up-next, move-offer, ...): scenes with a player open the room's episode;
//             roomat=<ms> plays the episode alone first and joins the room that long after
//   roomlive  true: rooms on the release's public relays and spares, with each sync step in the
//             engine's log (kaeri_room::session), for the cross-device session; no fake room, the
//             Fixtures library kept. Pair it with media=<path> so every episode streams one file;
//             roomname=<name> is the name rooms show (Android by default).
//   mute      true: the player starts muted inside mpv (mute=yes), with its audio output running;
//             the device's volume is left alone.

package app.kaeri.app

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Environment
import android.util.Log
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import app.kaeri.player.PlayerTime
import java.util.UUID
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import app.kaeri.engine.model.DeviceCodePrompt
import app.kaeri.engine.model.KaeriIsFor
import app.kaeri.store.reads
import app.kaeri.engine.model.DiscussionState
import app.kaeri.engine.model.Event
import app.kaeri.store.EngineEpisodeCheck
import app.kaeri.store.covers
import app.kaeri.store.AppStore
import app.kaeri.store.MatchSearch
import app.kaeri.store.EngineHome
import app.kaeri.store.NewEpisode
import app.kaeri.store.EngineLaunch
import app.kaeri.store.AppLanguage
import app.kaeri.store.enginePlatform
import app.kaeri.engine.ffi.FfiCastBrowser
import app.kaeri.engine.ffi.FfiException
import app.kaeri.engine.ffi.FfiTvBrowser
import app.kaeri.store.CastScene
import app.kaeri.store.FixtureCasts
import app.kaeri.store.FixtureTvBrowser
import app.kaeri.store.FixtureScene
import app.kaeri.store.FixtureRoom
import app.kaeri.store.FixtureTvs
import app.kaeri.store.TvPlayRequest
import app.kaeri.store.TvScene
import app.kaeri.store.fixtureDownloadClip
import app.kaeri.store.fixtureMedia
import app.kaeri.store.fixtures
import app.kaeri.widgets.AiringSmallReceiver
import app.kaeri.widgets.AiringWideReceiver
import app.kaeri.widgets.ContinueSmallReceiver
import app.kaeri.widgets.ContinueWideReceiver

internal object Flavour {
    const val FIXTURES = true

    /** The fixtures flavour never installs anything: it has no permission to. */
    const val UPDATES = false

    private var marked = false

    /** The application, for what the casting scenes' made-up TVs say. */
    private var appContext: Context? = null

    /**
     * What the e-ink detection is told of a wide colour gamut in place of the display's answer.
     * An emulator has none, so the colour question's scene says it has one, as an unknown colour
     * panel would.
     */
    var wideColourGamut: Boolean? = null
        private set

    /** What the e-ink detection is told of the system's e-ink flag: the colour question's scene says yes. */
    var einkSupport: String? = null
        private set

    /** The process's launch: the engine starts once, so a rebuilt activity keeps the files it runs on. */
    private var launched: EngineLaunch? = null

    /** The `chapterwait` extra, in ms. */
    private var chapterWait = 0L

    /** The `openwait` extra, in ms. */
    private var openWait = 0L

    /**
     * A reader command on its way to the engine: a chapter opened from another held back
     * [chapterWait], and the reader's first open [openWait].
     */
    fun readerSend(command: app.kaeri.engine.model.Command, send: (app.kaeri.engine.model.Command) -> Unit) {
        val wait = when ((command as? app.kaeri.engine.model.Command.Reader)?.v1) {
            is app.kaeri.engine.model.ReaderCommand.OpenChapter -> chapterWait
            is app.kaeri.engine.model.ReaderCommand.Open -> openWait
            else -> 0L
        }
        if (wait > 0) {
            android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({ send(command) }, wait)
        } else {
            send(command)
        }
    }

    /** A player command on its way to the engine: the panel demo answers the panel's own. */
    fun playerSend(command: app.kaeri.engine.model.Command, send: (app.kaeri.engine.model.Command) -> Unit) =
        app.kaeri.player.PanelDemo.send(command, send)

    /** The launch's `roomlive` switch: rooms on the public relays, and no fake room. */
    private var roomLive = false

    /** The launch's `mute` switch: the player starts muted, its audio output still running. */
    private var playerMuted = false

    /** mpv options on top of the player's own: `mute` only mutes mpv, never the device. */
    fun playerOptions(): List<Pair<String, String>> = if (playerMuted) listOf("mute" to "yes") else emptyList()

    fun launch(context: Context, intent: Intent): EngineLaunch {
        launched?.let { return it }
        appContext = context.applicationContext
        val named = intent.getStringExtra("scene")
        val scene = named?.let(FixtureScene::named) ?: FixtureScene.WATCHING
        // shell=eink: any scene on a grey e-ink panel, answered at start, for the e-ink shell's shots.
        val einkShell = intent.getStringExtra("shell") == "eink"
        wideColourGamut = if (scene == FixtureScene.EINK_KALEIDO_UNSURE) true else if (einkShell) false else null
        einkSupport = if (scene == FixtureScene.EINK_KALEIDO_UNSURE || einkShell) "1" else null
        if (named != null && FixtureScene.named(named) == null) Log.w(KaeriApp.TAG, "no scene named $named")
        // Home's world: invented titles dated by the scene's clock, for Home's shots.
        if (intent.getStringExtra("world") == "1") android.system.Os.setenv("KAERI_FIXTURES_HOME_WORLD", "1", true)
        // A change AniList kept refusing until it stopped being sent, for the one-time notice's shots.
        if (intent.getStringExtra("dropped") == "1") android.system.Os.setenv("KAERI_FIXTURES_DROPPED", "1", true)
        // The fuller catalogue, which Search's filters=set route needs for titles that match.
        if (intent.getStringExtra("catalogue") == "1" || intent.getStringExtra(MainActivity.FILTERS) != null) {
            android.system.Os.setenv("KAERI_FIXTURES_CATALOGUE", "1", true)
        }
        intent.getStringExtra("media")?.let { fixtureMedia = it }
        // roomlive: the session's switch, before the engine starts. An `--ez` true or a string "true"/"1".
        roomLive = intent.getBooleanExtra("roomlive", false) || intent.getStringExtra("roomlive") in setOf("true", "1")
        playerMuted = intent.getBooleanExtra("mute", false) || intent.getStringExtra("mute") in setOf("true", "1")
        if (roomLive) {
            app.kaeri.engine.ffi.testingRoomPublicRelays()
            Log.i(KaeriApp.TAG, "KAERI_ROOMLIVE on: public relays")
        }
        chapterWait = intent.getStringExtra("chapterwait")?.toLongOrNull()?.coerceAtLeast(0) ?: 0L
        openWait = intent.getStringExtra("openwait")?.toLongOrNull()?.coerceAtLeast(0) ?: 0L
        FixtureCasts.scene = CastScene.named(intent.getStringExtra("cast"))
        FixtureCasts.stepsAfter = intent.getStringExtra("castat")?.toLongOrNull()?.coerceAtLeast(0) ?: 0L
        if (intent.getStringExtra("downloads") != null) fixtureDownloadClip = downloadClip(context)
        // stillat=<seconds>: a still shot. The engine's still clock goes on before the scene starts, so
        // its made-up waits run on it: held at the moment for a scene's shot, or at nought for a
        // `start` replay, which steps it to the moment itself (StartReplay).
        intent.getStringExtra("stillat")?.let { at ->
            when {
                intent.getStringExtra("start") != null && StartReplay.stillMillis(intent) != null -> PlayerTime.hold(0)
                !PlayerTime.holdSeconds(at) -> Log.w(KaeriApp.TAG, "stillat takes seconds (24, 0.3), not $at")
            }
        }
        return EngineLaunch.fixtures(scene, context.cacheDir)
            .copy(
                platform = enginePlatform(context),
                profile = intent.getStringExtra("profile") ?: ProfileChoice.saved(context),
                language = AppLanguage.showing(context).tag,
            )
            .also { if (roomLive) roomLiveConfig(it.home.config, intent.getStringExtra("roomname") ?: "Android") }
            .also { launched = it }
    }

    /**
     * A live session's config, written before the scene's: the room's name (Android sends none, so
     * rooms take the config's), and the signed-in trackers the Watching scenes write when there is
     * no config yet (FfiScene's sign_in_config), which a config already there would skip.
     */
    private fun roomLiveConfig(dir: java.io.File, name: String) {
        val safe = name.filter { it.isLetterOrDigit() || it == ' ' || it == '-' }.ifBlank { "Android" }
        runCatching {
            dir.mkdirs()
            dir.resolve("config.toml").writeText(
                "[trackers]\nenabled = [\"anilist\"]\ntoken_storage = \"file\"\n\n" +
                    "[trackers.anilist]\nclient_id = \"fixture\"\nclient_secret = \"fixture\"\n\n" +
                    "[room]\nname = \"$safe\"\n",
            )
        }.onFailure { Log.w(KaeriApp.TAG, "the room's name was not written: ${it.message}") }
    }

    /**
     * The fixtures' clip, copied out of the APK into the app's download folder, where a finished
     * download is kept: what the seeded finished episode plays, offline.
     */
    private fun downloadClip(context: Context): String? = runCatching {
        val folder = (context.getExternalFilesDir(Environment.DIRECTORY_MOVIES) ?: context.filesDir.resolve("downloads"))
            .resolve("fixtures").apply { mkdirs() }
        val file = folder.resolve("episode-06.mkv")
        context.assets.open("fixture-download.mkv").use { input -> file.outputStream().use { input.copyTo(it) } }
        file.path
    }.onFailure { Log.w(KaeriApp.TAG, "the fixture clip was not copied: ${it.message}") }.getOrNull()

    /**
     * The engine background work starts while the app is not running: the watching scene, in a
     * directory of its own, never the one a launch is using.
     */
    fun background(context: Context): EngineLaunch {
        val parent = context.cacheDir.resolve("fixtures-background")
        parent.listFiles()?.forEach { it.deleteRecursively() }
        return EngineLaunch(
            engine = EngineLaunch.Engine.Fixtures(FixtureScene.WATCHING),
            home = EngineHome.override(parent.resolve(UUID.randomUUID().toString())),
        )
    }

    /**
     * Two new-episode notifications for fixture titles, as a check posts them, with the covers the
     * engine serves: what the `notify` extra asks for.
     */
    private fun notifyFixtures(store: AppStore, notifier: EpisodeNotifier) {
        MainScope().launch {
            val ids = listOf(900001u, 900006u)
            val entries = withTimeoutOrNull(60_000) { store.titles.entries.first { titles -> ids.all { it in titles } } } ?: return@launch
            val covers = store.covers(ids.mapNotNull { entries[it]?.coverUrl }, EngineEpisodeCheck.COVER_SIZE, 10_000)
            val now = System.currentTimeMillis() / 1000
            notifier.post(
                listOf(900001u to 8u to 3_600L, 900006u to 3u to 600L).map { (show, ago) ->
                    val (id, episode) = show
                    val entry = entries.getValue(id)
                    NewEpisode(id, entry.title, episode, now - ago, entry.coverUrl, entry.coverUrl?.let(covers::get))
                },
            )
        }
    }

    /**
     * Offer the launcher the widgets [names] names, for a look at them on a home screen, and make
     * their record now rather than at the next check.
     */
    private fun pinWidgets(context: Context, names: String) {
        val receivers = mapOf(
            "continue-small" to ContinueSmallReceiver::class.java,
            "continue-wide" to ContinueWideReceiver::class.java,
            "airing-small" to AiringSmallReceiver::class.java,
            "airing-wide" to AiringWideReceiver::class.java,
        )
        val manager = context.getSystemService(AppWidgetManager::class.java)
        for (name in names.split(',').map(String::trim).filter(String::isNotEmpty)) {
            val receiver = receivers[name] ?: run {
                Log.w(KaeriApp.TAG, "no widget named $name: ${receivers.keys.joinToString()}")
                null
            } ?: continue
            if (manager?.isRequestPinAppWidgetSupported != true) {
                Log.w(KaeriApp.TAG, "this launcher pins no widgets")
                break
            }
            manager.requestPinAppWidget(ComponentName(context, receiver), null, null)
        }
        val app = context.applicationContext as? KaeriApp ?: return
        MainScope().launch {
            runCatching { app.makeWidgetRecord() }.onFailure { Log.w(KaeriApp.TAG, "no widgets' record: ${it.message}") }
        }
    }

    /**
     * The fake TVs, Living room and Bedroom, on the loopback interface: never the real network. A
     * casting scene has Bedroom alone, as Living room is a TV with Chromecast built in there, and
     * none at all when nothing is to answer.
     */
    fun tvBrowser(context: Context, store: AppStore): FfiTvBrowser? {
        val engine = store.engine ?: return null
        val scene = FixtureCasts.scene ?: return FixtureTvs.start(engine)
        if (scene.empty) return FixtureTvBrowser(emptyList())
        return try {
            FixtureTvBrowser(listOf(engine.startFakeTv("Bedroom")))
        } catch (e: FfiException) {
            Log.w(KaeriApp.TAG, "the fake TV did not start: ${e.message}")
            null
        }
    }

    /** The made-up TVs with Chromecast built in, which no network is asked for. */
    fun castBrowser(context: Context): FfiCastBrowser = FixtureCasts.browser()

    /** The scripted cast session, in the engine's place: it holds a made-up TV and plays on a scripted one. */
    fun castSession(context: Context, store: AppStore, scope: kotlinx.coroutines.CoroutineScope): app.kaeri.store.CastSessionSource =
        FixtureCasts.session(context, store, scope)

    /**
     * The TV scene the `tv` extra names, set up once Play on TV is, and true once it is on
     * screen: what announceReady waits on besides the store. True with no scene asked for. A
     * still `start` replay (`stillat`) holds its moment first.
     */
    suspend fun reachedTv(intent: Intent, store: AppStore): Boolean {
        if (!StartReplay.held()) return false
        if (!reachedReading(intent, store)) return false
        // A live session's room is the real one: no fake room beside it.
        FixtureRoom.named(intent.getStringExtra("room"))?.takeUnless { roomLive }?.let { scene ->
            val app = appContext as? KaeriApp ?: return false
            val names = FixtureRoom.Names.of(intent.getStringExtra("roomunnamed"), intent.getStringExtra("roomby"), intent.getStringExtra("roomrename"))
            return FixtureRoom.stage(
                scene,
                store,
                { app.player.isPresented && app.player.hasPicture },
                intent.getStringExtra("roomat")?.toLongOrNull(),
                names,
                upNextAtTheEnd = intent.getStringExtra("roomupnext") == "end",
            )
        }
        intent.getStringExtra("sheet")?.takeIf { it.startsWith("match") }?.let { stageMatch(store, it) }
        intent.getStringExtra("discussion")?.let { value ->
            // "row" waits for the thread to be found without opening it, for the episode row's quiet line.
            if (value == "row") {
                foundFixtureThread(store, 7u)
                delay(500)
            } else {
                value.toUIntOrNull()?.let { reachedDiscussion(store, it) }
            }
        }
        CastScene.named(intent.getStringExtra("cast"))?.let { return reachedCast(intent, store, it) }
        intent.getStringExtra("prelaunch")?.let { state ->
            if (!app.kaeri.store.Prelaunch.stage(store, state)) Log.w(KaeriApp.TAG, "no prelaunch state named $state: ${app.kaeri.store.Prelaunch.STATES.joinToString()}")
        }
        intent.getStringExtra("discovery")?.let { state ->
            if (!app.kaeri.store.ReadDiscoveryStage.stage(store, state)) Log.w(KaeriApp.TAG, "no discovery state named $state: ${app.kaeri.store.ReadDiscoveryStage.STATES.joinToString()}")
        }
        // groups=set: the series' source lists three groups, and its rows show parts and other
        // groups; downloaded has the chapter in parts downloaded.
        when (intent.getStringExtra("groups")) {
            "set" -> app.kaeri.store.GroupsStage.stage(store)
            "downloaded" -> app.kaeri.store.GroupsStage.stage(store, downloaded = true)
        }
        intent.getStringExtra("sync")?.let { state ->
            if (!app.kaeri.store.FixtureSync.stage(store, state)) Log.w(KaeriApp.TAG, "no sync state named $state: ${app.kaeri.store.FixtureSync.STATES.joinToString()}")
        }
        val scene = TvScene.named(intent.getStringExtra("tv")) ?: return true
        val browser = withTimeoutOrNull(60_000) {
            while (store.tv.attachedBrowser == null) delay(50)
            store.tv.attachedBrowser
        } ?: return false
        val id = 900001u
        val title = withTimeoutOrNull(30_000) { store.titles.entries.first { id in it }[id]?.title }.orEmpty()
        FixtureTvs.stage(store.tv, scene, browser, TvPlayRequest(id, title, "3"))
        return withTimeoutOrNull(10_000) {
            while (!store.tv.reached(scene)) delay(50)
            // The sheet's own animation in.
            delay(700)
            true
        } ?: false
    }

    /**
     * The reading extras done: the medium asked for chosen, a series' page asked for loaded, and
     * reading's Home or Updates there when they are on screen. True with none asked for.
     */
    private suspend fun reachedReading(intent: Intent, store: AppStore): Boolean {
        val medium = intent.getStringExtra("medium")?.let { named -> KaeriIsFor.entries.firstOrNull { it.name.equals(named, ignoreCase = true) } }
        val work = intent.getStringExtra(MainActivity.PAGE)?.substringAfter("/series/", "")?.takeIf { it.isNotEmpty() }?.let(android.net.Uri::decode)
        val reading = intent.getStringExtra("scene")?.let(FixtureScene::named)?.name?.startsWith("READING") == true
        if (medium == null && work == null && !reading) return true
        return withTimeoutOrNull(60_000) {
            if (medium != null) store.medium.view.first { it?.answer == medium }
            if (work != null) {
                store.reading.series.first { it[work] != null }
                store.reading.chapters.first { it[work] != null }
            } else if (store.medium.answer.reads) {
                // What the reading screen on show loads first: Home, Updates or the library.
                // Search and Settings load nothing of reading's until asked.
                withTimeoutOrNull(8_000) {
                    kotlinx.coroutines.flow.combine(store.reading.home, store.reading.updates, store.reading.lists) { home, updates, lists ->
                        home != null || updates != null || lists.isNotEmpty()
                    }.first { it }
                }
            }
            // Reading's Search asked for: its answer in, the sources' with it.
            if (intent.getStringExtra("scope") == "reading") {
                withTimeoutOrNull(15_000) { store.reading.search.first { !it.loading && (it.sources == null || it.sources?.done == true) } }
            }
            // The sheet a shot asked for, opening.
            delay(if (intent.getStringExtra("series") != null) 1_200 else 300)
            true
        } ?: false
    }

    /** The casting scene [scene], set up once Play on TV is, and true once it is on screen. */
    private suspend fun reachedCast(intent: Intent, store: AppStore, scene: CastScene): Boolean {
        withTimeoutOrNull(60_000) { while (!store.cast.available) delay(50) } ?: return false
        val id = 900001u
        val title = withTimeoutOrNull(30_000) { store.titles.entries.first { id in it }[id]?.title }.orEmpty()
        store.loadEpisodes(id)
        withTimeoutOrNull(10_000) { store.titles.episodes.first { id in it } }
        FixtureCasts.stage(appContext ?: return false, store, MainScope(), scene, title)
        return withTimeoutOrNull(20_000) {
            while (!FixtureCasts.reached(store, scene)) delay(50)
            // The sheet's own animation in; the none scene waits out the picker's 10 s.
            delay(if (scene == CastScene.NONE) 10_500 else 700)
            true
        } ?: false
    }

    /**
     * Marking episodes watched here does not make the engine look their threads up, as playback
     * does: say the fixture thread found, as the engine would, with its six comments.
     */
    private fun foundFixtureThread(store: AppStore, episode: UInt) {
        store.apply(listOf(Event.DiscussionFound(900001u, episode, 6u)))
    }

    /**
     * The discussion of [episode] of the first fixture, open in its sheet once the engine has
     * found its thread and read the first page: what the `discussion` extra asks for.
     */
    private suspend fun reachedDiscussion(store: AppStore, episode: UInt) {
        val id = 900001u
        foundFixtureThread(store, episode)
        store.discussion.show(id, episode)
        withTimeoutOrNull(30_000) { store.discussion.open.first { it?.state is DiscussionState.Ready } }
        // The sheet's own animation in, and the avatars.
        delay(1_200)
    }

    /** The reading scenes open their book in the reader, as the Read switch will. Reading-dark is the build with reading off: no reader to open. */
    private fun openReaderScene(intent: Intent) {
        // Any work in any scene, such as the demo's story: read=<work>, eink=1 for the e-ink reader.
        intent.getStringExtra("read")?.let { work ->
            app.kaeri.reader.phone.ReaderLauncher.open(
                app.kaeri.reader.phone.ReaderRequest(work, eink = intent.getStringExtra("eink") == "1"),
            )
            return
        }
        val scene = intent.getStringExtra("scene")?.let(FixtureScene::named) ?: return
        val (work, eink) = when (scene) {
            FixtureScene.READER_MANGA_RTL, FixtureScene.READER_MOVED, FixtureScene.READER_LONG -> "a:900301" to false
            FixtureScene.READER_STRIP -> "a:900303" to false
            FixtureScene.READER_NOVEL -> "a:900302" to false
            FixtureScene.EINK_GREY, FixtureScene.EINK_KALEIDO_UNSURE, FixtureScene.EINK_LONG -> "a:900301" to true
            else -> return
        }
        // Left to the app's own screens when the launch asked for one.
        if (intent.getStringExtra("reader") == "off") return
        app.kaeri.reader.phone.ReaderLauncher.open(
            app.kaeri.reader.phone.ReaderRequest(work, eink = eink),
        )
    }

    /**
     * `mpvprops`, sent to the running app (am start with the extra): mpv's word on the properties
     * named, joined by commas, said in one log line, `KAERI_MPV at=<epoch ms> name=value …`, for the
     * session driver to read the player's own state (time-pos, pause, paused-for-cache, the
     * demuxer's cache) while the app is stuck.
     */
    fun newIntent(intent: Intent, player: app.kaeri.player.PlayerModel): Boolean {
        val names = intent.getStringExtra("mpvprops")?.split(',')?.map(String::trim)?.filter(String::isNotEmpty) ?: return false
        MainScope().launch {
            val said = player.readMpv(names).joinToString(" ") { (name, value) -> "$name=$value" }
            Log.i(KaeriApp.TAG, "KAERI_MPV at=${System.currentTimeMillis()} $said")
        }
        return true
    }

    /** What the extras ask of the engine once it is up, once per process. */
    fun started(context: Context, store: AppStore, intent: Intent, notifier: EpisodeNotifier, player: app.kaeri.player.PlayerModel) {
        StartReplay.from(context, store, player, intent)
        if (marked) return
        marked = true
        intent.getStringExtra("credits")?.let { what ->
            val scene = intent.getStringExtra("scene")?.let(FixtureScene::named)
            val grey = scene == FixtureScene.EINK_GREY || scene == FixtureScene.EINK_LONG || intent.getStringExtra("eink") == "1"
            if (!app.kaeri.store.CreditsStage.stage(context, store, what, grey)) Log.w(KaeriApp.TAG, "credits takes ${app.kaeri.store.CreditsStage.STATES.joinToString()}, not $what")
        }
        app.kaeri.reader.CreditShot.step = intent.getStringExtra("creditshot")
        // plate=hold: every page waits on its plate, for the plate's shots.
        app.kaeri.reader.PlateShot.hold = intent.getStringExtra("plate") == "hold"
        val readerAt = intent.getStringExtra("readerat")?.toLongOrNull()?.coerceAtLeast(0) ?: 0L
        if (readerAt > 0) {
            android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({ openReaderScene(intent) }, readerAt)
        } else {
            openReaderScene(intent)
        }
        if (intent.getStringExtra("shell") == "eink") {
            // The panel's question answered as a person would: e-ink, in greys.
            val eink = (context.applicationContext as KaeriApp).eink
            MainScope().launch {
                eink.state.first { it.profile != null }
                eink.answerColour(false)
            }
        }
        intent.getStringExtra("medium")?.let { named ->
            KaeriIsFor.entries.firstOrNull { it.name.equals(named, ignoreCase = true) }?.let(store.medium::chooseAtLaunch)
                ?: Log.w(KaeriApp.TAG, "medium takes read, watch or both, not $named")
        }
        intent.getStringExtra("series")?.let { app.kaeri.ui.reading.SeriesShots.open = it }
        // scope=reading: Search on reading's side, with the query's words and readfilters=set.
        if (intent.getStringExtra("scope") == "reading") {
            app.kaeri.ui.reading.showReadingSearch(store, intent.getStringExtra(MainActivity.QUERY), intent.getStringExtra("readfilters") == "set")
        }
        if (intent.getStringExtra("notify") != null) notifyFixtures(store, notifier)
        intent.getStringExtra("widgets")?.let { pinWidgets(context, it) }
        intent.getStringExtra("check")?.toLongOrNull()?.let { delay ->
            val once = OneTimeWorkRequestBuilder<NewEpisodesWorker>().setInitialDelay(delay, TimeUnit.SECONDS).build()
            WorkManager.getInstance(context).enqueue(once)
        }
        intent.getStringExtra("watched")?.let { watched ->
            val marks = watched.split('/').mapNotNull { mark ->
                val parts = mark.split(':', limit = 2)
                val id = parts.firstOrNull()?.toUIntOrNull()
                if (parts.size != 2 || id == null) {
                    Log.w(KaeriApp.TAG, "watched takes <id>:<episodes>, not $mark")
                    null
                } else {
                    id to parts[1].split(',')
                }
            }
            for ((id, episodes) in marks) store.setWatched(id, episodes)
            // Asked again after the marks, which the engine takes in order.
            store.loadContinue(force = true)
            for ((id, _) in marks) store.loadDetail(id)
        }
        intent.getStringExtra("day")?.toIntOrNull()?.let { store.calendar.opensOn = it }
        intent.getStringExtra("code")?.let { tracker ->
            val expiresAt = System.currentTimeMillis() / 1000 + codeSecondsLeft(intent)
            store.apply(Event.DeviceCode(DeviceCodePrompt(tracker, "4F2K9QX1", "https://activate.example/pin", expiresAt)))
        }
        intent.getStringExtra("player")?.let { Log.w(KaeriApp.TAG, "player=$it is not in this build yet") }
        when (intent.getStringExtra("panel")) {
            "live" -> app.kaeri.player.PanelDemo.start(store, player)
            "sources" -> app.kaeri.player.PanelDemo.openSources(store, player)
        }
        intent.getStringExtra("found")?.let { FoundDemo.run(context.applicationContext as app.kaeri.player.PlayerHost, store, MainScope(), it) }
    }

    /**
     * The match picker for the first fixture, once its page has asked (the `unsure` scene): `match`
     * opens it as the page's button does, `match-fix` from the More menu, `match-found` after a
     * search that finds the show, `match-empty` after one that finds nothing.
     */
    private suspend fun stageMatch(store: AppStore, sheet: String) {
        val id = 900001u
        store.loadDetail(id)
        withTimeoutOrNull(30_000) { store.match.state.first { it.asks(id) } }
        store.match.open(id, fromMenu = sheet != "match")
        val source = store.match.state.value.source(id)?.first
        when (sheet) {
            "match-found" -> store.searchMatch(id, "Stardust Wayfarer", source)
            "match-empty" -> store.searchMatch(id, "Zzyzx Nothing", source)
            else -> return
        }
        withTimeoutOrNull(10_000) { store.match.state.first { it.searches[id].let { s -> s != null && s !is MatchSearch.Searching } } }
        // The sheet's own animation in.
        delay(800)
    }

    /** How long a `code` extra's prompt has left: `expires=<seconds>`, 0 for an expired code, or 899. */
    private fun codeSecondsLeft(intent: Intent): Long = intent.getStringExtra("expires")?.toLongOrNull()?.coerceAtLeast(0) ?: 899
}

