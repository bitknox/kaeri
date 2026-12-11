// The TV player's chrome on the JVM: it goes after the idle time while playing, and stays gone;
// with TalkBack on, its row carries a Skip button and Play a Skip action.

package app.kaeri.tv

import android.content.ComponentName
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performSemanticsAction
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import app.kaeri.design.LocalRoomClock
import app.kaeri.design.RoomClock
import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomView
import org.junit.Assert.assertTrue
import android.view.accessibility.AccessibilityManager
import app.kaeri.engine.model.PlayerUi
import app.kaeri.engine.model.SkipKind
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.time.Duration
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.PlayerOp
import app.kaeri.player.MpvEvent
import app.kaeri.player.MpvNative
import app.kaeri.player.MpvValue
import app.kaeri.player.PlayerModel
import app.kaeri.player.ScriptedMpv
import app.kaeri.store.AppStore
import app.kaeri.testkit.FixtureArt
import app.kaeri.tv.player.CHROME_HIDE
import app.kaeri.tv.player.TvPlayerScreen
import app.kaeri.tv.ui.LocalAppStore
import app.kaeri.tv.ui.TvTheme

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = TvShots.TV)
class TvPlayerScreenTest {
    val compose = createAndroidComposeRule<ComponentActivity>()

    /** The app's manifest has no plain activity for the rule to start; it is declared first. */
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

    @After
    fun tearDown() = scope.cancel()

    private var mpv: ScriptedMpv? = null

    /** The model's clock, which only the test moves on. */
    private var time = 0L
    private val model = PlayerModel(send = {}, backend = { ScriptedMpv().also { mpv = it } }, scope = scope, now = { time }, hwdec = "no")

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

