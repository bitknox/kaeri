package app.kaeri.store.room

import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.PausedFor
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomView
import app.kaeri.engine.model.WaitReason
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** The room's line while it waits for this device, with and without anyone else in the room. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomLineAloneTest {
    private val c = RoomCopy(RuntimeEnvironment.getApplication())
    private val you = RoomMember("you", "Ada", you = true, state = MemberState.LOADING)
    private val mika = RoomMember("mika", "Mika", you = false, state = MemberState.WATCHING)

    private fun view() = RoomView(
        roomId = "room-a",
        name = "Ada's room",
        episode = RoomEpisode(900001u, "7"),
        position = 12.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-a",
        playing = false,
        waiting = listOf(PausedFor("you", "Ada", you = true, reason = WaitReason.LOADING, sinceMs = 0)),
        waitShownAtMs = 0,
    )

    @Test
    fun aloneTheLineSaysWhyItWaits() {
        val line = RoomWords.line(c, view(), listOf(you), 3_000, 12.0)
        assertEquals(c.PAUSED_FOR_YOU, line.title)
        assertEquals(c.reasonFor(WaitReason.LOADING, 3), line.detail)
        assertFalse(line.detail.contains("waiting"))
    }

    @Test
    fun withOthersTheLineSaysWhoWaits() {
        val line = RoomWords.line(c, view(), listOf(you, mika), 3_000, 12.0)
        assertEquals(c.othersWaiting(c.names(listOf("Mika")), 1, 3), line.detail)
    }
}
