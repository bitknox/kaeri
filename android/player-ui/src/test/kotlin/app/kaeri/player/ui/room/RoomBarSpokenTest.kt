// The room's bar over the tabs is one item to a screen reader (F111): the show, everyone else in
// the room by name, never their faces' letters, and that a tap opens the player.

package app.kaeri.player.ui.room

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.performClick
import app.kaeri.design.LocalRoomClock
import app.kaeri.design.RoomClock
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomEpisodeInfo
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomView
import app.kaeri.store.room.RoomModel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomBarSpokenTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val now = 1_800_000_000_000L

    private fun view(pausedBy: String? = null) = RoomView(
        roomId = "room-1",
        // This device's member name, never read as the show (D1); the show is the room episode's.
        name = "Ada's phone",
        episode = RoomEpisode(900001u, "9"),
        position = 12.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-1",
        playing = pausedBy == null,
        pausedBy = pausedBy,
        roomEpisode = RoomEpisodeInfo(900001u, "9", "Stardust Wayfarer", "The Long Leg", null, null),
    )

    private val people = listOf(
        RoomMember("me", "Ada", you = true, state = MemberState.WATCHING),
        RoomMember("mika", "Mika", you = false, state = MemberState.WATCHING),
        RoomMember("ren", "Ren", you = false, state = MemberState.WATCHING),
        RoomMember("sora", "Sora", you = false, state = MemberState.LEFT, sinceMs = now - 60_000),
    )

    private var opened = 0

    private fun bar(view: RoomView, members: List<RoomMember>): SemanticsNodeInteraction {
        val room = RoomModel()
        room.apply(Event.RoomJoined(view))
        room.apply(Event.RoomMembers(members))
        compose.setContent {
            CompositionLocalProvider(LocalRoomClock provides RoomClock({ now }, ticks = false)) {
                RoomBar(room, positionS = 12.0, still = { Box(it) }, onOpen = { opened++ })
            }
        }
        // One item: the bar is the only thing a tap can reach.
        val clickable = compose.onAllNodes(hasClickAction()).fetchSemanticsNodes()
        assertEquals("one item to tap", 1, clickable.size)
        return compose.onNode(hasClickAction())
    }

    private fun SemanticsNodeInteraction.said(): String =
        fetchSemanticsNode().config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString() ?: ""

    private fun SemanticsNodeInteraction.tapSays(): String? =
        fetchSemanticsNode().config.getOrNull(SemanticsActions.OnClick)?.label

    @Test
    fun theBarReadsTheShowAndEveryoneElseByName() {
        val node = bar(view(), people)
        // Everyone else by name, you left out, nobody who left.
        assertEquals("Stardust Wayfarer, watching together with Mika and Ren", node.said())
        assertEquals("Open the player", node.tapSays())
        // No face's letter, no line, no title read on its own. The merged tree is what TalkBack reads;
        // the unmerged one still lists the children the label replaced.
        assertEquals(null, node.fetchSemanticsNode().config.getOrNull(SemanticsProperties.Text))
        for (letter in listOf("A", "M", "R")) {
            assertEquals("letter $letter", 0, compose.onAllNodesWithText(letter).fetchSemanticsNodes().size)
        }
        assertEquals(0, compose.onAllNodesWithText("Watching together").fetchSemanticsNodes().size)
        node.performClick()
        assertEquals(1, opened)
    }

    @Test
    fun aLineOtherThanWatchingTogetherFollowsTheNames() {
        val node = bar(view(pausedBy = "Ren"), people)
        assertEquals("Stardust Wayfarer, watching together with Mika and Ren. Ren paused", node.said())
    }

    @Test
    fun aloneTheBarReadsTheShowAndTheLine() {
        val node = bar(view(), people.take(1))
        val said = node.said()
        assertEquals("Stardust Wayfarer. Watching together", said)
        assertTrue(!said.contains("with"))
    }
}
