package app.kaeri.tv

import app.kaeri.i18n.R
import android.content.ComponentName
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.performClick
import app.kaeri.design.ObiSilk
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.requestFocus
import app.kaeri.testkit.captureRoboImage
import app.kaeri.testkit.captureScreenRoboImage
import com.github.takahirom.roborazzi.roborazziSystemPropertyOutputDirectory
import java.time.Clock
import java.time.Instant
import java.time.ZoneId
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import app.kaeri.store.TorrentWords
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import app.kaeri.engine.core.AnilistId
import app.kaeri.engine.ffi.FfiLinkSent
import app.kaeri.tv.ui.ActionsHost
import app.kaeri.tv.ui.ActionsPanel
import app.kaeri.tv.ui.notInstalledPanel
import app.kaeri.engine.core.Translation
import app.kaeri.engine.ffi.playerStatsFixture
import app.kaeri.engine.ffi.startingFixture
import app.kaeri.engine.model.StartingFixture
import app.kaeri.engine.model.ContentFor
import app.kaeri.engine.model.ContentList
import app.kaeri.engine.model.Ending
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.ListingState
import app.kaeri.engine.model.SourceListing
import app.kaeri.engine.model.SectionKind
import app.kaeri.engine.model.SpotlightCase
import app.kaeri.engine.model.HiddenTitle
import app.kaeri.engine.model.StoreRow
import app.kaeri.engine.model.StoreState
import app.kaeri.engine.model.MenuChoices
import app.kaeri.engine.model.MenuSource
import app.kaeri.engine.model.NextEpisode
import app.kaeri.engine.model.Notice
import app.kaeri.engine.model.NoticeKind
import app.kaeri.engine.model.PlayerOp
import app.kaeri.engine.model.PlayerUi
import app.kaeri.engine.model.SkipMarkFixture
import app.kaeri.engine.model.SkipOrigin
import app.kaeri.engine.model.SkipPrompt
import app.kaeri.engine.ffi.foundSkipScene
import app.kaeri.engine.ffi.skipMarkFixture
import app.kaeri.engine.model.FoundSkipFixture
import app.kaeri.engine.model.SkipFindPause
import app.kaeri.engine.model.ProxyStatus
import app.kaeri.engine.model.ProxyView
import app.kaeri.engine.core.SourceCandidate
import app.kaeri.engine.model.SettingKey
import app.kaeri.engine.model.SettingRow
import app.kaeri.engine.model.TorrentView
import app.kaeri.engine.model.SourceNote
import app.kaeri.engine.model.SourceOption
import app.kaeri.engine.model.SkipKind
import app.kaeri.engine.model.StatsFixture
import app.kaeri.engine.ffi.playerStatsFixture
import app.kaeri.player.MpvCall
import app.kaeri.player.MpvEvent
import app.kaeri.player.MpvNative
import app.kaeri.player.MpvValue
import app.kaeri.player.PlayerModel
import app.kaeri.player.ScriptedMpv
import app.kaeri.store.AppClock
import app.kaeri.store.AppStore
import app.kaeri.store.HAS_TESTING_ENGINE
import app.kaeri.testkit.FixtureArt
import app.kaeri.testkit.Scene
import app.kaeri.tv.player.CHROME_HIDE
import app.kaeri.tv.player.TvPlayerScreen
import app.kaeri.tv.remote.PairPage
import app.kaeri.tv.remote.PairRequest
import app.kaeri.tv.remote.PairRequestDialog
import app.kaeri.tv.shell.Destination
import app.kaeri.tv.shell.TvNavigator
import app.kaeri.tv.shell.TvRoot
import app.kaeri.tv.signin.LocalPageHost
import app.kaeri.tv.signin.SignInPage
import app.kaeri.tv.ui.TV_ART_BUDGET
import app.kaeri.tv.ui.TvArtDecoder
import app.kaeri.tv.ui.TvTheme
import app.kaeri.engine.core.StyledSubtitles
import app.kaeri.engine.core.SubtitleBackground
import app.kaeri.engine.core.SubtitleColour
import app.kaeri.engine.core.SubtitleEdge
import app.kaeri.engine.core.SubtitleFont
import app.kaeri.engine.core.SubtitleThickness
import app.kaeri.engine.core.SettingValue
import app.kaeri.engine.model.Command
import app.kaeri.engine.model.InvitePreview
import app.kaeri.engine.model.InvitedStore
import app.kaeri.engine.model.SubtitleStyle
import app.kaeri.engine.model.TimeRange
import app.kaeri.engine.model.TimelineMark

/**
 * The TV's screens, drawn on the JVM at 1920 × 1080 from a scene the testing engine recorded, and
 * the D-pad's focus rules walked through them: the first focus, the rail, Back to the opener.
 *
 * `./gradlew :tv:recordRoborazziFixturesDebug` writes them to android/.shots/roborazzi/.
 */
@OptIn(com.github.takahirom.roborazzi.ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], qualifiers = TvShots.TV)
class TvShots {
    private val context = RuntimeEnvironment.getApplication()
    val compose = createAndroidComposeRule<ComponentActivity>()

    /**
     * The app's manifest has no plain activity for the rule to start, as a library's test manifest
     * would: it is declared to Robolectric's package manager first.
     */
    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(
        object : ExternalResource() {
            override fun before() {
                val app = RuntimeEnvironment.getApplication()
                shadowOf(app.packageManager).addActivityIfNotPresent(ComponentName(app, ComponentActivity::class.java))
            }
        },
    ).around(compose)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    @Before
    fun setUp() = assumeTrue(HAS_TESTING_ENGINE)

    @After
    fun tearDown() {
        scope.cancel()
        AppClock.clock = Clock.systemDefaultZone()
    }

    @Test
    fun continue_home() = shoot("tv-home", scene = HOME_WATCHING) {
        assertTrue("the hero's play button takes the first focus", focusedText().startsWith("Resume") || focusedText().startsWith("Play"))
    }

    /** Home's second case, a recommendation, and the third's not-found. */
    @Test
    fun home_suggested() = shoot("tv-home-suggested", scene = "home-suggested")

    @Test
    fun home_not_found() = shoot("tv-home-not-found", scene = "home-notfound")

    @Test
    fun rail_opens_on_left() = shoot("tv-rail") {
        press(Key.DirectionLeft)
        assertEquals("Home", focusedText())
    }

    @Test
    fun rail_right_returns_to_the_content() = shoot(null) {
        val first = focusedText()
        press(Key.DirectionLeft)
        press(Key.DirectionRight)
        assertEquals(first, focusedText())
    }

    @Test
    fun search() = shoot("tv-search", query = "hoshi")

    @Test
    fun title() = shoot("tv-title", title = 900001u)

    // People you follow: the row between the buttons and the episodes, its side panel, the marks
    // on the stills, and the switch under the AniList account.

    @Test
    fun title_following() = shoot("tv-title-following", title = 900001u, scene = FOLLOWING)

    /** Down from Play reaches the row, which says what it holds and grows as the buttons do. */
    @Test
    fun title_following_row() = shoot("tv-title-following-row", title = 900001u, scene = FOLLOWING) {
        repeat(4) {
            if (focusedLabel().startsWith("People you follow")) return@repeat
            press(Key.DirectionDown)
            settle()
        }
        assertTrue("the row takes focus between the buttons and the episodes", focusedLabel().startsWith("People you follow"))
    }

    /** OK opens the panel with everyone, the first focused; scores show there only. */
    @Test
    fun title_following_panel() = shoot("tv-title-following-panel", title = 900001u, scene = FOLLOWING) {
        repeat(4) {
            if (focusedLabel().startsWith("People you follow")) return@repeat
            press(Key.DirectionDown)
            settle()
        }
        press(Key.DirectionCenter)
        settle()
        assertTrue("the first person is focused", focusedLabel().startsWith("Ines"))
    }

    /** The focused card reads out who stopped there, never a score. */
    @Test
    fun title_following_marks() = shoot("tv-title-following-marks", title = 900001u, scene = FOLLOWING) {
        toShelf()
        repeat(3) {
            if (focusedLabel().contains("E8")) return@repeat
            press(Key.DirectionRight)
            settle()
        }
        val said = focusedLabel()
        assertTrue("the card says who stopped here: $said", "watched up to here." in said && "Lumi" in said && "Score" !in said)
    }

    @Test
    fun settings_following() = shoot("tv-settings-following", section = "Accounts", scene = FOLLOWING)

    // Browsing extras (the browsing board): the Trending rail with its periods, Surprise me and Another.
    @Test
    fun browse_search_start() = shoot("tv-browse-search-start", start = Destination.Search, scene = BROWSING) { shot.chooseTrending(app.kaeri.engine.model.TrendPeriod.TODAY) }

    @Test
    fun browse_trending_week() = shoot("tv-browse-trending-week", start = Destination.Search, scene = BROWSING) {
        shot.chooseTrending(app.kaeri.engine.model.TrendPeriod.TODAY)
        shot.chooseTrending(app.kaeri.engine.model.TrendPeriod.WEEK)
    }

    /** Loop B on TV: the period chip chosen, the posters crossfade on standard, as frames 33 ms apart. */
    @Test
    fun browse_period_clip() = shoot("tv-browse-period-clip-end", start = Destination.Search, scene = BROWSING) {
        shot.chooseTrending(app.kaeri.engine.model.TrendPeriod.TODAY)
        settle()
        compose.mainClock.autoAdvance = false
        shot.chooseTrending(app.kaeri.engine.model.TrendPeriod.WEEK)
        var now = 0L
        for (ms in 0L..900L step 33L) {
            compose.mainClock.advanceTimeBy(ms - now)
            now = ms
            compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-browse-period-clip-$ms.png")
        }
        compose.mainClock.autoAdvance = true
        settle()
    }

    @Test
    fun browse_results() = shoot("tv-browse-results", query = "hoshi", scene = BROWSING)

    /** [change] captured as frames 33 ms apart, the clock held between them. */
    private fun frames(name: String, change: () -> Unit) {
        settle()
        compose.mainClock.autoAdvance = false
        change()
        var now = 0L
        for (ms in 0L..900L step 33L) {
            compose.mainClock.advanceTimeBy(ms - now)
            now = ms
            compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/$name-$ms.png")
        }
        compose.mainClock.autoAdvance = true
        settle()
    }

    private fun dubArrives() = shot.apply((900002u..900006u).map { Event.TitleDub(it, app.kaeri.engine.model.DubExtent(through = 3u, complete = false)) })

    /** Loop A on TV: the dub part fades in on the end of each card's count line. */
    @Test
    fun browse_dub_arrives_clip() = shoot("tv-browse-dub-clip-end", query = "hoshi", scene = BROWSING) { frames("tv-browse-dub-clip") { dubArrives() } }

    @Test
    fun browse_dub_arrives_clip_removed() = shoot("tv-browse-dub-removed-clip-end", query = "hoshi", scene = BROWSING, removed = true) { frames("tv-browse-dub-removed-clip") { dubArrives() } }

    /** Loop B on TV with Remove animations on: the shelf still crossfades. */
    @Test
    fun browse_period_clip_removed() = shoot("tv-browse-period-removed-clip-end", start = Destination.Search, scene = BROWSING, removed = true) {
        shot.chooseTrending(app.kaeri.engine.model.TrendPeriod.TODAY)
        frames("tv-browse-period-removed-clip") { shot.chooseTrending(app.kaeri.engine.model.TrendPeriod.WEEK) }
    }

    /** Surprise me on Planning: a tonal pill ending the header row, after the tabs. */
    @Test
    fun browse_planning_surprise() = shoot("tv-browse-planning-surprise", start = Destination.Library, scene = BROWSING) {
        compose.onNodeWithText("Planning", substring = true).performSemanticsAction(SemanticsActions.OnClick)
        settle()
        compose.onNodeWithText("Surprise me").assertExists()
    }

