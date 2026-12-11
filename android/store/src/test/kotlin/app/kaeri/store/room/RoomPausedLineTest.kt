package app.kaeri.store.room

import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomView
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/**
 * The paused line says the moment the room paused, the one its chat line says ("You paused at
 * 0:41"), not where this player stopped: the player runs up to a second behind the room.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomPausedLineTest {
    private val c = RoomCopy(RuntimeEnvironment.getApplication())
    private val you = RoomMember("you", "Ada", you = true, state = MemberState.WATCHING)
    private val mika = RoomMember("mika", "Mika", you = false, state = MemberState.WATCHING)

    private fun paused(at: Double, byYou: Boolean) = RoomView(
        roomId = "room-a",
        name = "Ada's room",
        episode = RoomEpisode(900001u, "7"),
        position = at,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-a",
        playing = false,
        pausedBy = if (byYou) null else "Mika",
        pausedByYou = byYou,
    )

    @Test
    fun yourPauseSaysTheRoomsMomentNotThePlayers() {
        // The room paused at 41.6 s; this player stopped at 40.9 s.
        val line = RoomWords.line(c, paused(41.6, byYou = true), listOf(you, mika), 3_000, 40.9)
        assertEquals(c.YOU_PAUSED, line.title)
        assertEquals(c.at("0:41"), line.detail)
    }

    @Test
    fun someoneElsesPauseToo() {
        val line = RoomWords.line(c, paused(3725.4, byYou = false), listOf(you, mika), 3_000, 3724.8)
        assertEquals(c.pausedBy("Mika"), line.title)
        assertEquals(c.at("1:02:05"), line.detail)
    }

    /** 0.6.1 E10: moved while paused by someone other than whoever paused it, the place is theirs. */
    @Test
    fun aPlaceMovedWhilePausedNamesWhoMovedIt() {
        val byRen = paused(1500.0, byYou = false).copy(movedBy = "Ren")
        val line = RoomWords.line(c, byRen, listOf(you, mika), 3_000, 1500.0)
        assertEquals(c.pausedBy("Mika"), line.title)
        assertEquals(c.movedTo("Ren", "25:00"), line.detail)
        val byYou = paused(1500.0, byYou = false).copy(movedByYou = true)
        assertEquals(c.movedTo(null, "25:00"), RoomWords.line(c, byYou, listOf(you, mika), 3_000, 1500.0).detail)
    }
}
