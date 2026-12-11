// The faces keep the engine's order (join order, this device first) on every run, and your own
// face takes its ring from its state like anyone's.

package app.kaeri.store.room

import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomView
import org.junit.Assert.assertEquals
import org.junit.Test

class RoomFaceOrderTest {
    private fun m(id: String, you: Boolean = false, state: MemberState = MemberState.WATCHING) =
        RoomMember(id, id.replaceFirstChar { it.uppercase() }, you = you, state = state)

    private val ren = m("ren")
    private val mika = m("mika")
    private val sora = m("sora")
    private val yui = m("yui")
    private val me = m("ada", you = true)

    @Test
    fun youComeFirstAndTheRestKeepTheirJoinOrder() {
        val (shown, hidden) = RoomWords.capped(listOf(ren, me, mika))
        assertEquals(listOf("ada", "ren", "mika"), shown.map { it.id })
        assertEquals(emptyList<RoomMember>(), hidden)
    }

    @Test
    fun theOrderIsTheSameEachTime() {
        val list = listOf(ren, mika, me, sora)
        val first = RoomWords.capped(list).first.map { it.id }
        repeat(20) { assertEquals(first, RoomWords.capped(list).first.map { it.id }) }
        assertEquals(listOf("ada", "ren", "mika", "sora"), first)
    }

    @Test
    fun pastFourItsThreeFacesThenTheRestInOrder() {
        val (shown, hidden) = RoomWords.capped(listOf(ren, mika, sora, me, yui))
        assertEquals(listOf("ada", "ren", "mika"), shown.map { it.id })
        assertEquals(listOf("sora", "yui"), hidden.map { it.id })
    }

    @Test
    fun yourFaceHasTheSameRingAsAnyoneInYourState() {
        val view = RoomView(
            roomId = "room-a",
            name = "Ada's room",
            episode = RoomEpisode(900001u, "7"),
            position = 12.0,
            positionAtMs = 0,
            connection = RoomConnection.Connected,
            link = "https://kaeri.app/r#v1.room-a",
            playing = true,
            waiting = emptyList(),
            waitShownAtMs = 0,
        )
        for (state in listOf(MemberState.WATCHING, MemberState.PAUSED, MemberState.LOADING, MemberState.NO_SOURCE)) {
            assertEquals(state.name, RoomWords.look(view, m("ren", state = state), 0L).ring, RoomWords.look(view, m("ada", you = true, state = state), 0L).ring)
        }
        assertEquals(Ring.Water, RoomWords.look(view, me, 0L).ring)
    }
}