    /** Another on TV: the title page crossfades to the pick, also with Remove animations on. */
    @Test
    fun browse_another_clip() = shoot("tv-browse-another-clip-end", start = Destination.Search, scene = BROWSING) {
        shot.apply(listOf(Event.Surprise(app.kaeri.engine.model.SurprisePool.Planning, app.kaeri.engine.model.SurpriseOutcome.Picked(900001u, true))))
        settle()
        frames("tv-browse-another-clip") { shot.surprise(app.kaeri.engine.model.SurprisePool.Planning, inPlace = true); shot.apply(listOf(Event.Surprise(app.kaeri.engine.model.SurprisePool.Planning, app.kaeri.engine.model.SurpriseOutcome.Picked(900003u, false)))) }
    }

    @Test
    fun browse_another_clip_removed() = shoot("tv-browse-another-removed-clip-end", start = Destination.Search, scene = BROWSING, removed = true) {
        shot.apply(listOf(Event.Surprise(app.kaeri.engine.model.SurprisePool.Planning, app.kaeri.engine.model.SurpriseOutcome.Picked(900001u, true))))
        settle()
        frames("tv-browse-another-removed-clip") { shot.surprise(app.kaeri.engine.model.SurprisePool.Planning, inPlace = true); shot.apply(listOf(Event.Surprise(app.kaeri.engine.model.SurprisePool.Planning, app.kaeri.engine.model.SurpriseOutcome.Picked(900003u, false)))) }
    }


    @Test
    fun browse_title_another() = shoot("tv-browse-title-another", start = Destination.Search, scene = BROWSING) {
        shot.apply(listOf(Event.Surprise(app.kaeri.engine.model.SurprisePool.Planning, app.kaeri.engine.model.SurpriseOutcome.Picked(900001u, true))))
    }

    // Episode synopses (the synopsis board, section 4): three cards across with text under each.

    /** The shelf with the next episode focused, its neighbours readable. */
    @Test
    fun title_episode_shelf() = shoot("tv-shelf", title = 900001u, episodes = app.kaeri.testkit.SynopsisFixtures::withSynopses) { toShelf() }

    /** Cards after the next episode: facts and a blurred still, the text covered. */
    @Test
    fun title_episode_shelf_protected() = shoot("tv-protected", title = 900001u, episodes = app.kaeri.testkit.SynopsisFixtures::withSynopses) {
        toShelf()
        press(Key.DirectionRight)
        settle()
    }

    /** A long series: a row of range chips above the shelf. */
    @Test
    fun title_episode_ranges() = shoot("tv-ranges", title = 900001u, episodes = app.kaeri.testkit.SynopsisFixtures::long) { toShelf() }

    /** Long press on OK: the episode sheet with the whole synopsis above the actions. */
    @Test
    fun title_episode_sheet() = shoot("tv-sheet", title = 900001u, episodes = app.kaeri.testkit.SynopsisFixtures::withSynopses) {
        toShelf()
        // The card's long click, which a held OK sends.
        compose.onNode(isFocused()).performSemanticsAction(SemanticsActions.OnLongClick)
        settle()
    }

    /** A long series: focus on a range chip that is not the one shown, above the shelf. */
    @Test
    fun title_episode_range_chips() = shoot("tv-range-chips", title = 900001u, episodes = app.kaeri.testkit.SynopsisFixtures::long) {
        toChips()
        toChip("Episodes 201")
    }

    /** Choosing another range: the cards crossfade in place, as frames 33 ms apart. */
    @Test
    fun title_episode_range_clip() = shoot("tv-range-clip-end", title = 900001u, episodes = app.kaeri.testkit.SynopsisFixtures::long) {
        toChips()
        toChip("Episodes 201")
        compose.mainClock.autoAdvance = false
        // The key alone: press() would run the clock past the crossfade.
        compose.onAllNodes(isRoot()).onLast().performKeyInput { pressKey(Key.DirectionCenter) }
        var now = 0L
        for (ms in 0L..900L step 33L) {
            compose.mainClock.advanceTimeBy(ms - now)
            now = ms
            compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-range-clip-$ms.png")
        }
        compose.mainClock.autoAdvance = true
        settle()
    }

    /** Along the range chips to the one starting [prefix]. */
    private fun toChip(prefix: String) {
        repeat(4) {
            if (focusedText().startsWith(prefix)) return
            press(Key.DirectionRight)
            settle()
        }
        error("no chip $prefix took focus: ${focusedText()}")
    }

    /** From the header down to the range chips over the shelf. */
    private fun toChips() {
        repeat(8) {
            if (focusedText().startsWith("Episodes ") || focusedLabel().startsWith("Episodes ")) return
            press(Key.DirectionDown)
            settle()
        }
        error("no range chip took focus: ${focusedText()} / ${focusedLabel()}")
    }

    /** The player's Episodes panel: focus on episode 6, and the footer under the list follows it. */
    @Test
    fun player_episodes() = playerShot("tv-player-episodes", prepare = { it.apply(listOf(Event.Episodes(900_001u, app.kaeri.testkit.SynopsisFixtures.table(900_001u)))) }) { model ->
        compose.runOnUiThread {
            model.apply(
                Event.PlayerUi(
                    1u,
                    PlayerUi.Menus(
                        episodes = app.kaeri.testkit.SynopsisFixtures.menu(app.kaeri.testkit.SynopsisFixtures.table(900_001u)),
                        sources = emptyList(),
                        translation = Translation.SUB,
                        upscaling = MenuChoices("off"),
                        toneMapping = null,
                        nightMode = false,
                    ),
                ),
            )
        }
        repeat(6) { if (focusedText() != "Episodes") press(Key.DirectionRight) }
        assertEquals("Episodes", focusedText())
        press(Key.DirectionCenter)
        settle()
        press(Key.DirectionUp)
        settle()
    }

    /** Down from the header to the Episodes shelf, which opens focused on the next episode. */
    private fun toShelf() {
        repeat(6) {
            if (focusedLabel().contains("E7")) return
            press(Key.DirectionDown)
            settle()
        }
    }

    /**
     * Source for this title from the title page's More, by the D-pad alone: the panel lists Automatic
     * and each source with its coverage or note, focus on the chosen one, long names cut short.
     */
    @Test
    fun title_source_picker() = shoot("tv-source-picker", title = 900001u) { openSourcePicker() }

    /** The same panel at 720p, where the rows must still fit the panel's 400 dp column. */
    @Test
    @Config(qualifiers = "w640dp-h360dp-land-television-xhdpi")
    fun title_source_picker_720p() = shoot("tv-source-picker-720p", title = 900001u) { openSourcePicker() }

    /** Nothing pinned: Automatic is the chosen row and holds the focus, the long name cut short. */
    @Test
    fun title_source_picker_automatic() = shoot("tv-source-picker-automatic", title = 900001u) { openSourcePicker(pinned = false) }

    @Test
    @Config(qualifiers = "w640dp-h360dp-land-television-xhdpi")
    fun title_source_picker_automatic_720p() = shoot("tv-source-picker-automatic-720p", title = 900001u) { openSourcePicker(pinned = false) }

    /** Center on a source pins it, closes the panel and sends the choice. */
    @Test
    fun source_picker_picks_with_center() = shoot(null, title = 900001u) {
        openSourcePicker()
        // Up from the chosen release, past its source, to the one above.
        repeat(5) { if (!focusedText().startsWith("Mukashi Archive")) press(Key.DirectionUp) }
        assertTrue("focus reaches the long name: ${focusedText()}", focusedText().startsWith("Mukashi Archive"))
        press(Key.DirectionCenter)
        assertTrue(
            "the choice is sent",
            shot.waiting.contains(Command.SetProviderPreference(900001u, "mukashi-archive")),
        )
        assertTrue("the panel closed", compose.onAllNodesWithText("Automatic").fetchSemanticsNodes().isEmpty())
    }

    private fun pickerOptions(pinned: Boolean = true) = listOf(
        SourceOption("hotaru-open-archive", "Hotaru Open Archive", 13u, 13u, false, null, emptyList(), null),
        SourceOption("mukashi-archive", "Mukashi Archive With A Very Long Name That Cannot Possibly Fit", 6u, 13u, false, null, emptyList(), null),
        SourceOption(
            "torrents", "Torrent playback", 12u, 13u, pinned, null,
            listOf(
                SourceCandidate(id = "batch-1080", providerId = "torrents", title = "Stardust Wayfarer complete batch", quality = 1080u, label = "From a trusted uploader", size = "14.2 GiB", dualAudio = true, dubbed = false, autoPick = true),
                SourceCandidate(id = "single-1080", providerId = "torrents", title = "Stardust Wayfarer 01", quality = 1080u, size = "1.1 GiB", dualAudio = false, dubbed = false, autoPick = false),
                SourceCandidate(id = "single-720", providerId = "torrents", title = "Stardust Wayfarer 01", quality = 720u, size = "480 MiB", dualAudio = false, dubbed = false, autoPick = false),
            ),
            "single-1080".takeIf { pinned },
        ),
        SourceOption("fumi-archive", "Fumi Archive", 0u, 13u, false, SourceNote.Resting, emptyList(), null),
        SourceOption("old-reel", "Old Reel", 0u, 13u, false, SourceNote.Failed("Timed out after 20 seconds"), emptyList(), null),
    )

    /** Focus More, open it, and choose Source for this title, as the remote would. */
    private fun openSourcePicker(pinned: Boolean = true) {
        compose.onNodeWithContentDescription("More").requestFocus()
        compose.waitForIdle()
        press(Key.DirectionCenter)
        downTo("Source for this title")
        press(Key.DirectionCenter)
        shot.apply(Event.SourceOptions(900001u, pickerOptions(pinned)))
        settle()
        val first = if (pinned) "Stardust Wayfarer 01" else "Automatic"
        assertTrue("the chosen row holds the focus: ${focusedText()}", focusedText().startsWith(first))
    }

    @Test
    fun calendar() = shoot("tv-calendar", start = Destination.Calendar)

    @Test
    fun seasonal() = shoot("tv-seasonal", start = Destination.Seasonal)

    @Test
    fun library() = shoot("tv-library", start = Destination.Library)

    @Test
    fun settings() = shoot("tv-settings", start = Destination.Settings)

    /** Back from a title page puts the focus back on the card that opened it. */
    @Test
    fun back_returns_to_the_opener() = shoot(null) {
        press(Key.DirectionDown)
        val opener = focusedText()
        press(Key.DirectionCenter)
        settle()
        assertTrue("a title page is open", opener != focusedText())
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        settle()
        assertEquals(opener, focusedText())
    }

    /** The player in the opening at 2:31 of 24:02, the chrome up as after a key. */
    @Test
    fun player() = playerShot("tv-player") {}

    /** A long show wraps to a second line over the episode, never cut short (F99). */
    @Test
    fun player_long_title() = playerShot("tv-player-long-title", show = "Stardust Wayfarer and the Lanterns of the Far Northern Sea") {}

    /** The seek bar with the engine's opening and ending marks and what is buffered ahead of the played part. */
    @Test
    fun player_buffered() = playerShot("tv-player-buffered") { model ->
        compose.runOnUiThread {
            model.apply(Event.PlayerTimeline(1u, listOf(TimelineMark(SkipKind.OPENING, 130.0, 220.0), TimelineMark(SkipKind.ENDING, 1291.0, 1381.0))))
            model.apply(Event.PlayerBuffered(1u, listOf(TimeRange(0.0, 480.0), TimeRange(700.0, 760.0))))
        }
    }

