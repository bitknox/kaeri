// Choosing a source in a room shows on this device's face: the player panel's Sources tab says so
// while no source plays here, and closing it without a pick says it stopped.

package app.kaeri.player.ui.room

import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.RoomCommand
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
class RoomChoosingTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val view = RoomView(
        roomId = "room-1",
        name = "Mika's room",
        episode = RoomEpisode(900001u, "9"),
        position = 12.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-1",
    )

    private val sent = mutableListOf<RoomCommand>()

    private fun room(you: MemberState): RoomModel {
        val room = RoomModel { sent += it }
        compose.runOnUiThread { room.show(view, listOf(RoomMember("me", "Ada", you = true, state = you))) }
        return room
    }

    private fun choosing() = sent.filterIsInstance<RoomCommand.ChoosingSource>().map { it.open }

    @Test
    fun theSourcesTabWithNoSourceHereSaysChoosingAndClosingItSaysStopped() {
        val room = room(MemberState.NO_SOURCE)
        var tab by mutableStateOf(false)
        compose.setContent { ReportChoosing(room, sheet = false, sourcesTab = tab) }
        compose.waitForIdle()
        sent.clear()

        tab = true
        compose.waitForIdle()
        assertEquals(listOf(true), choosing())

        // The engine says this device is choosing; the tab stays what says so.
        compose.runOnUiThread { room.show(view, listOf(RoomMember("me", "Ada", you = true, state = MemberState.CHOOSING))) }
        compose.waitForIdle()
        assertEquals(listOf(true), choosing())

        tab = false
        compose.waitForIdle()
        assertEquals(listOf(true, false), choosing())
    }

    @Test
    fun theSourcesTabWhileASourcePlaysHereSaysNothing() {
        val room = room(MemberState.WATCHING)
        var tab by mutableStateOf(false)
        compose.setContent { ReportChoosing(room, sheet = false, sourcesTab = tab) }
        compose.waitForIdle()
        sent.clear()

        tab = true
        compose.waitForIdle()
        tab = false
        compose.waitForIdle()
        assertEquals(emptyList<Boolean>(), choosing())
    }

    @Test
    fun theSourceSheetSaysChoosingWhateverPlays() {
        val room = room(MemberState.WATCHING)
        var sheet by mutableStateOf(false)
        compose.setContent { ReportChoosing(room, sheet = sheet, sourcesTab = false) }
        compose.waitForIdle()
        sent.clear()

        sheet = true
        compose.waitForIdle()
        sheet = false
        compose.waitForIdle()
        assertEquals(listOf(true, false), choosing())
    }
}
