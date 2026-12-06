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
 * Session F114: after a jump landed on the room, a player still marked behind read "Behind · 0 s"
 * and "You're 0 s behind · catching up". Under a second behind it says Catching up, with no seconds.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomCatchingUpTest {
    private val c = RoomCopy(RuntimeEnvironment.getApplication())

    private val view = RoomView(
        roomId = "room-a",
        name = "Ada's room",
        episode = RoomEpisode(900001u, "7"),
        position = 300.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-a",
        playing = true,
    )

    private fun ren(behind: Float) = RoomMember("ren", "Ren", you = false, state = MemberState.BEHIND, behindS = behind)
    private fun you(behind: Float) = RoomMember("me", "Ada", you = true, state = MemberState.BEHIND, behindS = behind)

    @Test
    fun underASecondBehindAFaceSaysCatchingUp() {
        for (behind in listOf(0f, 0.4f, 0.99f)) {
            assertEquals("at $behind s", "Catching up", RoomWords.word(c, view, ren(behind), 0))
        }
    }

    @Test
    fun aSecondOrMoreKeepsTheSeconds() {
        // The catalogue keeps the count and its "s" together with a no-break space.
        assertEquals("Behind · 1\u00A0s", RoomWords.word(c, view, ren(1.0f), 0))
        assertEquals("Behind · 7\u00A0s", RoomWords.word(c, view, ren(7.9f), 0))
    }

    @Test
    fun underASecondYourOwnLineSaysCatchingUp() {
        val line = RoomWords.line(c, view, listOf(you(0.4f), ren(0f).copy(state = MemberState.WATCHING)), 0, 300.0)
        assertEquals("Watching together", line.title)
        assertEquals("Catching up", line.detail)
    }

    @Test
    fun aSecondOrMoreYourOwnLineCountsThem() {
        val line = RoomWords.line(c, view, listOf(you(3.2f), ren(0f).copy(state = MemberState.WATCHING)), 0, 300.0)
        assertEquals("You're 3\u00A0s behind · catching up", line.detail)
    }
}