    /** The subtitles stand above the chrome while it is up, and go back down once it hides. */
    @Test
    fun subtitles_rise_above_the_controls() {
        fun subPos() = (playerMpv!!.calls.filterIsInstance<MpvCall.Set>().lastOrNull { it.property == "sub-pos" }?.value as? MpvValue.Text)?.value?.toDoubleOrNull()
        var up: Double? = null
        playerShot(null) {
            up = subPos()
            time = CHROME_HIDE + 1_000
        }
        // The model's ticker reads its clock on the main looper, every 250 ms.
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(1))
        compose.mainClock.advanceTimeBy(2_000)
        compose.waitForIdle()
        assertTrue("lifted while the chrome is up: $up", up != null && up!! < 80.0)
        assertEquals(100.0, subPos()!!, 0.5)
    }

    /** The chrome gone again, the skip offer holding Center in the bottom right. */
    /**
     * The panel's Sources tab 4 s after it asked, focus on a source still asked (player panel
     * board, Sources loading): the row fills silk and its spinner turns ground, OK does nothing,
     * and focus stays on the row as it answers.
     */
    @Test
    fun player_sources_loading() = playerShot("tv-player-sources-loading", prepare = { it.apply(Event.SourceOptions(900_001u, loadingOptions())) }) { model ->
        compose.runOnUiThread { model.openPanel(app.kaeri.player.PanelTab.Sources) }
        settle()
        sourcesAnswer(model, 4_000)
        repeat(12) {
            if (compose.onAllNodes(hasTestTag("tv-panel-choice-Second example") and isFocused()).fetchSemanticsNodes().isNotEmpty()) return@repeat // i18n-skip
            press(Key.DirectionDown)
        }
        compose.onNodeWithTag("tv-panel-choice-Second example").assertIsFocused() // i18n-skip
        compose.onAllNodesWithText("Asking · 4 s", useUnmergedTree = true).onFirst().assertExists() // i18n-skip
        val before = sentCommands.size
        press(Key.DirectionCenter)
        assertTrue("OK on a source still asked sends nothing", sentCommands.drop(before).none { it is app.kaeri.engine.model.Command.SwitchSource })
    }.also {
        // It times out at 20 s: its line says so, and focus stays where it was.
        sourcesAnswered("Second example", ListingState.Missed(app.kaeri.engine.model.ListingMiss.TimedOut)) // i18n-skip
        compose.onNodeWithTag("tv-panel-choice-Second example").assertIsFocused() // i18n-skip
        compose.onNodeWithText("Took too long", useUnmergedTree = true).assertExists() // i18n-skip
    }

    private var sourceRows = emptyList<SourceListing>()
    private var sourcesModel: PlayerModel? = null

    /** The Sources tab's rows as the engine says them, from the first event at once until [at] ms after the tab asked. */
    private fun sourcesAnswer(model: PlayerModel, at: Long) {
        sourcesModel = model
        val asked = time
        sourceRows = loadingRows()
        val rows = sourceRows
        compose.runOnUiThread { model.apply(Event.SourcesProgress(900_001u, "7", rows)) }
        fun release(provider: String, n: Int) = SourceCandidate(
            id = "$provider-r$n", providerId = provider, providerName = "", title = "Episode 07 [${1080 - n * 100}p]", // i18n-skip
            quality = 1080u, label = null, size = null, dualAudio = false, dubbed = false, autoPick = n == 1,
        )
        val answers = listOf(
            450L to ("Home server" to ListingState.Listed(listOf(release("home-server", 1)))), // i18n-skip
            1_300L to ("Media folder" to ListingState.Missed(app.kaeri.engine.model.ListingMiss.Ambiguous)), // i18n-skip
            2_400L to ("Example index" to ListingState.Listed((1..5).map { release("example-index", it) })), // i18n-skip
            6_200L to ("Archive example" to ListingState.Missed(app.kaeri.engine.model.ListingMiss.Failed)), // i18n-skip
        )
        for ((after, answer) in answers.filter { it.first <= at }) {
            time = asked + after
            sourcesAnswered(answer.first, answer.second)
        }
        time = asked + at
        compose.runOnUiThread { model.poke() }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
    }

    /** The sources after the one playing, in the order set in Sources, as the engine first says them. */
    private fun loadingRows(): List<SourceListing> {
        fun row(name: String, state: ListingState) = SourceListing(name.lowercase().replace(' ', '-'), name, state)
        return listOf(
            row("Home server", ListingState.Asking), row("Example index", ListingState.Asking), row("Media folder", ListingState.Asking), // i18n-skip
            row("Second example", ListingState.Asking), row("Archive example", ListingState.Asking), row("Old example", ListingState.Off), // i18n-skip
        )
    }

    /** What each of them covers, as Sources says it: the coverage line of a source that lists releases. */
    private fun loadingOptions() = loadingRows().map {
        app.kaeri.engine.model.SourceOption(
            providerId = it.providerId, name = it.name, covered = 9u, of = 9u, pinned = false,
            note = if (it.state is ListingState.Off) app.kaeri.engine.model.SourceNote.Off else null, releases = emptyList(),
        )
    }

    /** [name]'s row answers [state], said with every row as the engine says them. */
    private fun sourcesAnswered(name: String, state: ListingState) {
        sourceRows = sourceRows.map { if (it.name == name) it.copy(state = state) else it }
        val rows = sourceRows
        compose.runOnUiThread { sourcesModel?.apply(Event.SourcesProgress(900_001u, "7", rows)) }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
    }

    @Test
    fun player_skip() = playerShot("tv-player-skip") { time = CHROME_HIDE + 1_000 }

    /** A service's page this TV cannot open: the QR code, and Send to phone while a phone is paired. */
    @Test
    fun not_installed() = notInstalledShot("tv-not-installed", null)

    @Test
    fun send_to_phone_sent() = notInstalledShot("tv-send-sent", FfiLinkSent.Sent(1u))

    @Test
    fun send_to_phone_held() = notInstalledShot("tv-send-held", FfiLinkSent.Held)

    @Test
    fun send_to_phone_refused() = notInstalledShot("tv-send-refused", FfiLinkSent.Refused)

    private fun notInstalledShot(name: String, outcome: FfiLinkSent?) {
        val host = ActionsHost()
        val context = androidx.test.core.app.ApplicationProvider.getApplicationContext<android.content.Context>()
        host.open(notInstalledPanel(context, "Hikari Library", "https://watch.example/title/900001", outcome?.let { { _: String -> it } }))
        compose.setContent { TvTheme { Box(Modifier.fillMaxSize().background(ObiSilk.Ground)) { ActionsPanel(host) } } }
        compose.waitForIdle()
        if (outcome != null) {
            compose.onNodeWithText("Send to phone").performSemanticsAction(SemanticsActions.OnClick)
            compose.waitForIdle()
        }
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/$name.png")
    }

    // Skip intro: the marking panel at each step, the prompts, the sharing question and the list.

    private fun tvMarking(name: String, state: SkipMarkFixture, at: Double = 151.0) = playerShot(name) { model ->
        compose.runOnUiThread {
            playerMpv!!.emit(MpvEvent.property("time-pos", MpvValue.Real(at)))
            model.apply(Event.PlayerSkipMark(1u, skipMarkFixture(state)))
        }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
    }

    @Test
    fun skip_start() = tvMarking("tv-skip-start", SkipMarkFixture.START, 90.0)

    @Test
    fun skip_end() = tvMarking("tv-skip-end", SkipMarkFixture.END, 150.0)

    @Test
    fun skip_review() = tvMarking("tv-skip-review", SkipMarkFixture.REVIEW)

    @Test
    fun skip_too_short() = tvMarking("tv-skip-too-short", SkipMarkFixture.TOO_SHORT)

    @Test
    fun skip_shares() = tvMarking("tv-skip-shares", SkipMarkFixture.SHARES)

    /** "Wrong opening times?" in the corner, Mark focused beside Report. */
    @Test
    fun skip_wrong() = playerShot("tv-skip-wrong") { model ->
        time = CHROME_HIDE + 1_000
        compose.runOnUiThread { model.apply(Event.PlayerSkipPrompt(1u, SkipPrompt.WrongTimes(SkipKind.OPENING))) }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        assertEquals("Mark", focusedText())
    }

    /** "Was that the opening?" with Mark it focused. */
    @Test
    fun skip_was_opening() = playerShot("tv-skip-was-opening") { model ->
        time = CHROME_HIDE + 1_000
        compose.runOnUiThread { model.apply(Event.PlayerSkipPrompt(1u, SkipPrompt.WasOpening(130.0, 220.0))) }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        assertEquals("Mark it", focusedText())
    }

    /** The question the first Save asks. */
    @Test
    fun skip_share() = playerShot("tv-skip-share") { model ->
        compose.runOnUiThread { model.apply(Event.PlayerSkipPrompt(1u, SkipPrompt.Share)) }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
    }

    /** The Skip times panel from the button row. */
    @Test
    fun skip_times() = playerShot("tv-skip-times") { model ->
        compose.runOnUiThread {
            model.apply(
                Event.PlayerTimeline(
                    1u,
                    listOf(
                        TimelineMark(SkipKind.OPENING, 130.0, 220.0, SkipOrigin.ANI_SKIP),
                        TimelineMark(SkipKind.ENDING, 1291.0, 1381.0, SkipOrigin.YOURS),
                    ),
                ),
            )
        }
        repeat(8) { if (focusedText() != "Skip times") press(Key.DirectionRight) }
        assertEquals("Skip times", focusedText())
        press(Key.DirectionCenter)
    }

    // Found skip times: the engine's fixture scenes on the TV, as the board draws them.

    private fun tvFound(name: String?, state: FoundSkipFixture, focus: String? = null, hide: Boolean = true, removed: Boolean = false) = playerShot(name, removed) { model ->
        val scene = foundSkipScene(state)
        if (hide) time = CHROME_HIDE + 1_000
        compose.runOnUiThread {
            playerMpv!!.emit(MpvEvent.property("time-pos", MpvValue.Real(scene.position)))
            for (ui in scene.ui) model.apply(Event.PlayerUi(1u, ui))
            model.apply(Event.PlayerTimeline(1u, scene.marks))
            scene.prompt?.let { model.apply(Event.PlayerSkipPrompt(1u, it)) }
            scene.mark?.let { model.apply(Event.PlayerSkipMark(1u, it)) }
        }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        focus?.let { assertEquals(it, focusedText()) }
    }

    @Test
    fun found_skip() = tvFound("tv-found-skip", FoundSkipFixture.SKIP)

    /** The card, focus on Yes. */
    @Test
    fun found_prompt() = tvFound("tv-found-prompt", FoundSkipFixture.PROMPT, focus = "Yes")

    /** Right walks the card's buttons from Yes, and the card keeps the focus. */
    @Test
    fun found_prompt_focus_walks() {
        tvFound("tv-found-prompt-walk", FoundSkipFixture.PROMPT, focus = "Yes")
        press(Key.DirectionRight)
        assertEquals("Adjust", focusedText())
        press(Key.DirectionRight)
        assertEquals("Don't ask again", focusedText())
    }

    @Test
    fun found_saved() = tvFound("tv-found-saved", FoundSkipFixture.SAVED)

    @Test
    fun found_never() = tvFound("tv-found-never", FoundSkipFixture.NEVER)

    /** Adjust's review, focus on Watch the edges. */
    @Test
    fun found_review() = tvFound("tv-found-review", FoundSkipFixture.REVIEW, focus = "Watch the edges", hide = false)

    @Test
    fun found_undo() = tvFound("tv-found-undo", FoundSkipFixture.UNDO)

    /** Settings, Playback, with finding paused by low storage. */
    @Test
    fun found_settings_paused() = shoot("tv-found-settings-paused", section = "Playback", then = {
        val view = shot.settings.view.value!!
        shot.apply(listOf(Event.Settings(view.copy(skipFindPaused = SkipFindPause.STORAGE))))
        settle()
        // The row is below the first screenful: the way down is how the list scrolls.
        press(Key.DirectionRight)
        var presses = 0
        while (compose.onAllNodesWithText("Paused until", substring = true).fetchSemanticsNodes().isEmpty() && presses++ < 14) press(Key.DirectionDown)
        compose.onNodeWithText("Find skip times from the audio").assertExists()
        compose.onNodeWithText("Paused until", substring = true).assertExists()
    })

    /** Settings, Playback, Watch together: Your name in rooms, the kind of device until one is set. */
    @Test
    fun settings_room_name() = shoot("tv-settings-room-name", section = "Playback", then = {
        shot.apply(listOf(Event.RoomName(app.kaeri.engine.model.RoomNameView(chosen = null, device = "Android TV", max = 24u)))) // i18n-skip
        settle()
        press(Key.DirectionRight)
        var presses = 0
        while (!focusedText().startsWith("Your name in rooms") && presses++ < 30) press(Key.DirectionDown) // i18n-skip
        compose.onNodeWithText("Your name in rooms").assertExists() // i18n-skip
    })

    /** OK on the row: the full-screen entry, its field focused for the TV's keyboard. */
    @Test
    fun settings_room_name_entry() = shoot(null, section = "Playback", then = {
        shot.apply(listOf(Event.RoomName(app.kaeri.engine.model.RoomNameView(chosen = "Ada", device = "Android TV", max = 24u)))) // i18n-skip
        settle()
        press(Key.DirectionRight)
        var presses = 0
        while (!focusedText().startsWith("Your name in rooms") && presses++ < 30) press(Key.DirectionDown) // i18n-skip
        // The entry's focused field blinks its cursor while its window has focus: the clock is held.
        compose.mainClock.autoAdvance = false
        press(Key.DirectionCenter)
        settle()
        // The entry is a window of its own over Settings.
        captureScreenRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-settings-room-name-entry.png")
    })

    /** Left walks back along the card's buttons: Yes, Adjust, Don't ask again, then Left to Adjust. */
    @Test
    fun found_prompt_left_walks_back() {
        tvFound("tv-found-prompt-left", FoundSkipFixture.PROMPT, focus = "Yes")
        press(Key.DirectionRight)
        press(Key.DirectionRight)
        assertEquals("Don't ask again", focusedText())
        press(Key.DirectionLeft)
        assertEquals("Adjust", focusedText())
        press(Key.DirectionLeft)
        assertEquals("Yes", focusedText())
    }

    /** [change]s done at their times and the root captured every 33 ms until [end], the clock held between. */
    private fun frames(name: String, end: Long, changes: List<Pair<Long, () -> Unit>>) {
        compose.mainClock.autoAdvance = false
        var now = 0L
        for (ms in 0L..end step 33L) {
            changes.filter { it.first in (if (ms == 0L) 0L else now + 1)..ms }.forEach { it.second() }
            compose.mainClock.advanceTimeBy(ms - now)
            now = ms
            compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/$name-$ms.png")
        }
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
    }

    private fun key(key: Key): () -> Unit = { compose.onAllNodes(isRoot()).onLast().performKeyInput { pressKey(key) } }

    /** Loop D: focus on the card from Yes, Right, Right, then Left back to Adjust: the fill moves on quick, the button grows to 1.05. */
    @Test
    fun found_focus_clip() {
        tvFound(null, FoundSkipFixture.PROMPT, focus = "Yes")
        frames("tv-found-focus-clip", 2_400, listOf(300L to key(Key.DirectionRight), 1_000L to key(Key.DirectionRight), 1_700L to key(Key.DirectionLeft)))
        assertEquals("Adjust", focusedText())
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-found-focus-clip-end.png")
    }

    /** Loop D with Remove animations on: the fill moves and the scale is dropped. */
    @Test
    fun found_focus_clip_removed() {
        tvFound(null, FoundSkipFixture.PROMPT, focus = "Yes", removed = true)
        frames("tv-found-focus-removed-clip", 2_400, listOf(300L to key(Key.DirectionRight), 1_000L to key(Key.DirectionRight), 1_700L to key(Key.DirectionLeft)))
        assertEquals("Adjust", focusedText())
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-found-focus-removed-clip-end.png")
    }

    private fun pausedLine(on: Boolean) = {
        val view = shot.settings.view.value!!
        shot.apply(listOf(Event.Settings(view.copy(skipFindPaused = if (on) SkipFindPause.STORAGE else null))))
    }

    /** Down from the first row to the Find skip times row, which the list scrolls into view. */
    private fun toFindRow() {
        press(Key.DirectionRight)
        var presses = 0
        while (!focusedText().startsWith("Find skip times") && presses++ < 14) press(Key.DirectionDown)
        assertTrue("focus reached the find row", focusedText().startsWith("Find skip times"))
    }

    /** Loop E: low storage pauses finding at 0.6 s and it resumes at 3.6 s; the line opens and closes under the row on standard. */
    @Test
    fun found_settings_clip() = shoot("tv-found-settings-clip-end", section = "Playback", then = {
        toFindRow()
        frames("tv-found-settings-clip", 4_800, listOf(600L to { pausedLine(true)() }, 3_600L to { pausedLine(false)() }))
    })

    @Test
    fun found_settings_clip_removed() = shoot("tv-found-settings-removed-clip-end", section = "Playback", removed = true, then = {
        toFindRow()
        frames("tv-found-settings-removed-clip", 4_800, listOf(600L to { pausedLine(true)() }, 3_600L to { pausedLine(false)() }))
    })


    /** Back closes the card unanswered. */
    @Test
    fun found_prompt_back_dismisses() = tvFound("tv-found-prompt-back", FoundSkipFixture.PROMPT).also {
        compose.runOnUiThread {
            listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP).forEach { compose.activity.dispatchKeyEvent(KeyEvent(it, KeyEvent.KEYCODE_BACK)) }
        }
        compose.mainClock.advanceTimeBy(600)
        compose.waitForIdle()
        assertTrue("Back dismissed the card", sentCommands.any { it.toString().contains("DismissSkipPrompt") })
    }

    /** Back steps the marking panel back, then closes it. */
    @Test
    fun back_closes_the_marking_panel() = playerShot(null) { model ->
        compose.runOnUiThread { model.apply(Event.PlayerSkipMark(1u, skipMarkFixture(SkipMarkFixture.REVIEW))) }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        compose.runOnUiThread {
            listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP).forEach {
                compose.activity.dispatchKeyEvent(KeyEvent(it, KeyEvent.KEYCODE_BACK))
            }
        }
        compose.mainClock.advanceTimeBy(600)
        compose.waitForIdle()
        assertTrue("Back was sent to the engine", sentCommands.any { it.toString().contains("CancelSkipMark") })
    }

    /** Settings › Remotes › Pair a phone: the QR code, the code beside it, and Done. */
    @Test
    fun pair() {
        compose.setContent {
            TvTheme {
                PairPage(name = "Den", code = "042917", link = PAIR_LINK, address = "192.168.1.20:47811", onClose = {})
            }
        }
        compose.waitForIdle()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-pair.png")
    }

    /** A phone asked to pair: its code over the browse UI, Cancel focused. */
    @Test
    fun pair_request() {
        compose.setContent {
            TvTheme { PairRequestDialog(PairRequest("042917", "Mika's phone"), onCancel = {}) }
        }
        compose.waitForIdle()
        captureScreenRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-pair-request.png")
    }

    /** Up Next as the ending starts: its card bottom right, Play now focused. */
    @Test
    fun player_up_next() = playerShot("tv-player-up-next") { model ->
        time = CHROME_HIDE + 1_000
        compose.runOnUiThread {
            model.apply(Event.PlayerUi(1u, PlayerUi.UpNext(NextEpisode("8", "A Town Without Night", null), true, 148.0, 10u, 3u)))
        }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        assertEquals("Play now", focusedText())
    }

    /** The Info panel: the episode, then how it plays. */
    @Test
    fun player_info() = playerShot("tv-player-info") { model ->
        // The chrome is up with focus on Play: Right along the buttons to Info.
        repeat(6) { if (focusedText() != "Info") press(Key.DirectionRight) }
        assertEquals("Info", focusedText())
        // The engine's summary, as it says it from the file playing, a stream here.
        compose.runOnUiThread { model.apply(Event.PlayerStats(1u, playerStatsFixture(StatsFixture.PLAYING))) }
        press(Key.DirectionCenter)
    }

    /** The remote's Back closes an open panel, and the player stays. */
    @Test
    fun back_closes_a_player_panel() = playerShot(null) { model ->
        repeat(6) { if (focusedText() != "Info") press(Key.DirectionRight) }
        press(Key.DirectionCenter)
        // The panel's title alone: the chrome under it is hidden from a screen reader while it is open.
        assertEquals("the panel is open", 1, compose.onAllNodesWithText("Info").fetchSemanticsNodes().size)
        assertEquals("the panel is titled", 1, compose.onAllNodes(hasText("Info") and SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading)).fetchSemanticsNodes().size)
        // Through the activity, as a remote's key comes, not the dispatcher.
        compose.runOnUiThread {
            listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP).forEach {
                compose.activity.dispatchKeyEvent(KeyEvent(it, KeyEvent.KEYCODE_BACK))
            }
        }
        compose.mainClock.advanceTimeBy(600)
        compose.waitForIdle()
        assertEquals("the panel is closed", 1, compose.onAllNodesWithText("Info").fetchSemanticsNodes().size)
        assertEquals("its title is gone", 0, compose.onAllNodes(hasText("Info") and SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading)).fetchSemanticsNodes().size)
        assertTrue("the player is still up", model.isPresented)
    }

    /** Info opens on Show live stats, under the Stats for nerds lines. */
    @Test
    fun player_info_live_stats_row() = playerShot("tv-player-info-live-row") { model ->
        repeat(6) { if (focusedText() != "Info") press(Key.DirectionRight) }
        compose.runOnUiThread { model.apply(Event.PlayerStats(1u, playerStatsFixture(StatsFixture.PLAYING))) }
        press(Key.DirectionCenter)
        assertEquals("Show live stats", focusedText())
    }

    /**
     * Show live stats closes Info and puts the full rows top leading, Buffer amber while starved;
     * Info is gone and the engine was asked to sample.
     */
    @Test
    fun player_live_stats() = playerShot("tv-player-live-stats") { model ->
        repeat(6) { if (focusedText() != "Info") press(Key.DirectionRight) }
        press(Key.DirectionCenter)
        press(Key.DirectionCenter)
        assertTrue("live stats are on", model.statsShown)
        assertTrue("the engine was asked to sample", sentCommands.any { it.toString().contains("Stats(") && it.toString().contains("true") })
        compose.runOnUiThread { model.apply(Event.PlayerStats(1u, playerStatsFixture(StatsFixture.BUFFERING))) }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        assertEquals("Info closed", 0, compose.onAllNodes(hasText("Info") and SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading)).fetchSemanticsNodes().size)
        // The panel reads as one description, so its columns are checked on the model it draws.
        val (playback, stream) = app.kaeri.tv.player.liveColumns(model.statsPanel?.rows.orEmpty())
        assertEquals("the stream's column", listOf("Source", "Buffer", "Network"), stream.map { it.label })
        assertEquals("playback starts the left column", "Video", playback.first().label)
        assertTrue("nothing is in both", playback.none { it.label in stream.map { s -> s.label } })
    }

    /** The live stats of a torrent: the swarm's rows under Buffer in the stream's column. */
    @Test
    fun player_live_stats_torrent() = playerShot("tv-player-live-stats-torrent") { model ->
        repeat(6) { if (focusedText() != "Info") press(Key.DirectionRight) }
        press(Key.DirectionCenter)
        press(Key.DirectionCenter)
        assertTrue("live stats are on", model.statsShown)
        compose.runOnUiThread { model.apply(Event.PlayerStats(1u, playerStatsFixture(StatsFixture.TORRENT))) }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        // The panel reads as one description, so its columns are checked on the model it draws.
        val (playback, stream) = app.kaeri.tv.player.liveColumns(model.statsPanel?.rows.orEmpty())
        assertEquals(listOf("Source", "Buffer", "Network", "Peers", "Pieces", "Uploaded"), stream.map { it.label })
        assertEquals(listOf("Video", "Decoding", "Display", "Upscaling", "Dropped frames", "Audio", "Subtitles", "A/V sync"), playback.map { it.label })
    }

    /** Back closes the live stats before anything else; the player stays. */
    @Test
    fun back_closes_live_stats_first() = playerShot(null) { model ->
        repeat(6) { if (focusedText() != "Info") press(Key.DirectionRight) }
        press(Key.DirectionCenter)
        press(Key.DirectionCenter)
        compose.runOnUiThread { model.apply(Event.PlayerStats(1u, playerStatsFixture(StatsFixture.PLAYING))) }
        compose.waitForIdle()
        compose.runOnUiThread {
            listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP).forEach {
                compose.activity.dispatchKeyEvent(KeyEvent(it, KeyEvent.KEYCODE_BACK))
            }
        }
        compose.mainClock.advanceTimeBy(600)
        compose.waitForIdle()
        assertTrue("live stats are off", !model.statsShown)
        assertTrue("the player is still up", model.isPresented)
    }

    /**
     * The page's address shows once its server has bound on an IO thread, in real time, which the
     * test's clock does not wait for: a loaded machine reached the assertion first.
     */
    private fun awaitText(text: String) {
        compose.waitUntil(timeoutMillis = 10_000) { compose.onAllNodesWithText(text, substring = true).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText(text, substring = true).assertExists()
    }

    /** First launch's Welcome: Nagare, what Kaeri is, Continue focused. */
    @Test
    fun first_launch() = shoot("tv-first-launch", firstLaunch = true, scene = "fresh") {
        assertEquals("Continue", focusedText())
    }

    /** Settings, Sources with the demo: its row, from the demo_only scene. */
    @Test
    fun first_play_demo_source() = shoot("tv-first-play-demo-source", section = "Sources", scene = "demo_only") {
        press(Key.DirectionRight)
    }

    /** Settings, About with saving crash reports on and two reports kept. */
    @Test
    fun first_play_crash_saved() = shoot("tv-first-play-crash-saved", section = "About", scene = "crash_saved") {
        press(Key.DirectionRight)
        downTo("Report a bug")
    }

    /** Report a bug, full screen on the TV. */
    @Test
    fun first_play_report() = shoot("tv-first-play-report", section = "About", scene = "crash_saved") {
        press(Key.DirectionRight)
        downTo("Report a bug")
        press(Key.DirectionCenter)
        settle()
    }

    /** Home offline: the quiet line under the spotlight says from when it was kept. */
    @Test
    fun home_offline() = shoot("tv-home-offline", scene = HOME_WATCHING, offline = true) {
        val view = checkNotNull(shot.home.view.value)
        shot.apply(listOf(Event.Home(view.copy(offline = true, offlineSince = 1_761_900_000L))))
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        assertTrue(compose.onAllNodesWithText("Offline. Showing Home from", substring = true).fetchSemanticsNodes().isNotEmpty())
    }

    /** Settings › Add a plugin store, from Settings: the QR code for a phone, and Type the link. */
    /** Joining with an invite that works more than once: the store, then Your name (optional) above Join. */
    @Test
    fun join_group() = shoot("tv-join-group", start = Destination.Settings, pageHost = "192.0.2.10") {
        compose.runOnUiThread { nav.openJoinStore() }
        compose.mainClock.advanceTimeBy(1_000)
        val invited = InvitedStore(
            "http://127.0.0.1:8787/join/club#key", "Hilltop Plugins", "http://127.0.0.1:8787", "127.0.0.1", "9f3c1a2b77de0c41",
            alreadyJoined = false, owners = listOf("Ren"), plugins = emptyList(), deviceLabel = "TV", namesJoiner = true,
        )
        compose.runOnUiThread { shot.apply(listOf(Event.StorePreview(InvitePreview.Store(invited)))) }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
    }

    @Test
    fun join_store() = shoot("tv-join-store", start = Destination.Settings, pageHost = "192.0.2.10") {
        compose.runOnUiThread { nav.openJoinStore() }
        compose.mainClock.advanceTimeBy(3_000)
        compose.waitForIdle()
        assertEquals("Type the link", focusedText())
    }

    /** Kitsu's sign-in: the QR code for its page, and the whole address with the page's key. */
    @Test
    fun sign_in_kitsu() = shoot("tv-sign-in-kitsu", start = Destination.Settings, pageHost = "192.0.2.10") {
        compose.runOnUiThread { nav.openSignIn("kitsu") }
        compose.mainClock.advanceTimeBy(3_000)
        // The page's server starts on an IO thread, in real time the test clock does not hold.
        compose.waitUntil(timeoutMillis = 15_000) { compose.onAllNodesWithText("#k=", substring = true).fetchSemanticsNodes().isNotEmpty() }
        compose.waitForIdle()
        awaitText("#k=")
    }

    /** Settings › General › Language: the sheet of languages, a flag beside each name. */
    @Test
    fun language_sheet() = shoot("tv-language", section = "General") {
        press(Key.DirectionRight)
        downTo("Language")
        press(Key.DirectionCenter)
        settle()
    }

    /** Settings › General › Hidden titles: the sheet, each title with when it was hidden and Restore. */
    @Test
    fun hidden_titles() = shoot("tv-hidden-titles", section = "General") {
        press(Key.DirectionRight)
        settle()
        val now = System.currentTimeMillis() / 1000
        val hidden = listOf(900002u, 900003u, 900004u).mapNotNull { shot.titles[it] }.mapIndexed { i, entry ->
            HiddenTitle(entry = entry, untilAirs = i == 0, hiddenAt = now - (i + 1) * 3 * 86_400L)
        }
        shot.apply(listOf(Event.HiddenTitles(hidden)))
        downTo("Hidden titles")
        press(Key.DirectionCenter)
        settle()
    }

    /** Settings › Plugin stores: a joined store's sheet, then Leave, which asks before it leaves. */
    @Test
    fun store_leave_asks() = shoot("tv-store-leave", section = "PluginStores") {
        val row = StoreRow(
            id = "hilltop", name = "Hilltop Plugins", url = "https://plugins.hilltop.example", host = "plugins.hilltop.example",
            fingerprint = "9f3c 1a2b 77de 0c41", member = "Mika", owner = false, state = StoreState.Ready, checkedAt = null,
        )
        shot.apply(listOf(Event.Stores(listOf(row))))
        press(Key.DirectionRight)
        settle()
        downTo("Hilltop Plugins")
        press(Key.DirectionCenter)
        settle()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-store-sheet.png")
        downTo("Leave")
        press(Key.DirectionCenter)
        settle()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-store-leave-pressed.png")
        // Still joined: the dialog asks first.
        assertEquals(1, shot.stores.stores.value.size)
    }

    /** Settings › Sources, torrents off: the switch, and that torrents connect directly unless a proxy is set. */
    @Test
    fun torrents_off() = shoot("tv-torrents-off", section = "Sources") {
        press(Key.DirectionRight)
        downTo("Torrent playback")
    }

    /** Torrents on with no proxy: they connect directly, and the proxy toggle is off with no check row. */
    @Test
    fun torrents_direct() = shoot("tv-torrents-direct", section = "Sources", torrents = ProxyStatus.DIRECT) {
        press(Key.DirectionRight)
        downTo("Route torrent traffic through a proxy")
    }

    /** The switch turns torrents on at once, with nothing asked. */
    @Test
    fun torrents_switch_turns_on_at_once() = shoot(null, section = "Sources") {
        press(Key.DirectionRight)
        downTo("Torrent playback")
        press(Key.DirectionCenter)
        settle()
        assertTrue(shot.waiting.contains(Command.SetSetting(SettingKey.TORRENTS, SettingValue.Bool(true))))
    }

    /**
     * The proxy toggle turned on: the form, the page for the details (here on a TV no phone can
     * reach, as the JVM has no network), then Type it for the fields as pills and the password as dots.
     */
    @Test
    fun torrents_proxy_form() = shoot(null, section = "Sources", torrents = ProxyStatus.DIRECT) {
        press(Key.DirectionRight)
        downTo("Route torrent traffic through a proxy")
        press(Key.DirectionCenter)
        settle()
        assertEquals("Type it", focusedText())
        compose.onNodeWithText("Route torrent traffic through a proxy").assertExists()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-proxy-form.png")
        compose.onNodeWithText("Type it").performSemanticsAction(SemanticsActions.OnClick)
        settle()
        // The proxy's host and port, its user name, its password.
        val fields = compose.onAllNodes(hasSetTextAction())
        fields[0].performTextInput("proxy.example")
        fields[1].performTextInput("1080")
        fields[3].performTextInput("not-shown")
        fields[0].requestFocus()
        settle()
        // Drawn as dots, and marked a password, so TalkBack does not read it out.
        fields[3].assert(SemanticsMatcher.keyIsDefined(SemanticsProperties.Password))
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-type-it.png")
        // Done: the details, whole, as rows, and focus back on Type it.
        compose.onNodeWithText("Done").performSemanticsAction(SemanticsActions.OnClick)
        settle()
        assertEquals("Type it", focusedText())
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-ready.png")

        // Save checks the new proxy first, the other buttons locked and focus kept on it.
        repeat(4) { if (focusedText() != "Save") press(Key.DirectionLeft) }
        assertEquals("Save", focusedText())
        press(Key.DirectionCenter)
        compose.mainClock.advanceTimeBy(1_000)
        settle()
        assertEquals("Save", focusedText())
        compose.onNodeWithText(context.getString(TorrentWords.CHECKING_PROXY)).assertExists()
        compose.onNodeWithText("Type it").assertIsNotEnabled()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-proxy-form-checking.png")

        // Failed: nothing saved, the form stays open, and focus where it was.
        compose.runOnUiThread { shot.apply(listOf(Event.ProxyChecked(ProxyStatus.FAILED))) }
        settle()
        assertEquals("Save", focusedText())
        compose.onNodeWithText("Not saved", substring = true).assertExists()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-proxy-form-failed.png")
    }

    /** The page behind a real QR code with its address; after 10 minutes the code expires. */
    @Test
    fun torrents_proxy_page() = shoot(null, section = "Sources", torrents = ProxyStatus.DIRECT, pageHost = "192.0.2.10") {
        press(Key.DirectionRight)
        downTo("Route torrent traffic through a proxy")
        press(Key.DirectionCenter)
        settle()
        awaitText("http://192.0.2.10:")
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-change.png")
        compose.mainClock.advanceTimeBy(SignInPage.LIFETIME_MILLIS + 1_000)
        settle()
        compose.onNodeWithText("Code expired").assertExists()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-code-expired.png")
    }

    /** Turning the toggle off removes the proxy at once. */
    @Test
    fun torrents_proxy_toggle_off() = shoot(null, section = "Sources", torrents = ProxyStatus.PASSED, proxy = true) {
        press(Key.DirectionRight)
        downTo("Route torrent traffic through a proxy")
        press(Key.DirectionCenter)
        settle()
        assertTrue(shot.waiting.contains(Command.SetTorrentProxy(null)))
    }

    /** Torrents on behind a proxy, the check passed: its water dot and Check now. */
    @Test
    fun torrents_on() = shoot("tv-torrents-on", section = "Sources", torrents = ProxyStatus.PASSED, proxy = true) {
        press(Key.DirectionRight)
        downTo("Proxy check")
    }

    /** The check under way. */
    @Test
    fun torrents_checking() = shoot("tv-torrents-checking", section = "Sources", torrents = ProxyStatus.CHECKING, proxy = true) {
        press(Key.DirectionRight)
        downTo("Proxy check")
    }

    /** A failed check: its vermilion dot, and that torrents start once it passes. */
    @Test
    fun torrents_check_failed() = shoot("tv-torrents-check-failed", section = "Sources", torrents = ProxyStatus.FAILED, proxy = true) {
        press(Key.DirectionRight)
        downTo("Proxy check")
    }

    /** A saved proxy: Edit proxy… beside the proxy toggle, where it is and who it lets in. */
    @Test
    fun torrents_edit_proxy_row() = shoot("tv-torrents-edit-proxy-row", section = "Sources", torrents = ProxyStatus.PASSED, proxy = true) {
        press(Key.DirectionRight)
        downTo("Edit proxy…")
    }

    /** A saved proxy: Use UDP trackers under the proxy check, off, with why it matters. */
    @Test
    fun torrents_udp_trackers_row() = shoot("tv-torrents-udp-trackers-row", section = "Sources", torrents = ProxyStatus.PASSED, proxy = true) {
        press(Key.DirectionRight)
        downTo("Use UDP trackers")
    }

    /**
     * Edit proxy: the saved proxy filled in, Save focused. Save checks first: Checking the proxy,
     * then a failed check's reason with the saved proxy kept, then a passed one saves and closes.
     */
    @Test
    fun torrents_edit_proxy() = shoot(null, section = "Sources", torrents = ProxyStatus.PASSED, proxy = true) {
        press(Key.DirectionRight)
        downTo("Edit proxy…")
        press(Key.DirectionCenter)
        settle()
        assertEquals("Save", focusedText())
        compose.onNodeWithText("proxy.example:1080 · as mika").assertExists()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-edit-proxy.png")

        press(Key.DirectionCenter)
        compose.mainClock.advanceTimeBy(1_000)
        settle()
        assertEquals("Save", focusedText())
        compose.onNodeWithText(context.getString(TorrentWords.CHECKING_PROXY)).assertExists()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-edit-proxy-checking.png")

        compose.runOnUiThread { shot.apply(listOf(Event.ProxyChecked(ProxyStatus.FAILED))) }
        settle()
        assertEquals("Save", focusedText())
        compose.onNodeWithText("Not saved", substring = true).assertExists()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-edit-proxy-failed.png")

        // Tried again and passed: saved, and back on the row it came from.
        press(Key.DirectionCenter)
        settle()
        compose.runOnUiThread { shot.apply(listOf(Event.ProxyChecked(ProxyStatus.PASSED))) }
        settle()
        assertTrue(focusedText().startsWith("Edit proxy…"))
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-edit-proxy-saved.png")
    }

    /** Closing a torrents page puts focus back on the row that opened it, not on the section's first row. */
    @Test
    fun torrents_page_returns_to_its_row() = shoot(null, section = "Sources", torrents = ProxyStatus.PASSED, proxy = true) {
        press(Key.DirectionRight)
        downTo("Edit proxy…")
        press(Key.DirectionCenter)
        settle()
        compose.onNodeWithText("Cancel").performSemanticsAction(SemanticsActions.OnClick)
        settle()
        assertTrue(focusedText().startsWith("Edit proxy…"))
    }

    /** Edit proxy's Type it: the proxy's fields, and focus back on Type it once they are done. */
    @Test
    fun torrents_edit_proxy_type_it() = shoot(null, section = "Sources", torrents = ProxyStatus.PASSED, proxy = true) {
        press(Key.DirectionRight)
        downTo("Edit proxy…")
        press(Key.DirectionCenter)
        settle()
        compose.onNodeWithText("Type it").performSemanticsAction(SemanticsActions.OnClick)
        settle()
        // Named whatever they hold, the filled ones as the empty.
        compose.onNodeWithContentDescription("Proxy host").assertExists()
        compose.onNodeWithContentDescription("Password, if asked").assertExists()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-edit-proxy-type-it.png")
        compose.onNodeWithText("Done").performSemanticsAction(SemanticsActions.OnClick)
        settle()
        assertEquals("Type it", focusedText())
    }

    /** Offline, Edit proxy's check cannot reach the proxy: it fails, and the saved proxy is kept. */
    @Test
    fun torrents_edit_proxy_offline() = shoot(null, section = "Sources", torrents = ProxyStatus.PASSED, proxy = true, offline = true) {
        press(Key.DirectionRight)
        downTo("Edit proxy…")
        press(Key.DirectionCenter)
        settle()
        press(Key.DirectionCenter)
        // A slow network: half a minute in, still checking.
        compose.mainClock.advanceTimeBy(30_000)
        settle()
        compose.onNodeWithText(context.getString(TorrentWords.CHECKING_PROXY)).assertExists()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-edit-proxy-slow.png")
        compose.runOnUiThread { shot.apply(listOf(Event.ProxyChecked(ProxyStatus.FAILED))) }
        settle()
        assertEquals("Save", focusedText())
        compose.onNodeWithText("Not saved", substring = true).assertExists()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-edit-proxy-failed-offline.png")
    }

    /** Edit proxy's Use a phone: the page for the proxy alone, here on a TV no phone can reach, focus on Type it. */
    @Test
    fun torrents_edit_proxy_page() = shoot(null, section = "Sources", torrents = ProxyStatus.PASSED, proxy = true) {
        press(Key.DirectionRight)
        downTo("Edit proxy…")
        press(Key.DirectionCenter)
        settle()
        press(Key.DirectionRight)
        assertEquals("Use a phone", focusedText())
        press(Key.DirectionCenter)
        settle()
        assertEquals("Type it", focusedText())
        compose.onNodeWithText("Scan with your phone, then change the proxy on the page that opens.").assertExists()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-torrents-edit-proxy-page.png")
    }

    /** Seeding, under Torrents while they are on, with its best-effort line. */
    @Test
    fun torrents_seeding() = shoot("tv-torrents-seeding", section = "Sources", torrents = ProxyStatus.DIRECT) {
        press(Key.DirectionRight)
        downTo("Upload limit")
    }

    @Test fun player_start_title_lookup() = startingShot("tv-start-title-lookup", StartingFixture.TITLE_LOOKUP, 1_500)
    @Test fun player_start_asking_first() = startingShot("tv-start-asking-first", StartingFixture.ASKING_FIRST, 3_500)
    @Test fun player_start_source_missed() = startingShot("tv-start-source-missed", StartingFixture.SOURCE_MISSED, 3_500)
    @Test fun player_start_slow() = startingShot("tv-start-slow", StartingFixture.SLOW, 500)
    @Test fun player_start_finding_peers() = startingShot("tv-start-finding-peers", StartingFixture.FINDING_PEERS, 3_500)
    @Test fun player_start_peers_known() = startingShot("tv-start-peers-known", StartingFixture.PEERS_KNOWN, 1_500)
    @Test fun player_start_found() = startingShot("tv-start-found", StartingFixture.FOUND, 1_500)
    @Test fun player_start_buffering_torrent() = startingShot("tv-start-buffering-torrent", StartingFixture.BUFFERING_TORRENT, 1_500)
    @Test fun player_start_offline() = startingShot("tv-start-offline", StartingFixture.OFFLINE, 1_500)
    @Test fun player_start_offline_timed_out() = startingShot("tv-start-offline-timed-out", StartingFixture.OFFLINE_TIMED_OUT, 1_500)
    @Test fun player_start_failed_no_episode() = startingShot("tv-start-failed-no-episode", StartingFixture.FAILED_NO_EPISODE, 1_500)
    @Test fun player_start_failed_no_match() = startingShot("tv-start-failed-no-match", StartingFixture.FAILED_NO_MATCH, 1_500)
    @Test fun player_start_failed_no_sources() = startingShot("tv-start-failed-no-sources", StartingFixture.FAILED_NO_SOURCES, 1_500)
    @Test fun player_start_failed_not_aired() = startingShot("tv-start-failed-not-aired", StartingFixture.FAILED_NOT_AIRED, 1_500)

    /** A torrent that stalled mid-episode: the stall card, Switch source focused. */
    @Test
    fun player_torrent_stalled() {
        playerShot(null) { model ->
            time = CHROME_HIDE + 1_000
            compose.runOnUiThread { model.apply(Event.PlayerUi(1u, PlayerUi.Stall(12uL))) }
            compose.mainClock.advanceTimeBy(1_000)
            compose.waitForIdle()
            assertEquals("Switch source", focusedText())
        }
        // The chrome goes and the card keeps focus, drawn so.
        // A second at a time, so the chrome's fade runs its frames.
        // The model's ticker reads its clock on the main looper, so the looper runs too.
        repeat(3) {
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(1))
            compose.mainClock.advanceTimeBy(1_000)
            compose.waitForIdle()
        }
        compose.onNodeWithText("Episodes").assertDoesNotExist()
        assertEquals("Switch source", focusedText())
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-player-torrent-stalled.png")
    }

    /** The Source panel with torrents among the sources, the one playing marked. */
    @Test
    fun player_torrent_sources() = playerShot("tv-player-torrent-sources") { model ->
        compose.runOnUiThread {
            model.apply(
                Event.PlayerUi(
                    1u,
                    PlayerUi.Menus(
                        episodes = emptyList(),
                        sources = listOf(
                            MenuSource("0", "torrent", "1080p · torrent · 1", current = true),
                            MenuSource("1", "torrent", "1080p · torrent · 2"),
                            MenuSource("2", "alpha", "720p · HLS", health = "failed the last 3 times · 12 min ago"),
                        ),
                        translation = Translation.SUB,
                        upscaling = MenuChoices("off"),
                        toneMapping = null,
                        nightMode = false,
                    ),
                ),
            )
        }
        repeat(6) { if (focusedText() != "Source") press(Key.DirectionRight) }
        assertEquals("Source", focusedText())
        press(Key.DirectionCenter)
        settle()
    }

    /** A torrent that never started: the engine's reason, and another source focused. */
    @Test
    fun player_torrent_failed() {
        AppClock.clock = Clock.fixed(Instant.parse("2026-10-20T19:02:00Z"), ZONE)
        val store = AppStore(scope, decoder = TvArtDecoder, artworkBudget = TV_ART_BUDGET, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        val model = PlayerModel(send = {}, backend = { ScriptedMpv() }, scope = scope, now = { time }, hwdec = "no")
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, TITLE, "7", EPISODE, 1.0))
            model.apply(Event.Toast(Notice(NoticeKind.ALERT, "no playable stream: waiting for metadata: deadline has elapsed", null)))
            model.apply(Event.PlaybackEnded(false, Ending.Failed, false))
        }
        compose.setContent {
            TvTheme { TvRoot(store, model, TvNavigator(), play = { _, _ -> }) }
        }
        settle()
        assertEquals("Choose another source", focusedText())
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-player-torrent-failed.png")
    }

    /** A playback that never played: why, as the engine said it, and another source focused. */
    @Test
    fun player_failed() {
        AppClock.clock = Clock.fixed(Instant.parse("2026-10-20T19:02:00Z"), ZONE)
        val store = AppStore(scope, decoder = TvArtDecoder, artworkBudget = TV_ART_BUDGET, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        val model = PlayerModel(send = {}, backend = { ScriptedMpv() }, scope = scope, now = { time }, hwdec = "no")
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, TITLE, "7", EPISODE, 1.0))
            model.apply(Event.Toast(Notice(NoticeKind.ALERT, "no playable stream: every release failed", null)))
            model.apply(Event.PlaybackEnded(false, Ending.Failed, false))
        }
        compose.setContent {
            TvTheme { TvRoot(store, model, TvNavigator(), play = { _, _ -> }) }
        }
        settle()
        assertEquals("Choose another source", focusedText())
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-player-failed.png")
    }

    /** The starting screen as the engine's made-up start in [state] leaves it [extra] ms after its last event. */
    private fun startingShot(name: String, state: StartingFixture, extra: Long) {
        AppClock.clock = Clock.fixed(Instant.parse("2026-10-20T19:02:00Z"), ZONE)
        val store = AppStore(scope, decoder = TvArtDecoder, artworkBudget = TV_ART_BUDGET, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        val model = PlayerModel(send = {}, backend = { ScriptedMpv() }, scope = scope, now = { time }, hwdec = "no")
        val events = startingFixture(state)
        compose.runOnUiThread {
            model.apply(Event.PlayerUi(1u, PlayerUi.Starting(900_001u, TITLE, "7", EPISODE, "${FixtureArt.HOST}cover/900001-xl.jpg", "${FixtureArt.HOST}banner/900001.jpg")))
            for (e in events) {
                time = e.atMs.toLong()
                model.apply(e.event)
            }
        }
        compose.setContent {
            TvTheme {
                CompositionLocalProvider(LocalInspectionMode provides true) {
                    TvRoot(store, model, TvNavigator(), play = { _, _ -> })
                }
            }
        }
        compose.waitForIdle()
        time = (events.lastOrNull()?.atMs ?: 0u).toLong() + extra
        compose.runOnUiThread { model.poke() }
        settle()
        awaitArt(store)
        settle()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/$name.png")
    }

    /** Down through the rows until the one starting with [label] has focus. */
    private fun downTo(label: String) {
        repeat(40) {
            if (focusedTexts().any { it.startsWith(label) }) return
            press(Key.DirectionDown)
        }
        assertTrue("focus reached $label, at ${focusedTexts()}", focusedTexts().any { it.startsWith(label) })
    }

    /** The model's clock, held where a shot puts it. */
    private var time = 0L

    /** What the last [playerShot]'s model sent to the engine. */
    private val sentCommands = mutableListOf<Command>()

    /** The mpv the last [playerShot] played on. */
    private var playerMpv: ScriptedMpv? = null

    /** The navigator of the root [shoot] drew. */
    private var nav = TvNavigator()

    private fun playerShot(name: String?, removed: Boolean = false, show: String = TITLE, prepare: (AppStore) -> Unit = {}, then: (PlayerModel) -> Unit) {
        if (removed) {
            android.provider.Settings.Global.putFloat(androidx.test.core.app.ApplicationProvider.getApplicationContext<android.content.Context>().contentResolver, android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 0f)
        }
        AppClock.clock = Clock.fixed(Instant.parse("2026-10-20T19:02:00Z"), ZONE)
        val store = AppStore(scope, decoder = TvArtDecoder, artworkBudget = TV_ART_BUDGET, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        prepare(store)
        var mpv: ScriptedMpv? = null
        val model = PlayerModel(send = { sentCommands += it }, backend = { ScriptedMpv().also { mpv = it; playerMpv = it } }, scope = scope, now = { time }, hwdec = "no")
        compose.runOnUiThread {
            model.subtitleStyle = SubtitleStyle(
                100u, SubtitleFont.DEFAULT, SubtitleColour.WHITE,
                SubtitleEdge.OUTLINE, SubtitleThickness.MEDIUM,
                SubtitleBackground.NO_BACKGROUND, 75u, 0u, StyledSubtitles.KEEP, false,
            )
            model.apply(Event.PlaybackStaged(900_001u, show, "7", EPISODE, 1.0))
            model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(true, null, null), PlayerOp.Load("/media/episode.mkv", emptyList()))))
            model.apply(Event.PlayerUi(1u, PlayerUi.Episode("7", "Episode 7", EPISODE, show, Translation.SUB)))
        }
        compose.waitForIdle()
        val art = FixtureArt.bytes("${FixtureArt.HOST}banner/900001.jpg")!!
        val still = android.graphics.BitmapFactory.decodeByteArray(art, 0, art.size).asImageBitmap()
        compose.setContent {
            TvTheme {
                // As a preview draws it: the spinner, which turns for ever, as a still.
                CompositionLocalProvider(LocalInspectionMode provides true) {
                    TvRoot(store, model, TvNavigator(), play = { _, _ -> }, playerScreen = {
                        TvPlayerScreen(it, video = { modifier ->
                            Image(still, contentDescription = null, contentScale = ContentScale.Crop, modifier = modifier)
                        })
                    })
                }
            }
        }
        compose.waitForIdle()
        compose.runOnUiThread {
            val m = mpv!!
            m.emit(MpvEvent.of(MpvNative.Event.START_FILE))
            m.emit(MpvEvent.of(MpvNative.Event.FILE_LOADED))
            m.emit(MpvEvent.property("duration", MpvValue.Real(1442.0)))
            m.emit(MpvEvent.property("pause", MpvValue.Flag(false)))
            m.emit(MpvEvent.property("video-params", MpvValue.parse("""{"w":1920,"h":1080,"dw":1920,"dh":1080}""")!!))
            m.emit(MpvEvent.property("chapter-list", MpvValue.parse(CHAPTERS)!!))
            m.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
            m.emit(MpvEvent.property("time-pos", MpvValue.Real(151.0)))
            model.apply(Event.PlayerUi(1u, PlayerUi.Skip(SkipKind.OPENING, 220.0)))
            model.poke()
        }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        then(model)
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        if (name == null) return
        awaitArt(store)
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/$name.png")
    }

    /**
     * The app's root on [start] (or a title page, or Search with [query]), fed the scene's
     * events, then [then], then the capture when [name] is given.
     */
    // Watch together: the place after Library, with the room this TV is in and the recent rooms.

    @Test
    fun together() = shoot("tv-together", start = Destination.Together)

    @Test
    fun together_recent() = shoot("tv-together-recent", start = Destination.Together) {
        compose.runOnUiThread { shot.room.showPlace(recentRooms()) }
        settle()
    }

    @Test
    fun together_in_room() = shoot("tv-together-in-room", start = Destination.Together) {
        compose.runOnUiThread {
            shot.room.show(placeRoom(), listOf(placeMember("ada", "Ada", you = true), placeMember("mika", "Mika")))
            shot.room.showPlace(recentRooms())
        }
        settle()
    }

    /** Home while a room is up: the collapsed rail's Watch together carries a water dot (F111). */
    @Test
    fun home_in_room() = shoot("tv-home-in-room") {
        compose.runOnUiThread {
            shot.room.show(placeRoom(), listOf(placeMember("ada", "Ada", you = true), placeMember("mika", "Mika")))
        }
        settle()
    }

    /** The rail opened from Home in a room, focus walked down to Watch together: the dot keeps a silk ring. */
    @Test
    fun home_in_room_rail_on_together() = shoot("tv-home-in-room-rail-together") {
        compose.runOnUiThread {
            shot.room.show(placeRoom(), listOf(placeMember("ada", "Ada", you = true), placeMember("mika", "Mika")))
        }
        settle()
        press(Key.DirectionLeft)
        var presses = 0
        while (focusedText() != "Watch together" && presses++ < 8) press(Key.DirectionDown) // i18n-skip
        assertEquals("Watch together", focusedText()) // i18n-skip
    }

    /** In a room, Leave on the place: it asks first, and the D-pad stays on the question's buttons. */
    @Test
    fun together_leave_asks() = shoot("tv-together-leave", start = Destination.Together, before = ::inPlaceRoom) {
        // Opened in a room, focus starts on Open the player; Leave the room is beside it.
        press(Key.DirectionRight)
        assertEquals(listOf("Leave the room"), focusedTexts())
        press(Key.DirectionCenter)
        compose.onNodeWithText("Leave the room?").assertExists()
        assertTrue(shot.room.view.value != null)
        assertEquals(listOf("Leave"), focusedTexts())
        press(Key.DirectionRight)
        assertEquals(listOf("Cancel"), focusedTexts())
        // Nothing behind it is reached.
        press(Key.DirectionDown)
        assertEquals(listOf("Cancel"), focusedTexts())
        press(Key.DirectionLeft)
        assertEquals(listOf("Leave"), focusedTexts())
    }

    /** Cancel keeps the room and goes back to Leave; Leave leaves, and focus lands under the room. */
    @Test
    fun together_leave_cancel_then_leave() = shoot(null, start = Destination.Together, before = ::inPlaceRoom) {
        press(Key.DirectionRight)
        assertEquals(listOf("Leave the room"), focusedTexts())
        press(Key.DirectionCenter)
        press(Key.DirectionRight)
        press(Key.DirectionCenter)
        compose.onNodeWithText("Leave the room?").assertDoesNotExist()
        assertTrue(shot.room.view.value != null)
        assertEquals(listOf("Leave the room"), focusedTexts())
        press(Key.DirectionCenter)
        press(Key.DirectionCenter)
        settle()
        assertEquals(null, shot.room.view.value)
        assertEquals(1, compose.onAllNodes(isFocused()).fetchSemanticsNodes().size)
    }

    @Test
    fun together_rejoin_failed() = shoot("tv-together-rejoin-failed", start = Destination.Together) {
        compose.runOnUiThread { shot.room.showPlace(recentRooms(), rejoinFailed = "room-1") }
        settle()
    }

    /** A room this TV is in, with Mika, and the recent rooms under it. */
    private fun inPlaceRoom(store: AppStore) {
        store.room.show(placeRoom(), listOf(placeMember("ada", "Ada", you = true), placeMember("mika", "Mika")))
        store.room.showPlace(recentRooms())
    }

    private fun placeRoom() = app.kaeri.engine.model.RoomView(
        roomId = "room-1",
        name = "Mika's room",
        episode = app.kaeri.engine.model.RoomEpisode(900001u, "9"),
        roomEpisode = app.kaeri.engine.model.RoomEpisodeInfo(900001u, "9", "Stardust Wayfarer", null, null, null),
        position = 754.0,
        positionAtMs = 0,
        connection = app.kaeri.engine.model.RoomConnection.Connected,
        link = "https://kaeri.app/room#v1.Q2m4xR9dK7tWbH3nPzL8sYe",
        beforePlay = false,
        playing = true,
        waiting = emptyList(),
        canCarryOn = false,
        relays = emptyList(),
        moveCandidates = emptyList(),
    )

    private fun placeMember(id: String, name: String, you: Boolean = false) =
        app.kaeri.engine.model.RoomMember(id, name, you = you, state = app.kaeri.engine.model.MemberState.WATCHING)

    private fun recentRooms(): List<app.kaeri.engine.model.RoomRecent> {
        val now = app.kaeri.store.AppClock.clock.instant().epochSecond
        return listOf(
            app.kaeri.engine.model.RoomRecent("room-1", 900001u, "Stardust Wayfarer", "9", listOf("Mika", "Ren"), now - 3_600, null),
            app.kaeri.engine.model.RoomRecent("room-2", 900002u, "Lantern Road", "4", listOf("Sol"), now - 86_400, null),
        )
    }

    private fun shoot(
        name: String?,
        start: Destination = Destination.Home,
        title: AnilistId? = null,
        query: String? = null,
        firstLaunch: Boolean = false,
        offline: Boolean = false,
        /** Whether every show on Continue was last watched dubbed. */
        dub: Boolean = false,
        /** Whether another device of the group played Continue last. */
        device: Boolean = false,
        scene: String = WATCHING,
        /** The Settings section to open at, by its name. */
        section: String? = null,
        /** Torrents on, with this the proxy check's last word (Direct: no proxy set). */
        torrents: ProxyStatus? = null,
        /** With torrents on, behind a saved SOCKS5 proxy rather than connecting directly. */
        proxy: Boolean = false,
        /** The TV's address on the network, so a QR page has one: none, as the JVM has no network, when null. */
        pageHost: String? = null,
        /** The episode tables of the scene as they are sent: text and stills laid on, say. */
        episodes: ((AnilistId, List<app.kaeri.engine.model.EpisodeRow>) -> List<app.kaeri.engine.model.EpisodeRow>)? = null,
        /** Remove animations on, the system's animator duration scale at 0, as a person turns it on. */
        removed: Boolean = false,
        /** What the store holds before the screen first shows, as a room this TV is already in. */
        before: ((AppStore) -> Unit)? = null,
        then: (() -> Unit)? = null,
    ) {
        if (removed) {
            android.provider.Settings.Global.putFloat(androidx.test.core.app.ApplicationProvider.getApplicationContext<android.content.Context>().contentResolver, android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 0f)
        }
        val recorded = Scene.named(scene)
        AppClock.clock = Clock.fixed(recorded.recordedAt, ZONE)
        val store = AppStore(scope, decoder = TvArtDecoder, artworkBudget = TV_ART_BUDGET, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        shot = store
        val events = recorded.events.filter(::replayed).map { if (dub) dubbed(it) else it }.map { if (device) fromDevice(it) else it }.map { if (torrents != null) torrentsOn(it, proxy) else it }
            .map { if (episodes != null && it is Event.Episodes) Event.Episodes(it.id, episodes(it.id, it.rows)) else it } +
            listOfNotNull(Event.Connectivity(true).takeIf { offline })
        // The proxy check's last word, said once.
        torrents?.let { store.apply(listOf(Event.TorrentProxy(it))) }
        store.apply(events)
        before?.invoke(store)
        val player = PlayerModel(send = {}, backend = { ScriptedMpv() }, scope = scope, now = { 0L }, hwdec = "no")
        nav = TvNavigator(if (query != null) Destination.Search else start).apply {
            query?.let { typeSearch(it) }
            title?.let(::openTitle)
            section?.let(::goSettings)
        }
        val nav = nav
        compose.setContent {
            TvTheme {
                if (pageHost == null) {
                    TvRoot(store, player, nav, play = { _, _ -> }, firstLaunch = firstLaunch)
                } else {
                    CompositionLocalProvider(LocalPageHost provides { _ -> pageHost }) {
                        TvRoot(store, player, nav, play = { _, _ -> }, firstLaunch = firstLaunch)
                    }
                }
            }
        }
        compose.waitForIdle()
        store.apply(events)
        settle()
        // Once more for what a screen asks for after a wait, such as Search after its pause.
        store.apply(events)
        awaitArt(store)
        settle()
        then?.let {
            it()
            settle()
        }
        if (name != null) compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/$name.png")
    }


    /** Removing a media server keeps its page: the removal says so, Undo is under focus and brings it back. */
    @Test
    fun server_removal_offers_undo() = shoot("tv-server-removed", scene = "servers", then = {
        val id = shot.servers.rows.value.first().id
        nav.openServer(id)
        settle()
        compose.onNodeWithText("Remove", substring = true).performSemanticsAction(SemanticsActions.OnClick)
        settle()
        assertTrue(shot.servers.rows.value.none { it.id == id } || focusedText().startsWith("Undo"))
        assertEquals("Undo", focusedText())
    })

    /** A media server that did not answer says so in its row, with when it last did. */
    @Test
    fun server_not_answering() = shoot("tv-server-not-answering", scene = "sources_busy", section = "Sources") {
        compose.onNodeWithText("Not answering", substring = true).assertExists()
    }

    /** Search has an Available chip that narrows by where a title plays. */
    @Test
    fun search_available_chip() = shoot("tv-search-available", query = "hoshi", then = {
        compose.onNodeWithText("Available").assertExists()
    })

    /** A sync state of the Fixtures app staged on a recorded scene, as the Fixtures app's `sync` extra stages it. */
    private fun syncShot(name: String, scene: String, state: String?, section: String? = "Devices", firstLaunch: Boolean = false) =
        shoot(name, scene = scene, section = section, firstLaunch = firstLaunch, then = {
            if (state != null) runBlocking { app.kaeri.store.FixtureSync.stage(shot, state) }
        })

    @Test fun sync_off() = syncShot("tv-sync-off", WATCHING, null)

    @Test fun sync_on() = syncShot("tv-sync-on", "sync_on", null)

    @Test fun sync_cloud() = syncShot("tv-sync-cloud", "sync_cloud", null)

    @Test fun sync_error() = syncShot("tv-sync-error", "sync_cloud", "offline")

    @Test fun sync_signed_out() = syncShot("tv-sync-signed-out", "sync_cloud", "signed-out")

    /** A group started over elsewhere: the cloud row under focus says so, and selecting it opens the pairing code. */
    @Test fun sync_started_over() = shoot(null, scene = "sync_tv_started_over", section = "Devices", then = {
        press(Key.DirectionRight)
        repeat(6) {
            if (focusedText().startsWith("Couldn")) return@repeat
            press(Key.DirectionDown)
        }
        assertTrue("the cloud row takes focus: ${focusedText()}", focusedText().startsWith("Couldn"))
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/tv-sync-started-over.png")
        press(Key.DirectionCenter)
        settle()
        assertEquals(app.kaeri.store.SyncSheet.CODE, shot.sync.sheet.value)
    })

    @Test fun sync_code_denied() = syncShot("tv-sync-code-denied", "sync_nearby", "onedrive-code-denied")

    @Test fun sync_remove_menu() = syncShot("tv-sync-remove-menu", "sync_cloud", "remove-menu")
    @Test fun sync_remove_ask() = syncShot("tv-sync-remove-ask", "sync_cloud", "remove-ask")

    @Test fun sync_picker() = syncShot("tv-sync-picker", "sync_nearby", "picker")

    @Test fun sync_google_code() = syncShot("tv-sync-google-code", "sync_nearby", "google-code")

    @Test fun sync_onedrive_code() = syncShot("tv-sync-onedrive-code", "sync_nearby", "onedrive-code")

    @Test fun sync_code_expired() = syncShot("tv-sync-code-expired", "sync_nearby", "code-expired")

    @Test fun sync_nextcloud_qr() = syncShot("tv-sync-nextcloud-qr", "sync_nearby", "nextcloud-qr")

    @Test fun sync_dropbox_phone() = syncShot("tv-sync-dropbox-phone", "sync_tv_phone_sign_in", "dropbox-phone")

    @Test fun sync_dropbox_no_phone() = syncShot("tv-sync-dropbox-no-phone", "sync_nearby", "dropbox-nophone")

    @Test fun sync_pair_code() = syncShot("tv-sync-pair-code", "sync_on", "code")

    @Test fun sync_pair_ok() = syncShot("tv-sync-pair-ok", "sync_on", "pair-ok")

    @Test fun sync_first_welcome() = syncShot("tv-first-welcome", "fresh", null, section = null, firstLaunch = true)

    @Test fun sync_first_code() = syncShot("tv-first-code", "fresh", "first-code", section = null, firstLaunch = true)

    @Test fun sync_first_ok_join() = syncShot("tv-first-ok-join", "fresh", "first-ok-join", section = null, firstLaunch = true)

    @Test fun sync_join_failed() = syncShot("tv-sync-join-failed", "sync_on", "join-failed-offline")

    @Test fun home_continue_device() = shoot("tv-home-continue-device", scene = WATCHING, device = true)

    /** The Continue cards under the spotlight, with the line that says which device played last wrapping to two lines. */
    @Test fun home_continue_device_cards() = shoot("tv-home-continue-device-cards", scene = WATCHING, device = true) {
        press(Key.DirectionDown)
        settle()
    }

    @Test fun sync_first_ok() = syncShot("tv-first-ok", "fresh", "first-ok", section = null, firstLaunch = true)

    @Test fun profiles_settings() = syncShot("tv-profiles", "profiles", null, section = "Profiles")

    @Test fun profiles_only_you() = syncShot("tv-profiles-one", WATCHING, null, section = "Profiles")

    @Test fun profiles_who() = syncShot("tv-profiles-who", "profiles", "who", section = null)

    private fun settle() {
        compose.mainClock.advanceTimeBy(3_000)
        compose.waitForIdle()
    }

    private fun press(key: Key) {
        // To the newest window: a panel or a dialog over the screen, when one is up.
        compose.onAllNodes(isRoot()).onLast().performKeyInput { pressKey(key) }
        compose.mainClock.advanceTimeBy(600)
        compose.waitForIdle()
    }

    /** The focused controls' texts, one a window: the screen's, and a dialog's over it. */
    private fun focusedTexts(): List<String> = compose.onAllNodes(isFocused()).fetchSemanticsNodes().map { node ->
        node.config.getOrNull(SemanticsProperties.Text).orEmpty().joinToString(" ") { it.text }
    }

    /** The focused control's text, its descendants' merged. */
    /** The store [shoot] made, for a test that has the engine answer partway. */
    private lateinit var shot: AppStore

    /** The focused control's content description: a card's, which says number, title, facts and synopsis. */
    private fun focusedLabel(): String =
        compose.onNode(isFocused()).fetchSemanticsNode().config.getOrNull(SemanticsProperties.ContentDescription).orEmpty().joinToString(" ")

    private fun focusedText(): String {
        val node: SemanticsNodeInteraction = compose.onNode(isFocused())
        val text = node.fetchSemanticsNode().config.getOrNull(SemanticsProperties.Text).orEmpty()
        return text.joinToString(" ") { it.text }
    }

    /** Wait until the art has stopped landing: decoded off the main thread, then kept on it. */
    private fun awaitArt(store: AppStore) {
        val deadline = System.currentTimeMillis() + 20_000
        var landed = -1
        var still = System.currentTimeMillis()
        while (System.currentTimeMillis() < deadline) {
            compose.waitForIdle()
            val now = store.artwork.landed.value
            if (now != landed) {
                landed = now
                still = System.currentTimeMillis()
            } else if (System.currentTimeMillis() - still > 500) {
                return
            }
            Thread.sleep(20)
        }
    }

    companion object {
        /** A 1080p TV: 960 × 540 dp at 320 dpi. */
        const val TV = "w960dp-h540dp-land-television-xhdpi"

        const val WATCHING = "watching"
        const val FOLLOWING = "following"
        const val BROWSING = "browsing"
        const val HOME_WATCHING = "home-watching"

        /** A pairing link as the engine writes one, with a made-up key. */
        const val PAIR_LINK = "kaeri-remote://pair?addr=192.168.1.20:47811&fp=" +
            "3f9a0c4e7b1d28e5a6c3f0b9d4e7a1c2b5f8e3d6a9c0b7e4f1a2d5c8b3e6f9a0&code=042917"

        val ZONE: ZoneId = ZoneId.of("Europe/Copenhagen")

        const val TITLE = "Hoshikuzu no Tabibito"
        const val EPISODE = "The Lantern Road"

        /** The opening 2:10 to 3:40, the ending 21:31 to 23:01. */
        const val CHAPTERS = """[{"title":"Prologue","time":0},{"title":"Opening","time":130},{"title":"Part A","time":220},""" +
            """{"title":"Ending","time":1291},{"title":"Preview","time":1381}]"""

        fun replayed(event: Event): Boolean = when (event) {
            is Event.JobStarted, is Event.JobNote, is Event.JobDone, is Event.Toast -> false
            else -> true
        }
    }
}

