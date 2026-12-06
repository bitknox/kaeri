// A join the room turned away says why: the reason is the alert's title, with the advice under
// it, and Couldn't reach is only for relays that couldn't be reached.

package app.kaeri.player.ui.room

import androidx.activity.ComponentActivity
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.Msg
import app.kaeri.engine.model.RoomLeftWhy
import app.kaeri.engine.model.RoomTarget
import app.kaeri.store.room.RoomModel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomLeftAlertTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private fun joinedByInvite(): RoomModel {
        val room = RoomModel()
        room.invitedBy(RoomTarget(link = "https://kaeri.app/r#v1.invite", relays = emptyList(), by = "Mika", title = null, episode = null))
        room.join()
        return room
    }

    @Test
    fun aReplacedInviteSaysSo() {
        val room = joinedByInvite()
        room.apply(Event.RoomLeft(RoomLeftWhy.Failed(Msg.RoomLookReplaced)))
        assertEquals(RoomLeftWhy.Failed(Msg.RoomLookReplaced), room.left.value)
        compose.setContent { room.left.collectAsState().value?.let { RoomLeftAlert(room, it) } }
        // The reason is the title, with the advice under it; nothing says the relays were out of reach.
        compose.onNodeWithText("This invite was replaced").assertIsDisplayed()
        compose.onNodeWithText("Ask whoever sent it for a new invite.").assertIsDisplayed()
        compose.onNodeWithText("Couldn't reach", substring = true).assertDoesNotExist()
    }

    @Test
    fun aRoomNoOneAnsweredSaysSo() {
        val room = joinedByInvite()
        room.apply(Event.RoomLeft(RoomLeftWhy.Failed(Msg.RoomLookNoAnswer)))
        compose.setContent { room.left.collectAsState().value?.let { RoomLeftAlert(room, it) } }
        compose.onNodeWithText("No one answered").assertIsDisplayed()
        compose.onNodeWithText("If someone made a new invite", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Couldn't reach", substring = true).assertDoesNotExist()
    }

    @Test
    fun onlyRelaysOutOfReachSayCouldntReach() {
        val room = joinedByInvite()
        room.apply(Event.RoomLeft(RoomLeftWhy.Unreachable))
        compose.setContent { room.left.collectAsState().value?.let { RoomLeftAlert(room, it) } }
        compose.onNodeWithText("Couldn't reach this room's relays").assertIsDisplayed()
    }

    @Test
    fun aPastedLinkThatWasReplacedIsAnAlertNotItsLine() {
        // Only an unreachable room stays on the pasted link's line; a reason the room gave is an alert.
        val room = RoomModel()
        room.joinLink("https://kaeri.app/r#v1.pasted")
        room.apply(Event.RoomLeft(RoomLeftWhy.Failed(Msg.RoomLookReplaced)))
        assertNull(room.joinFailed.value)
        assertEquals(RoomLeftWhy.Failed(Msg.RoomLookReplaced), room.left.value)
    }
}
