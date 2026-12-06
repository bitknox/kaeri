// The Join screen an invite opens, as the app draws it (not the shots, which pass their own card):
// the card over the still names the show and the episode once, the header says Invitation, and
// the line under it says who asked.

package app.kaeri.player.ui.room

import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import app.kaeri.design.KaeriTheme
import app.kaeri.store.AppStore
import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomView
import app.kaeri.store.room.RoomCopy
import app.kaeri.store.room.RoomInvited
import app.kaeri.store.room.RoomModel
import app.kaeri.testkit.FixtureArt
import app.kaeri.ui.LocalAppStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w412dp-h915dp-port-420dpi")
class RoomInvitedScreenTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    @After
    fun tearDown() = scope.cancel()

    private val link = "https://kaeri.app/r#v1.room-1"

    private fun shown(invited: RoomInvited, room: RoomModel = RoomModel {}) {
        val store = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        compose.setContent {
            KaeriTheme {
                CompositionLocalProvider(LocalAppStore provides store) {
                    RoomInvitedScreen(room, invited, onClose = {})
                }
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun theCardOverTheStillNamesTheShowAndTheHeaderSaysInvitation() {
        shown(RoomInvited(link, "Mika", "Stardust Wayfarer", "9", listOf("Mika", "Ren")))
        // The card, which the screen once left to the shots: the show and the episode over the still.
        compose.onAllNodesWithText("Stardust Wayfarer", useUnmergedTree = true).assertCountEquals(1)
        compose.onNodeWithText("Episode 9", useUnmergedTree = true).assertExists()
        val card = compose.onNodeWithText("Stardust Wayfarer", useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        val header = compose.onNodeWithText("Invitation", useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        assertTrue("the show's name is on the card over the still, above the header: $card against $header", card.bottom <= header.top)
        // Said once: not again in the header, nor under who asked; the faces say who is there.
        compose.onAllNodesWithText("2 in the room", substring = true, useUnmergedTree = true).assertCountEquals(0)
        compose.onNodeWithContentDescription("Mika invited you").assertExists()
    }

    // F32: a room no one answered in has a glimpse with no episode and no one in it.
    private fun silent(link: String = this.link) = app.kaeri.engine.model.RoomGlimpse(
        roomId = null, by = null, members = emptyList(), roomEpisode = null, playing = false, full = false, invite = link,
    )

    @Test
    fun aSilentRoomsCardTakesTheLinksOwnShowAndEpisodeWithNoCount() {
        shown(RoomInvited(link, "Mika", "Stardust Wayfarer", "9", glimpse = silent()))
        compose.onNodeWithText("Stardust Wayfarer", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("Episode 9", useUnmergedTree = true).assertExists()
        compose.onAllNodesWithText("0 in the room", substring = true, useUnmergedTree = true).assertCountEquals(0)
    }

    @Test
    fun aRoomThatAnsweredKeepsItsOwnEpisodeNotTheLinksNumberWithItsName() {
        val moved = app.kaeri.engine.model.RoomEpisodeInfo(900_001u, "10", "Stardust Wayfarer", "The Last Lamplighter", null, null)
        shown(RoomInvited(link, "Mika", "Stardust Wayfarer", "9", glimpse = silent().copy(roomEpisode = moved)))
        compose.onNodeWithText("Episode 10 · The Last Lamplighter", useUnmergedTree = true).assertExists()
        compose.onAllNodesWithText("Episode 9", substring = true, useUnmergedTree = true).assertCountEquals(0)
    }

    @Test
    fun aSilentRoomFromALinkThatNamesNeitherLeavesTheStillBare() {
        shown(RoomInvited(link, "Mika", "", "", glimpse = silent()))
        compose.onAllNodesWithText("Episode", substring = true, useUnmergedTree = true).assertCountEquals(0)
        compose.onNodeWithContentDescription("Mika invited you").assertExists()
    }

    // F39: not joined yet, so nothing on the invite page is this device's to leave, invite to or move.
    private fun assertNothingToLeave() {
        val c = RoomCopy(compose.activity)
        compose.onNodeWithText(c.INVITATION, useUnmergedTree = true).assertExists()
        compose.onAllNodesWithContentDescription(c.MORE).assertCountEquals(0)
        compose.onAllNodesWithContentDescription(c.INVITE).assertCountEquals(0)
        compose.onAllNodesWithText(c.LEAVE_MORE, useUnmergedTree = true).assertCountEquals(0)
        compose.onAllNodesWithText(c.LEAVE, useUnmergedTree = true).assertCountEquals(0)
    }

    @Test
    fun theInvitePageOffersNoMoreAndNoLeaveInNoRoom() {
        shown(RoomInvited(link, "Mika", "Stardust Wayfarer", "9", listOf("Mika", "Ren")))
        assertNothingToLeave()
    }

    @Test
    fun theInvitePageOffersNoMoreAndNoLeaveOverARoomThisDeviceIsIn() {
        val room = RoomModel {}
        room.show(
            RoomView(
                roomId = "room-a",
                name = "Ada's room",
                episode = RoomEpisode(900002u, "3"),
                position = 41.0,
                positionAtMs = 0,
                connection = RoomConnection.Connected,
                link = "https://kaeri.app/r#v1.room-a",
                playing = true,
                pausedBy = null,
                pausedByYou = false,
            ),
            listOf(RoomMember("you", "Ada", you = true, state = MemberState.WATCHING)),
        )
        shown(RoomInvited(link, "Mika", "Stardust Wayfarer", "9", listOf("Mika", "Ren")), room)
        assertNothingToLeave()
    }

    @Test
    fun pastTheCapTheLineUnderWhoAskedStillSaysSo() {
        val ten = listOf("Mika", "Ren", "Sora", "Kenji", "Noa", "Yui", "Taro", "Hana", "Kai", "Rio")
        shown(RoomInvited(link, "Mika", "Stardust Wayfarer", "9", ten))
        compose.onNodeWithContentDescription("Mika invited you. 10 people are here already", substring = true).assertExists()
        compose.onAllNodesWithText("Stardust Wayfarer", useUnmergedTree = true).assertCountEquals(1)
    }
}