    /** The player open and playing, its chrome up; in [room] when one is given. */
    private fun playing(
        room: RoomView? = null,
        store: AppStore = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes),
        video: @androidx.compose.runtime.Composable (androidx.compose.ui.Modifier) -> Unit = { modifier -> Box(modifier) },
    ) {
        compose.runOnUiThread {
            room?.let { store.room.show(it, listOf(RoomMember("tv", "Living room", true, MemberState.WATCHING))) }
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0))
            model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(true, null, null), PlayerOp.Load("/media/episode.mkv", emptyList()))))
        }
        compose.setContent {
            TvTheme {
                CompositionLocalProvider(LocalAppStore provides store, LocalRoomClock provides RoomClock({ 0L }, ticks = false)) {
                    TvPlayerScreen(model, video = video)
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
            m.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
            model.poke()
        }
        compose.waitForIdle()
    }

    @Test
    fun theChromeHidesWhilePlayingAndStaysHiddenAsThePlayheadMoves() {
        playing()
        compose.onNodeWithText("Episodes").assertIsDisplayed()

        // The idle time and the fade after it: bare video.
        play(CHROME_HIDE + 500)
        compose.onNodeWithText("Episodes").assertDoesNotExist()

        // Playing on with nobody pressing a key: the chrome stays gone.
        play(2 * CHROME_HIDE)
        compose.onNodeWithText("Episodes").assertDoesNotExist()

        // A key brings it back.
        compose.runOnUiThread { model.poke() }
        compose.waitForIdle()
        compose.onNodeWithText("Episodes").assertIsDisplayed()
    }

    @Test
    fun withTalkBackTheOpeningsSkipIsAButtonInTheRowAndAnActionOnPlay() {
        // TalkBack on, as the screen reads it: the player sets assisted from the system.
        compose.runOnUiThread { shadowOf(compose.activity.getSystemService(AccessibilityManager::class.java)).setTouchExplorationEnabled(true) }
        playing()
        assertTrue(model.assisted)
        compose.runOnUiThread { model.apply(Event.PlayerUi(1u, PlayerUi.Skip(SkipKind.OPENING, 220.0))) }
        compose.waitForIdle()

        // Play offers the skip as a custom action, read out in TalkBack's actions menu.
        val withSkip = SemanticsMatcher("has a Skip opening action") { node ->
            node.config.getOrElseNullable(SemanticsActions.CustomActions) { null }?.any { action -> action.label == "Skip opening" } == true
        }
        compose.onAllNodes(withSkip).assertCountEquals(1)

        // And the row has it as a button D-pad focus can reach, which takes the skip.
        compose.onAllNodes(hasText("Skip opening") and hasClickAction()).assertCountEquals(1)
        // TalkBack and the remote's OK reach it as its click action; the TV's surfaces take no touch.
        compose.onAllNodes(hasText("Skip opening") and hasClickAction())[0].performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        assertNull(model.skip)
        compose.onAllNodes(withSkip).assertCountEquals(0)
    }

    private fun key(key: Key) {
        compose.onAllNodes(isRoot()).onLast().performKeyInput { pressKey(key) }
        compose.waitForIdle()
    }

    private fun focusedTexts(): List<String> = compose.onAllNodes(isFocused()).fetchSemanticsNodes().map { node ->
        node.config.getOrNull(SemanticsProperties.Text).orEmpty().joinToString(" ") { it.text }
    }

    @Test
    fun inARoomTheLeaveQuestionKeepsTheDpadOnItsButtons() {
        playing(
            RoomView(
                roomId = "room-1",
                name = "Mika's room",
                episode = RoomEpisode(900_001u, "7"),
                position = 0.0,
                positionAtMs = 0,
                connection = RoomConnection.Connected,
                link = "https://kaeri.app/r#v1.room-1",
            ),
        )
        play(CHROME_HIDE + 500)
        compose.onNodeWithText("Episodes").assertDoesNotExist()
        key(Key.Back)
        compose.onNodeWithText("Leave the room?").assertIsDisplayed()
        assertEquals(listOf("Leave"), focusedTexts())
        // Right walks to Keep watching: no seek for everyone, and no controls over the question.
        key(Key.DirectionRight)
        assertEquals(listOf("Keep watching"), focusedTexts())
        compose.onNodeWithText("Episodes").assertDoesNotExist()
        key(Key.DirectionLeft)
        assertEquals(listOf("Leave"), focusedTexts())
        // Down stays in the question rather than opening Episodes behind it.
        key(Key.DirectionDown)
        assertEquals(listOf("Leave"), focusedTexts())
        compose.onNodeWithText("Episodes").assertDoesNotExist()
    }

    @Test
    fun withoutTalkBackTheRowHasNoSkipButton() {
        playing()
        compose.runOnUiThread { model.apply(Event.PlayerUi(1u, PlayerUi.Skip(SkipKind.OPENING, 220.0))) }
        compose.waitForIdle()
        compose.onAllNodes(hasText("Skip opening") and hasClickAction()).assertCountEquals(0)
    }

    @Test
    fun joiningAndLeavingARoomKeepsOnePictureSurface() {
        // The picture's view is made once and stays in the window: a room joined while it plays,
        // then left. A SurfaceView taken out of the window loses its surface, and mpv's picture
        // goes black until a new one comes, so moving the view to another parent is not enough.
        var made = 0
        var detached = 0
        val store = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        playing(store = store, video = { modifier ->
            androidx.compose.ui.viewinterop.AndroidView(
                factory = {
                    made++
                    android.view.View(it).apply {
                        addOnAttachStateChangeListener(object : android.view.View.OnAttachStateChangeListener {
                            override fun onViewAttachedToWindow(v: android.view.View) {}
                            override fun onViewDetachedFromWindow(v: android.view.View) { detached++ }
                        })
                    }
                },
                modifier = modifier,
            )
        })
        assertEquals(1, made)
        val view = RoomView(
            roomId = "room-1",
            name = "Mika's room",
            episode = RoomEpisode(900_001u, "7"),
            position = 0.0,
            positionAtMs = 0,
            connection = RoomConnection.Connected,
            link = "https://kaeri.app/r#v1.room-1",
        )
        compose.runOnUiThread { store.room.show(view, listOf(RoomMember("tv", "Living room", true, MemberState.WATCHING))) }
        compose.waitForIdle()
        assertEquals("joining took the picture out of the window", 0, detached)
        compose.runOnUiThread { store.room.apply(Event.RoomLeft(app.kaeri.engine.model.RoomLeftWhy.Left)) }
        compose.waitForIdle()
        assertEquals("leaving took the picture out of the window", 0, detached)
        assertEquals(1, made)
    }
}
