// The room's surfaces as people and screen readers get them: Picture in Picture shows the picture
// alone, Everyone counts who is in the room as the header does, and the Move sheet's ticks are
// checkboxes, ticked or not.

package app.kaeri.player.ui.room

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import app.kaeri.design.LocalRoomClock
import app.kaeri.design.RoomClock
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.MoveCandidate
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomView
import app.kaeri.store.room.RoomModel
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomSurfacesTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val now = 1_800_000_000_000L

    private fun view(candidates: List<MoveCandidate> = emptyList()) = RoomView(
        roomId = "room-1",
        name = "Mika's room",
        episode = RoomEpisode(900001u, "9"),
        position = 12.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-1",
        moveCandidates = candidates,
    )

    private val people = listOf(
        RoomMember("me", "Ada", you = true, state = MemberState.WATCHING),
        RoomMember("mika", "Mika", you = false, state = MemberState.WATCHING),
        RoomMember("ren", "Ren", you = false, state = MemberState.LEFT, sinceMs = now - 60_000),
    )

    private fun around(pip: Boolean) {
        val room = RoomModel()
        room.apply(Event.RoomJoined(view()))
        room.apply(Event.RoomMembers(people))
        compose.setContent {
            CompositionLocalProvider(LocalRoomClock provides RoomClock({ now }, ticks = false)) {
                RoomAround(
                    room,
                    inRoom = true,
                    sideways = true,
                    positionS = 12.0,
                    controls = false,
                    player = { Box(it) },
                    panel = { Text("Room panel") },
                    pip = pip,
                )
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun sidewaysTheStripAndPanelLieOverThePicture() {
        around(pip = false)
        compose.onNodeWithText("Room panel").assertIsDisplayed()
        assertEquals(1, compose.onAllNodes(hasContentDescription("Mika", substring = true)).fetchSemanticsNodes().size)
    }

    @Test
    fun inPictureInPictureThePictureShowsAlone() {
        around(pip = true)
        compose.onNodeWithText("Room panel").assertDoesNotExist()
        assertEquals(0, compose.onAllNodes(hasContentDescription("Mika", substring = true)).fetchSemanticsNodes().size)
    }

    @Test
    fun everyoneCountsAndListsOnlyWhoIsInTheRoom() {
        compose.setContent { EveryoneContent(view(), people, now) }
        compose.onNodeWithText("Episode 9 · 2 in the room").assertIsDisplayed()
        compose.onNodeWithText("Mika").assertIsDisplayed()
        compose.onNodeWithText("Ren").assertDoesNotExist()
    }

    @Test
    fun theMoveSheetsTicksAreCheckboxes() {
        val candidates = listOf(
            MoveCandidate("mika", "Mika", muted = false, ticked = true),
            MoveCandidate("ren", "Ren", muted = false, ticked = false),
        )
        compose.setContent { MoveContent(view(candidates), 12.0, "A", onMove = {}, onCancel = {}) }
        compose.onNode(isToggleable() and hasText("Mika")).assertIsOn()
        compose.onNode(isToggleable() and hasText("Ren")).assertIsOff().performClick()
        compose.onNode(isToggleable() and hasText("Ren")).assertIsOn()
        // You always goes: ticked, and not to be changed.
        compose.onNode(isToggleable() and hasText("You")).assertIsOn().assertIsNotEnabled()
    }
}