/** [event], when it is the settings, with torrents on, connecting directly or behind a [proxy]. */
/** [rows] with Use UDP trackers, off, as the engine sends it beside a saved proxy; the recorded scene predates the row. */
private fun withUdpTrackersRow(rows: List<SettingRow>): List<SettingRow> =
    if (rows.any { it.key == SettingKey.UDP_TRACKERS_WITH_PROXY }) rows
    else rows + rows.first { it.key == SettingKey.TORRENTS }.copy(key = SettingKey.UDP_TRACKERS_WITH_PROXY, value = "off")

private fun torrentsOn(event: Event, proxy: Boolean = false): Event = when (event) {
    is Event.Settings -> Event.Settings(
        event.v1.copy(
            rows = event.v1.rows.map { if (it.key == SettingKey.TORRENTS) it.copy(value = "on") else it }.let { if (proxy) withUdpTrackersRow(it) else it },
            sources = event.v1.sources.copy(torrent = true),
            torrent = TorrentView(if (proxy) ProxyView("proxy.example", 1080u, "mika") else null),
        ),
    )
    else -> event
}

/** [event], when it is the Home view, with Continue as another device of the group played it last, as the engine would say it. */
private fun fromDevice(event: Event): Event = when (event) {
    is Event.Home -> Event.Home(
        event.v1.copy(
            spotlight = event.v1.spotlight?.let { if (it.case == SpotlightCase.CONTINUING) it.copy(lastDevice = "Study Mac") else it },
            sections = event.v1.sections.map { section ->
                if (section.kind == SectionKind.CONTINUE) section.copy(items = section.items.map { it.copy(lastDevice = "Study Mac") }) else section
            },
        ),
    )
    else -> event
}

/** [event], when it is a list of titles, with every one last watched dubbed, as the engine would send them. */
private fun dubbed(event: Event): Event = when (event) {
    is Event.Detail -> Event.Detail(event.v1.copy(watchedIn = Translation.DUB))
    is Event.Browse -> Event.Browse(event.v1.map { rail -> rail.copy(entries = rail.entries.map { it.copy(watchedIn = Translation.DUB) }) })
    is Event.CalendarBackfill -> event.copy(entries = event.entries.map { it.copy(watchedIn = Translation.DUB) })
    is Event.Content -> (event.content as? ContentList.Entries)
        ?.let { event.copy(content = it.copy(v1 = it.v1.map { entry -> entry.copy(watchedIn = Translation.DUB) })) }
        ?: event
    else -> event
}
