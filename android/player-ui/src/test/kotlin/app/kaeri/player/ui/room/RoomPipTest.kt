// In a room, Picture in Picture shows the picture alone: no strip, panel or side room over a
// window nobody can tap. Sideways outside it they lie over the picture as before, except the
// strip, which steps aside while the player's Episodes and Sources panel is open.

package app.kaeri.player.ui.room

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import app.kaeri.design.LocalRoomClock
import app.kaeri.design.RoomClock
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.MemberState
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
class RoomPipTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val now = 1_800_000_000_000L

    private fun view() = RoomView(
        roomId = "room-1",
        name = "Mika's room",
        episode = RoomEpisode(900001u, "9"),
        position = 12.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-1",
    )

    private val people = listOf(
        RoomMember("me", "Ada", you = true, state = MemberState.WATCHING),
        RoomMember("mika", "Mika", you = false, state = MemberState.WATCHING),
    )

    private fun around(pip: Boolean, playerPanel: Boolean = false) {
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
                    playerPanel = playerPanel,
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
    fun sidewaysTheStripStepsAsideWhileThePlayersPanelIsOpen() {
        around(pip = false, playerPanel = true)
        compose.onNodeWithText("Room panel").assertIsDisplayed()
        assertEquals(0, compose.onAllNodes(hasContentDescription("Mika", substring = true)).fetchSemanticsNodes().size)
    }

    @Test
    fun inPictureInPictureThePictureShowsAlone() {
        around(pip = true)
        compose.onNodeWithText("Room panel").assertDoesNotExist()
        assertEquals(0, compose.onAllNodes(hasContentDescription("Mika", substring = true)).fetchSemanticsNodes().size)
    }
}
