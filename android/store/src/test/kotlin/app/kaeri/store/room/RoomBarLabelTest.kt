// What the room bar says to a screen reader: never a bare ". " or ", " where a part is empty.

package app.kaeri.store.room

import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomEpisodeInfo
import app.kaeri.engine.model.RoomView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomBarLabelTest {
    private val c = RoomCopy(RuntimeEnvironment.getApplication())

    private fun view(title: String?, name: String = "Ada's room") = RoomView(
        roomId = "room-a",
        name = name,
        episode = RoomEpisode(900001u, "9"),
        position = 12.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-a",
        playing = true,
        waiting = emptyList(),
        waitShownAtMs = 0,
        roomEpisode = title?.let { RoomEpisodeInfo(900001u, "9", it, "The Long Leg", null, null) },
    )

    @Test
    fun theShowThenTheOthersThenAnythingMoreThanWatchingTogether() {
        assertEquals(c.barLabel("Natsukaze Relay", listOf("Mika")), RoomWords.barSpoken(c, view("Natsukaze Relay"), listOf("Mika"), c.WATCH_TOGETHER))
        assertEquals("${c.barLabel("Natsukaze Relay", listOf("Mika"))}. Paused for Ren", RoomWords.barSpoken(c, view("Natsukaze Relay"), listOf("Mika"), "Paused for Ren")) // i18n-skip
        assertEquals("Natsukaze Relay. ${c.WATCH_TOGETHER}", RoomWords.barSpoken(c, view("Natsukaze Relay"), emptyList(), c.WATCH_TOGETHER)) // i18n-skip
    }

    @Test
    fun withNoShowYetItNeverSaysThisDevicesOwnName() {
        for (title in listOf("", null)) for (others in listOf(emptyList(), listOf("Mika"))) {
            val said = RoomWords.barSpoken(c, view(title, name = "Ada's phone"), others, c.WATCH_TOGETHER)
            assertEquals(c.WATCH_TOGETHER, said)
            assertFalse(said.contains("Ada's phone"))
        }
    }

    @Test
    fun withNoNameAtAllTheBarSaysItsLineAndNeverStartsWithAStop() {
        for (others in listOf(emptyList(), listOf("Mika"))) {
            val said = RoomWords.barSpoken(c, view("", name = ""), others, c.WATCH_TOGETHER)
            assertEquals(c.WATCH_TOGETHER, said)
            assertFalse(said.startsWith(".") || said.startsWith(",") || said.startsWith(" "))
        }
    }

    @Test
    fun anEmptyLineAddsNoStop() {
        assertEquals("Natsukaze Relay", RoomWords.barSpoken(c, view("Natsukaze Relay"), emptyList(), "")) // i18n-skip
    }
}
