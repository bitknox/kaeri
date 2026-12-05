// The player's screen on the JVM, as the frame shows it: up while the model is, and gone after.

package app.kaeri.player

import android.content.pm.ActivityInfo
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.longClick
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.time.Duration
import app.kaeri.design.KaeriTheme
import app.kaeri.engine.model.Ending
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.PlayerOp
import app.kaeri.player.ui.INVITE_TURN_MS
import app.kaeri.player.ui.PlayerFrame
import app.kaeri.player.ui.PlayerScreen
import app.kaeri.engine.model.RoomTarget
import app.kaeri.store.AppStore
import app.kaeri.testkit.FixtureArt
import app.kaeri.ui.LocalAppStore

/** A phone held upright, as the browse screens are. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w412dp-h915dp-port-420dpi")
class PlayerScreenTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    @After
    fun tearDown() = scope.cancel()

    private var mpv: ScriptedMpv? = null

    /** The model's clock, which only the test moves on. */
    private var time = 0L
    /** What the model sent the engine. */
    private val sent = mutableListOf<app.kaeri.engine.model.Command>()
    private val model = PlayerModel(send = { sent += it }, backend = { ScriptedMpv().also { mpv = it } }, scope = scope, now = { time }, hwdec = "no")

    /** [millis] of playing, a quarter second at a time, with mpv saying the playhead each step. */
    private fun play(millis: Long) {
        repeat((millis / 250).toInt()) {
            time += 250
            compose.runOnUiThread { mpv!!.emit(MpvEvent.property("time-pos", MpvValue.Real(time / 1000.0))) }
            shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(250))
            compose.mainClock.advanceTimeBy(250)
        }
        compose.waitForIdle()
    }

    /** The screen while the model is up, as the frame's player route has it. */
    private fun shown(store: AppStore = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)) {
        compose.setContent {
            KaeriTheme {
                CompositionLocalProvider(LocalAppStore provides store) {
                    if (model.isPresented) PlayerScreen(model, video = { _, modifier, _ -> Box(modifier) })
                }
            }
        }
        compose.waitForIdle()
    }

    private val orientation: Int get() = compose.activity.requestedOrientation

    // A phone on its side, as the player holds it: the column keeps room for the lines and buttons to come.
    @Config(qualifiers = "w915dp-h412dp-land-420dpi")
    @Test
    fun aPlayThatNeverPlayedSaysSoWithCloseWhichClosesIt() {
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlaybackEnded(false, Ending.Failed, false))
        }
        shown()
        compose.onNodeWithText("Couldn't play episode 7").assertIsDisplayed()
        compose.onNodeWithText("Choose another source").assertIsDisplayed()
        compose.onNodeWithText("Close").performClick()
        compose.waitForIdle()
        assertFalse(model.isPresented)
    }

    @Test
    fun aPlayerTheEngineClosesLeavesThePhoneUprightAgain() {
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(true, null, null), PlayerOp.Load("/media/episode.mkv", emptyList()))))
        }
        shown()
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE, orientation)
        compose.runOnUiThread {
            val m = mpv!!
            m.emit(MpvEvent.of(MpvNative.Event.START_FILE))
            m.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        }
        compose.waitForIdle()
        // The episode played to its end, and the engine closed the player: nobody pressed close.
        compose.runOnUiThread { model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Close))) }
        compose.waitForIdle()
        assertFalse(model.isPresented)
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_PORTRAIT, orientation)
    }

    /** An invite link opened while [store]'s app is up. */
    private fun invite(store: AppStore) = compose.runOnUiThread {
        store.room.invitedBy(RoomTarget(link = "https://kaeri.app/r#v1.invite", relays = emptyList(), by = "Mika", title = null, episode = null))
    }

    // F86: a sideways player outside a room, and an invite link opened over it. Its Join screen is
    // upright, so the phone turns upright; Not now turns it back. The video plays on under the
    // Join screen, where it was.
    @Config(qualifiers = "w915dp-h412dp-land-420dpi")
    @Test
    fun anInvitationTurnsASidewaysPlayerUprightAndNotNowTurnsItBack() {
        val store = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        playing()
        shown(store)
        picture()
        play(2_000)
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE, orientation)

        invite(store)
        compose.waitForIdle()
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_PORTRAIT, orientation)
        play(1_000)
        assertTrue("the player is still up", model.isPresented)
        assertFalse("and still playing", model.paused)
        assertEquals("where it was, and on", 3.0, model.position, 0.01)

        compose.runOnUiThread { store.room.notNow() }
        compose.waitForIdle()
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE, orientation)
    }

    // While the phone is still sideways the Join screen waits for the turn, and comes after
    // INVITE_TURN_MS when the phone doesn't turn (here the window never does). It then comes as
    // it always did sideways: the still is 16:9 of the 915 dp width, 515 dp, taller than the
    // 412 dp window, so the heading is in the screen's scroll, under the still, not in view.
    // That is why the phone turns first.
    @Config(qualifiers = "w915dp-h412dp-land-420dpi")
    @Test
    fun theJoinScreenWaitsForTheTurnThenComesAnyway() {
        val store = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        playing()
        compose.mainClock.autoAdvance = false
        compose.setContent {
            KaeriTheme {
                CompositionLocalProvider(LocalAppStore provides store) { PlayerFrame(model).Over() }
            }
        }
        invite(store)
        compose.mainClock.advanceTimeBy(INVITE_TURN_MS / 2)
        compose.onAllNodesWithText("Invitation").assertCountEquals(0)
        compose.mainClock.advanceTimeBy(INVITE_TURN_MS)
        compose.onAllNodesWithText("Invitation").onFirst().assertExists()
    }

    /** An episode playing, its picture up. */
    private fun playing() {
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(true, null, null), PlayerOp.Load("/media/episode.mkv", emptyList()))))
        }
    }

    private fun picture() {
        compose.runOnUiThread {
            val m = mpv!!
            m.emit(MpvEvent.of(MpvNative.Event.START_FILE))
            m.emit(MpvEvent.of(MpvNative.Event.FILE_LOADED))
            m.emit(MpvEvent.property("duration", MpvValue.Real(1442.0)))
            m.emit(MpvEvent.property("pause", MpvValue.Flag(false)))
            m.emit(MpvEvent.property("video-params", MpvValue.parse("""{"w":1920,"h":1080,"dw":1920,"dh":1080}""")!!))
            m.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        }
        compose.waitForIdle()
    }

    /** The room's drift nudge (F37): it plays at 1.05× for a few seconds to close a gap. */
    private fun nudged() {
        compose.runOnUiThread { mpv!!.emit(MpvEvent.property("speed", MpvValue.Real(1.05))) }
        compose.waitForIdle()
        assertEquals(1.05, model.speed, 0.0)
    }

    @Test
    fun theSpeedListChecksTheViewersSpeedNotTheRoomsNudge() {
        playing()
        val store = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        compose.setContent {
            KaeriTheme {
                CompositionLocalProvider(LocalAppStore provides store) {
                    app.kaeri.player.ui.PlayerSheets(model, app.kaeri.player.ui.PlayerSheet.Tracks) {}
                }
            }
        }
        picture()
        nudged()
        compose.onNode(androidx.compose.ui.test.hasScrollToNodeAction()).performScrollToNode(androidx.compose.ui.test.hasText("1.0×"))
        compose.onNodeWithText("1.0×").assertIsSelected()
        // The one speed checked (the subtitles' Off is a choice of its own).
        compose.onAllNodes(androidx.compose.ui.test.isSelected() and androidx.compose.ui.test.hasText("×", substring = true)).assertCountEquals(1)
    }

    @Test
    fun aHeld2xGoesBackToTheViewersSpeedNotTheRoomsNudge() {
        playing()
        shown()
        picture()
        nudged()
        // Held on the middle of the picture: 2× until it lifts, then the speed from before.
        compose.onRoot().performTouchInput { longClick(center, durationMillis = 1_500) }
        compose.waitForIdle()
        val speeds = sent.mapNotNull {
            when (it) {
                is app.kaeri.engine.model.Command.Control -> it.command
                is app.kaeri.engine.model.Command.Player -> it.v1
                else -> null
            } as? app.kaeri.engine.model.PlayerCommand.SpeedTo
        }
        assertEquals(
            "2× while held, then back to 1×",
            listOf(app.kaeri.engine.model.PlayerCommand.SpeedTo(2.0), app.kaeri.engine.model.PlayerCommand.SpeedTo(1.0)),
            speeds,
        )
    }

    @Test
    fun theControlsHideWhilePlayingAndStayHiddenAsThePlayheadMoves() {
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(true, null, null), PlayerOp.Load("/media/episode.mkv", emptyList()))))
        }
        shown()
        compose.runOnUiThread {
            val m = mpv!!
            m.emit(MpvEvent.of(MpvNative.Event.START_FILE))
            m.emit(MpvEvent.of(MpvNative.Event.FILE_LOADED))
            m.emit(MpvEvent.property("duration", MpvValue.Real(1442.0)))
            m.emit(MpvEvent.property("pause", MpvValue.Flag(false)))
            m.emit(MpvEvent.property("video-params", MpvValue.parse("""{"w":1920,"h":1080,"dw":1920,"dh":1080}""")!!))
            m.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
            model.poke()
        }
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Episodes").assertIsDisplayed()

        // Three seconds untouched, and the fade after them: bare video.
        play(3_500)
        assertFalse(model.controlsVisible)
        compose.onNodeWithContentDescription("Episodes").assertDoesNotExist()

        // Playing on with nobody touching: the controls that left do not call themselves back.
        play(6_000)
        assertFalse("the controls came back with nobody there", model.controlsVisible)
        compose.onNodeWithContentDescription("Episodes").assertDoesNotExist()

        // A tap on the video still brings them up.
        compose.runOnUiThread { model.poke() }
        compose.waitForIdle()
        assertTrue(model.controlsVisible)
        compose.onNodeWithContentDescription("Episodes").assertIsDisplayed()
    }

    /** Playing, with the controls up. */
    private fun playingWithControls() {
        compose.runOnUiThread {
            val m = mpv!!
            m.emit(MpvEvent.of(MpvNative.Event.START_FILE))
            m.emit(MpvEvent.of(MpvNative.Event.FILE_LOADED))
            m.emit(MpvEvent.property("duration", MpvValue.Real(1442.0)))
            m.emit(MpvEvent.property("pause", MpvValue.Flag(false)))
            m.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
            model.poke()
        }
        compose.waitForIdle()
    }

    private fun inARoom(): AppStore {
        val store = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        store.room.apply(
            Event.RoomJoined(
                app.kaeri.engine.model.RoomView(
                    roomId = "room-1",
                    name = "Mika's room",
                    episode = app.kaeri.engine.model.RoomEpisode(900_001u, "7"),
                    position = 0.0,
                    positionAtMs = 0,
                    connection = app.kaeri.engine.model.RoomConnection.Connected,
                    link = "https://kaeri.app/r#v1.room-1",
                ),
            ),
        )
        return store
    }

    @Test
    fun uprightInARoomFullScreenTurnsThePhoneSideways() {
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(true, null, null), PlayerOp.Load("/media/episode.mkv", emptyList()))))
        }
        shown(inARoom())
        playingWithControls()
        // Upright in a room the phone turns as it is held, and under the rotation lock this button turns it.
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_FULL_USER, orientation)
        compose.onNodeWithContentDescription("Enter full screen").assertIsDisplayed().performClick()
        compose.waitForIdle()
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE, orientation)
    }

    // Upright the player is under 560 dp wide: the title reads whole, with Subtitles in the More
    // menu, and the times hang under a seek line that takes the row (once ~100 px between them).
    @Test
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun uprightTheTitleReadsWholeAndTheSeekLineTakesTheRow() {
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(true, null, null), PlayerOp.Load("/media/episode.mkv", emptyList()))))
        }
        shown(inARoom())
        playingWithControls()
        val title = compose.onNodeWithText("Stardust Wayfarer", useUnmergedTree = true).fetchSemanticsNode()
        val layout = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
        title.config[androidx.compose.ui.semantics.SemanticsActions.GetTextLayoutResult].action?.invoke(layout)
        // Its ellipsis, not hasVisualOverflow: the layout this hands back is laid out again at the
        // slot's whole width but keeps the measured size, so it reads as overflowing when it fits.
        val l = layout.single()
        assertFalse("the title is cut: ${title.boundsInRoot} in ${l.layoutInput.constraints}", l.isLineEllipsized(0))
        val line = compose.onNodeWithContentDescription("Position").fetchSemanticsNode().boundsInRoot
        val dp = compose.activity.resources.displayMetrics.density
        assertTrue("the seek line is ${line.width / dp} dp long", line.width / dp >= 140f)
        val time = compose.onNodeWithText("0:00", useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        // Under the handle too: it is 44 dp tall on the line's middle and moves to either end, where
        // it would cross "0:00" or the time left (the emulator's shot at 1:06 of 1:07).
        assertTrue("the time hangs under the line and its handle: $time against $line", time.top >= line.center.y + 22f * dp && time.left >= line.left - 1f)
        compose.onAllNodesWithContentDescription("Subtitles, audio and picture").assertCountEquals(0)
        // The player's More, over the room's own ⋮ (also More) further down.
        val mores = compose.onAllNodesWithContentDescription("More")
        val player = mores.fetchSemanticsNodes().withIndex().minBy { it.value.boundsInRoot.top }.index
        mores[player].performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Subtitles, audio and picture").assertExists()
    }

    // The reaction ticks on the seek line say whose reaction they are to TalkBack, in the
    // conversation's words and the engine's clock: yours as "You", and ticks drawn as one, each.
    // Native graphics: the view works out which nodes another covers with Region, which the legacy
    // graphics only stub, so there it hands TalkBack every node.
    @Test
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun theReactionTicksSayWhoseReactionTheyAreToTalkBack() {
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(true, null, null), PlayerOp.Load("/media/episode.mkv", emptyList()))))
        }
        val store = inARoom()
        val laugh = app.kaeri.engine.model.Reaction.LAUGH
        store.room.apply(
            Event.RoomChat(
                app.kaeri.engine.model.RoomConversation(
                    lines = emptyList(),
                    marks = listOf(
                        app.kaeri.engine.model.RoomReactionMark(48.0, "Ada", laugh, "0:48", you = true),
                        // Half a second apart on a 24 minute line: one tick, both said.
                        app.kaeri.engine.model.RoomReactionMark(600.0, "Mika", app.kaeri.engine.model.Reaction.GASP, "10:00", you = false),
                        app.kaeri.engine.model.RoomReactionMark(600.5, "Ren", app.kaeri.engine.model.Reaction.CLAP, "10:00", you = false),
                    ),
                    failed = null,
                ),
            ),
        )
        shown(store)
        playingWithControls()
        // As TalkBack gets them: a node the slider covered whole never reached it on the phone.
        assertEquals("You laughed at 0:48", talkBackSays("You laughed at 0:48"))
        assertEquals("Mika gasped at 10:00, Ren clapped at 10:00", talkBackSays("Mika gasped at 10:00, Ren clapped at 10:00"))
        compose.onAllNodesWithContentDescription("Ada", substring = true).assertCountEquals(0)
    }

    /** What the view hands TalkBack for the node saying [words]: null when it leaves the node out. */
    private fun talkBackSays(words: String): String? {
        val node = compose.onNodeWithContentDescription(words).fetchSemanticsNode()
        val view = (node.root as androidx.compose.ui.platform.ViewRootForTest).view
        return compose.runOnIdle { view.accessibilityNodeProvider?.createAccessibilityNodeInfo(node.id)?.contentDescription?.toString() }
    }

    // Call 4 on the emulator: under the rotation lock, Exit full screen left the phone sideways. The
    // hold that turns it upright was let go at once under the lock, leaving FULL_USER, which keeps
    // the sideways turn there; under the lock nothing else turns it back.
    @Test
    fun underTheRotationLockExitFullScreenTurnsThePhoneUprightAndHoldsIt() {
        android.provider.Settings.System.putInt(compose.activity.contentResolver, android.provider.Settings.System.ACCELEROMETER_ROTATION, 0)
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(true, null, null), PlayerOp.Load("/media/episode.mkv", emptyList()))))
        }
        val store = inARoom()
        val upright = android.content.res.Configuration(compose.activity.resources.configuration)
        var config by androidx.compose.runtime.mutableStateOf(upright)
        compose.setContent {
            KaeriTheme {
                CompositionLocalProvider(LocalAppStore provides store, androidx.compose.ui.platform.LocalConfiguration provides config) {
                    if (model.isPresented) PlayerScreen(model, video = { _, modifier, _ -> Box(modifier) })
                }
            }
        }
        compose.waitForIdle()
        playingWithControls()
        compose.onNodeWithContentDescription("Enter full screen").assertIsDisplayed().performClick()
        compose.waitForIdle()
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE, orientation)

        // The phone turns: the screen is drawn sideways, with Exit full screen.
        config = android.content.res.Configuration(upright).apply {
            orientation = android.content.res.Configuration.ORIENTATION_LANDSCAPE
            screenWidthDp = upright.screenHeightDp
            screenHeightDp = upright.screenWidthDp
        }
        compose.waitForIdle()
        playingWithControls()
        compose.onNodeWithContentDescription("Exit full screen").assertIsDisplayed().performClick()
        compose.waitForIdle()
        assertEquals("under the lock Exit holds the phone upright", ActivityInfo.SCREEN_ORIENTATION_PORTRAIT, orientation)
    }

    /** What the screens asked of the engine: with none in a test, the store keeps it for later. */
    @Suppress("UNCHECKED_CAST")
    private fun sent(store: AppStore): List<app.kaeri.engine.model.Command> =
        AppStore::class.java.getDeclaredField("early").apply { isAccessible = true }.get(store) as List<app.kaeri.engine.model.Command>

    // Apple's call 4: with no source here the room's No source covers the video, a tap brings the
    // controls up over it, and their Episodes opens the panel on Sources, which the room hears.
    @Test
    fun inARoomWithNoSourceATapBringsTheControlsAndEpisodesOpensSourcesWhichSaysChoosing() {
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlaybackEnded(false, Ending.Failed, false))
        }
        val store = inARoom()
        store.room.show(
            store.room.view.value,
            listOf(app.kaeri.engine.model.RoomMember("me", "Ada", you = true, state = app.kaeri.engine.model.MemberState.NO_SOURCE)),
        )
        shown(store)
        compose.mainClock.autoAdvance = false
        compose.mainClock.advanceTimeBy(1_000)
        compose.onNodeWithContentDescription("Episodes").assertDoesNotExist()

        // A tap on the panel's words, which take none: the controls come up, the top bar alone.
        compose.onNodeWithText("Open sources").assertIsDisplayed()
        compose.onNodeWithText("None of your sources", substring = true).performClick()
        compose.mainClock.advanceTimeBy(1_000)
        compose.onNodeWithContentDescription("Episodes").assertIsDisplayed()
        compose.onNodeWithContentDescription("Enter full screen").assertDoesNotExist()

        compose.onNodeWithContentDescription("Episodes").performClick()
        compose.mainClock.advanceTimeBy(1_000)
        assertTrue(model.panelOpen)
        assertEquals(PanelTab.Sources, model.panelTab)
        // Upright, the panel turns the phone sideways for it, as full screen does.
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE, orientation)
        val choosing = sent(store).filterIsInstance<app.kaeri.engine.model.Command.Room>().map { it.v1 }
            .filterIsInstance<app.kaeri.engine.model.RoomCommand.ChoosingSource>().map { it.open }
        assertEquals(listOf(true), choosing.dropWhile { !it })
    }

    // With no source asked, why stands in for the rows: it starts where the heading above it and
    // the order line below it start, not 6 dp further out.
    @Config(qualifiers = "w915dp-h412dp-land-420dpi")
    @Test
    fun whyNoSourceWasAskedLinesUpWithTheOtherSourcesHeading() {
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(true, null, null), PlayerOp.Load("/media/episode.mkv", emptyList()))))
        }
        shown()
        compose.runOnUiThread { model.openPanel(PanelTab.Sources) }
        compose.waitForIdle()
        compose.runOnUiThread { model.apply(Event.SourcesFailed(900_001u, "7", app.kaeri.engine.model.Msg.StartLookingUpTitle)) }
        compose.waitForIdle()
        val why = compose.onNodeWithTag("panel-sources-failed", useUnmergedTree = true).fetchSemanticsNode().boundsInRoot.left // i18n-skip
        val heading = compose.onNodeWithText("Other sources", useUnmergedTree = true).fetchSemanticsNode().boundsInRoot.left // i18n-skip
        assertEquals("the reason's start against the heading's, in px", heading, why, 0.5f)
    }

    @Test
    fun outsideARoomThereIsNoFullScreenButton() {
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(true, null, null), PlayerOp.Load("/media/episode.mkv", emptyList()))))
        }
        shown()
        playingWithControls()
        compose.onNodeWithContentDescription("Episodes").assertIsDisplayed()
        compose.onNodeWithContentDescription("Enter full screen").assertDoesNotExist()
    }
}
