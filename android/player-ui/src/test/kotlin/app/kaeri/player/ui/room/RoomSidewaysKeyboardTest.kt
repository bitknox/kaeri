// The room keeps its chat field above an open keyboard (F66: on a phone turned sideways the
// keyboard covered the field and Send), and its conversation too: upright and sideways the
// header, the line and the faces took all that was left and the chat had no height (F72).

package app.kaeri.player.ui.room

import android.view.ViewGroup
import android.view.accessibility.AccessibilityManager
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.node.RootForTest
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.dp
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.RoomChatBody
import app.kaeri.engine.model.RoomChatLine
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomConversation
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomView
import app.kaeri.store.room.RoomModel
import kotlin.math.roundToInt
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w800dp-h360dp-land")
class RoomSidewaysKeyboardTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val view = RoomView(
        roomId = "room-1",
        name = "Mika's room",
        episode = RoomEpisode(900001u, "7"),
        position = 404.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-1",
    )

    /** The keyboard open, [height] tall, as the window hands it to the app drawn edge to edge. */
    private fun keyboard(height: Int) = compose.runOnUiThread {
        val activity = compose.activity
        val ime = WindowInsetsCompat.Type.ime()
        val insets = WindowInsetsCompat.Builder()
            .setInsets(ime, Insets.of(0, 0, 0, (height * activity.resources.displayMetrics.density).roundToInt()))
            .setVisible(ime, true)
            .build()
        val content = activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
        ViewCompat.dispatchApplyWindowInsets(content, insets)
    }

    /** Eight lines, so the conversation is taller than any room over a keyboard. */
    private val lines = (1..8).map { RoomChatLine(it.toULong(), "Ada", false, RoomChatBody.Said("line 0$it"), false) }

    /** Two people, so the faces row has its faces: with none it is 0 dp and any check of it passes. */
    private val members = listOf(
        RoomMember("me", "Ada", you = true, state = MemberState.WATCHING),
        RoomMember("mika", "Mika", you = false, state = MemberState.WATCHING),
    )

    private fun room() = RoomModel { }.also { room ->
        compose.runOnUiThread { room.show(view, members, conversation = RoomConversation(lines = lines, marks = emptyList(), failed = null)) }
    }

    private fun line(n: Int): DpRect = compose.onNodeWithText("line 0$n", substring = true).getBoundsInRoot()

    /** The newest [n] lines show whole between the faces' rule and the field. */
    private fun newestShow(n: Int) {
        val field = compose.onNode(hasSetTextAction()).getBoundsInRoot()
        for (k in 8 downTo 9 - n) {
            val at = line(k)
            assertTrue("line $k is shown: ${at.top}..${at.bottom}", at.bottom - at.top >= 18.dp)
            assertTrue("line $k ends at ${at.bottom}, over the field at ${field.top}", at.bottom <= field.top)
        }
    }

    @Test
    fun theFieldStaysAboveAnOpenKeyboardSideways() {
        val room = room()
        // The room beside the picture, as RoomAround draws it: the upright room less its video.
        compose.setContent {
            Box(Modifier.width(RoomSideWidth).fillMaxHeight()) {
                RoomUpright(room, 404.0, video = {}, showVideo = false)
            }
        }
        // A sideways phone's keyboard takes about two thirds of its height (the F66 shot: 685 of 1080 px).
        keyboard(230)
        compose.waitForIdle()

        val screen = compose.onRoot().getBoundsInRoot()
        val keyboardTop = screen.bottom - 230.dp
        // Bounds in the root are clipped to it: a field pushed off the screen has no height.
        for ((name, at) in listOf(
            "the field" to compose.onNode(hasSetTextAction()).getBoundsInRoot(),
            "Send" to compose.onNodeWithContentDescription("Send").getBoundsInRoot(),
        )) {
            assertTrue("$name is shown: ${at.top}..${at.bottom}", at.bottom > at.top)
            assertTrue("$name ends at ${at.bottom}, the keyboard starts at $keyboardTop", at.bottom <= keyboardTop)
        }
        // 130 dp over the keyboard: the bar takes 64 and the conversation all the rest, under its
        // floor, so the newest line shows whole (a 411 dp phone has room for two).
        newestShow(1)
        // The header would leave the conversation 2 dp: it goes whole, never cut (F101).
        for (node in compose.onAllNodes(hasText("2 in the room", substring = true)).fetchSemanticsNodes().filter { it.layoutInfo.isPlaced }) {
            val shown = with(compose.density) { node.boundsInRoot.height.toDp() }
            assertTrue("the header's line shows $shown", shown <= 0.5.dp || shown >= 19.5.dp)
        }
    }

    @Test
    @Config(qualifiers = "w411dp-h914dp-port")
    fun theConversationKeepsThreeLinesOverAnOpenKeyboardUpright() {
        val room = room()
        compose.setContent { RoomUpright(room, 404.0, video = {}, showVideo = true) }
        compose.waitForIdle()
        // An upright phone's keyboard with its suggestion row, about a third of the screen.
        keyboard(330)
        compose.waitForIdle()

        newestShow(3)
        // The header stays: Back, Invite and More.
        val more = compose.onNodeWithContentDescription("More").getBoundsInRoot()
        assertTrue("More is shown: ${more.top}..${more.bottom}", more.bottom > more.top)
    }

    @Test
    @Config(qualifiers = "w411dp-h914dp-port")
    fun aClosedKeyboardKeepsTheFacesWholeAndTheNewestLinesOverTheField() {
        val room = room()
        compose.setContent { RoomUpright(room, 404.0, video = {}, showVideo = true) }
        compose.waitForIdle()
        // Nothing is squeezed: the faces sit whole under the line, and the conversation has the
        // rest from under them, newest at the foot over the field. (Not all eight lines: what
        // fits depends on the window, and two people's faces take about 124 dp of it.)
        val faces = compose.onNodeWithContentDescription("People in the room").getBoundsInRoot()
        assertTrue("the faces are whole: ${faces.top}..${faces.bottom}", faces.bottom - faces.top >= 90.dp)
        newestShow(3)
        val drawn = compose.onAllNodes(hasText("line 0", substring = true)).fetchSemanticsNodes()
        for (node in drawn) {
            val top = with(compose.density) { node.boundsInRoot.top.toDp() }
            assertTrue("a line starts at $top, under the faces that end at ${faces.bottom}", top >= faces.bottom)
        }
    }

    /** The faces' height with the keyboard down: their row whole, names and words included. */
    private fun facesHeight(): Dp = compose.onNodeWithContentDescription("People in the room").getBoundsInRoot().let { it.bottom - it.top }

    /** The faces show whole or not at all: never cut mid-face with their names gone. */
    private fun facesWholeOrGone(whole: Dp) {
        val faces = compose.onAllNodes(hasContentDescription("People in the room")).fetchSemanticsNodes()
        for (node in faces.filter { it.layoutInfo.isPlaced }) {
            val shown = with(compose.density) { node.boundsInRoot.height.toDp() }
            assertTrue("the faces show $shown of their $whole", shown <= 0.5.dp || shown >= whole - 0.5.dp)
        }
    }

    @Test
    @Config(qualifiers = "w411dp-h914dp-port")
    fun theFacesShowWholeOrNotAtAllOverAnOpenKeyboard() {
        val room = room()
        compose.setContent { RoomUpright(room, 404.0, video = {}, showVideo = true) }
        compose.waitForIdle()
        val whole = facesHeight()
        keyboard(330)
        compose.waitForIdle()

        // The emulator's shot had them cut mid-face, "You · Watching" gone: the row that doesn't
        // fit whole is left out, and the conversation takes its place.
        facesWholeOrGone(whole)
        newestShow(3)
        val more = compose.onNodeWithContentDescription("More").getBoundsInRoot()
        assertTrue("More is shown: ${more.top}..${more.bottom}", more.bottom - more.top >= 40.dp)
    }

    @Test
    @Config(qualifiers = "w411dp-h914dp-port")
    fun talkBackReadsTheConversationOldestFirst() {
        val room = room()
        compose.setContent { RoomUpright(room, 404.0, video = {}, showVideo = true) }
        compose.waitForIdle()
        // The order TalkBack follows, as the view hands it: on, then a layout change (the
        // keyboard) so the room works it out again. The list is laid out from the foot, newest
        // first in its tree (uiautomator lists 08, 07, 06), but it reads top to bottom (F97).
        val root = compose.onRoot().fetchSemanticsNode().root!!
        compose.runOnUiThread {
            // The system's side on too, or the events the room then sends are refused.
            Shadows.shadowOf(compose.activity.getSystemService(AccessibilityManager::class.java)).setEnabled(true)
            root.forceAccessibilityForTesting(true)
        }
        keyboard(330)
        compose.waitForIdle()

        fun id(n: Int) = compose.onNodeWithText("line 0$n", substring = true).fetchSemanticsNode().id
        val fromOldest = readFrom(root, id(6))
        val seventh = fromOldest.indexOf(id(7))
        val eighth = fromOldest.indexOf(id(8))
        assertTrue("after line 06 TalkBack reads $fromOldest; line 07 is ${id(7)}, 08 is ${id(8)}", seventh in 1 until eighth)
        val fromNewest = readFrom(root, id(8))
        assertTrue("after line 08 TalkBack reads $fromNewest, older lines among them", id(6) !in fromNewest && id(7) !in fromNewest)
    }

    /** The nodes TalkBack reads from [start] on, by the order the view hands it, [start] first. */
    private fun readFrom(root: RootForTest, start: Int): List<Int> {
        val provider = (root as ViewRootForTest).view.accessibilityNodeProvider!!
        val next = "android.view.accessibility.extra.EXTRA_DATA_TEST_TRAVERSALBEFORE_VAL" // i18n-skip: a key
        return compose.runOnIdle {
            generateSequence(start) { at ->
                val info = provider.createAccessibilityNodeInfo(at) ?: return@generateSequence null
                provider.addExtraDataToAccessibilityNodeInfo(at, info, next, null)
                info.extras.getInt(next, -1).takeIf { it != -1 }
            }.take(40).toList()
        }
    }

    @Test
    @Config(qualifiers = "w411dp-h914dp-port")
    fun theThreeLinesFollowTheReadersFontSize() {
        val room = room()
        // Text 1.3 times the usual size: three lines are 26 dp each, so a 96 dp floor held two.
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, fontScale = 1.3f)) {
                RoomUpright(room, 404.0, video = {}, showVideo = true)
            }
        }
        compose.waitForIdle()
        val whole = facesHeight()
        keyboard(330)
        compose.waitForIdle()

        newestShow(3)
        facesWholeOrGone(whole)
    }

    @Test
    @Config(qualifiers = "w411dp-h914dp-port")
    fun theHeaderStaysWholeInAWindowTooShortForItAndTheFloor() {
        val room = room()
        var height by mutableStateOf(Dp.Unspecified)
        // Text 1.3 times the usual size, the keyboard up: the floor is about 108 dp.
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, fontScale = 1.3f)) {
                Box(if (height == Dp.Unspecified) Modifier.fillMaxSize() else Modifier.fillMaxWidth().height(height)) {
                    RoomUpright(room, 404.0, video = {}, showVideo = true)
                }
            }
        }
        compose.waitForIdle()
        keyboard(330)
        compose.waitForIdle()
        fun subtitle() = compose.onNodeWithText("2 in the room", substring = true).getBoundsInRoot()
        val whole = subtitle().let { it.bottom - it.top }
        val more = compose.onNodeWithContentDescription("More").getBoundsInRoot()
        // The header is 64 dp, its buttons centred in it.
        val headerTop = (more.top + more.bottom) / 2 - 32.dp
        // The chat bar's top: 8 dp over the tallest of React and the field.
        val barTop = minOf(compose.onNodeWithContentDescription("React").getBoundsInRoot().top, compose.onNode(hasSetTextAction()).getBoundsInRoot().top) - 8.dp
        val line = line(8).let { it.bottom - it.top }
        val floor = line * 3 + 8.dp * 2 + 10.dp * 2
        // A window 40 dp too short for the header and the floor together: a split screen, a
        // freeform window, or the keyboard's one-off banner on the emulator, which cut the
        // header's "Episode 9 · 3 in the room" through its descenders.
        val window = compose.onRoot().getBoundsInRoot().let { it.bottom - it.top }
        val space = barTop - headerTop
        compose.runOnUiThread { height = window - (space - (64.dp + floor - 40.dp)) }
        compose.waitForIdle()

        val after = subtitle()
        assertTrue("the header's line is whole: ${after.top}..${after.bottom}, of $whole", after.bottom - after.top >= whole - 0.5.dp)
        val moreAfter = compose.onNodeWithContentDescription("More").getBoundsInRoot()
        assertTrue("More is whole: ${moreAfter.top}..${moreAfter.bottom}", moreAfter.bottom - moreAfter.top >= more.bottom - more.top - 0.5.dp)
    }

    @Test
    @Config(qualifiers = "w411dp-h914dp-port")
    fun aClosedKeyboardKeepsNoFloorInAShortWindow() {
        val room = room()
        var height by mutableStateOf(Dp.Unspecified)
        compose.setContent {
            Box(if (height == Dp.Unspecified) Modifier.fillMaxSize() else Modifier.fillMaxWidth().height(height)) {
                RoomUpright(room, 404.0, video = {}, showVideo = true)
            }
        }
        compose.waitForIdle()
        val faces = compose.onNodeWithContentDescription("People in the room").getBoundsInRoot()
        val field = compose.onNode(hasSetTextAction()).getBoundsInRoot()
        // The conversation's space: from under the faces' rule (14 dp and the rule) to the field.
        val chat = field.top - (faces.bottom + 16.dp)
        // A window short enough that the conversation gets 40 dp less than it had, under the
        // floor's 96 dp: a split screen, a small phone. With the keyboard down nothing gives way
        // for it: the header, the line and the faces keep their whole height, as before.
        val window = compose.onRoot().getBoundsInRoot().let { it.bottom - it.top }
        compose.runOnUiThread { height = window - (chat - 40.dp) }
        compose.waitForIdle()
        val after = compose.onNodeWithContentDescription("People in the room").getBoundsInRoot()
        assertEquals("the faces stay where they were", faces.top.value, after.top.value, 0.5f)
        assertTrue("the faces are whole: ${after.top}..${after.bottom}", after.bottom - after.top >= faces.bottom - faces.top - 0.5.dp)
    }
}
