// A join asked while in a room: the engine leaves that room first and says so at once, and the
// new room's answer comes after. The first Left is the old room's, never the join's failure, so
// the failure still shows where it was asked. A room a phone handed a TV fails as an alert too.

package app.kaeri.store.room

import app.kaeri.engine.model.Event
import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.RoomCommand
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomLeftWhy
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomTarget
import app.kaeri.engine.model.RoomView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RoomJoinWhileInARoomTest {
    private fun view(id: String) = RoomView(
        roomId = id,
        name = "Mika's room",
        episode = RoomEpisode(900001u, "9"),
        position = 12.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.$id",
    )

    private val inviteB = "https://kaeri.app/r#v1.invite-b"
    private val mika = RoomMember("mika", "Mika", you = false, state = MemberState.WATCHING)

    private fun inRoomA(sent: MutableList<RoomCommand> = mutableListOf()): RoomModel {
        val room = RoomModel { sent += it }
        room.apply(Event.RoomJoined(view("room-a")))
        room.apply(Event.RoomMembers(listOf(mika)))
        return room
    }

    @Test
    fun anInviteThatFailsWhileInARoomIsAnAlert() {
        val room = inRoomA()
        room.invitedBy(RoomTarget(link = inviteB, relays = emptyList(), by = "Mika", title = null, episode = null))
        room.join()
        // Room A goes at once; the join goes on.
        room.apply(Event.RoomLeft(RoomLeftWhy.Left))
        assertNull(room.view.value)
        assertTrue(room.members.value.isEmpty())
        assertNull(room.left.value)
        // Room B's relays never answer.
        room.apply(Event.RoomLeft(RoomLeftWhy.Unreachable))
        assertEquals(RoomLeftWhy.Unreachable, room.left.value)
    }

    @Test
    fun aPastedLinkThatFailsWhileInARoomStaysOnItsLine() {
        val room = inRoomA()
        room.joinLink(inviteB)
        room.apply(Event.RoomLeft(RoomLeftWhy.Left))
        room.apply(Event.RoomLeft(RoomLeftWhy.Unreachable))
        assertEquals(inviteB, room.joinFailed.value)
        assertNull(room.left.value)
    }

    @Test
    fun aRejoinThatFailsWhileInARoomStaysUnderItsRow() {
        val room = inRoomA()
        room.rejoin("room-b")
        room.apply(Event.RoomLeft(RoomLeftWhy.Left))
        room.apply(Event.RoomLeft(RoomLeftWhy.Unreachable))
        assertEquals("room-b", room.rejoinFailed.value)
        assertNull(room.left.value)
    }

    @Test
    fun theLastRoomsLateLeftKeepsTheRoomJoined() {
        val room = inRoomA()
        room.joinLink(inviteB)
        room.apply(Event.RoomJoined(view("room-b")))
        room.apply(Event.RoomLeft(RoomLeftWhy.Left))
        assertEquals("room-b", room.view.value?.roomId)
        // A Left after that is room B's own.
        room.apply(Event.RoomLeft(RoomLeftWhy.Left))
        assertNull(room.view.value)
    }

    @Test
    fun theSameJoinTappedAgainAsksOnce() {
        val sent = mutableListOf<RoomCommand>()
        val room = RoomModel { sent += it }
        room.invitedBy(RoomTarget(link = inviteB, relays = emptyList(), by = "Mika", title = null, episode = null))
        room.join()
        room.join()
        room.joinLink(inviteB)
        assertEquals(1, sent.count { it is RoomCommand.Lobby })
        // Once it is answered, Join asks again.
        room.apply(Event.RoomLeft(RoomLeftWhy.Unreachable))
        room.join()
        assertEquals(2, sent.count { it is RoomCommand.Lobby })
    }

    @Test
    fun leavingGivesUpTheJoin() {
        val room = inRoomA()
        room.rejoin("room-b")
        room.send(RoomCommand.Leave)
        room.apply(Event.RoomLeft(RoomLeftWhy.Left))
        room.apply(Event.RoomLeft(RoomLeftWhy.Left))
        assertNull(room.left.value)
        assertNull(room.rejoinFailed.value)
    }

    @Test
    fun aRoomAPhoneHandedThisTvThatIsFullIsAnAlert() {
        // The phone's Join on the TV reaches the TV's engine, not this model: nothing was asked here.
        val room = RoomModel()
        room.apply(Event.RoomLeft(RoomLeftWhy.Full))
        assertEquals(RoomLeftWhy.Full, room.left.value)
    }

    @Test
    fun aRoomAPhoneHandedThisTvInARoomFailsAsAnAlert() {
        val room = inRoomA()
        room.apply(Event.RoomLeft(RoomLeftWhy.Left))
        assertNull(room.view.value)
        assertNull(room.left.value)
        room.apply(Event.RoomLeft(RoomLeftWhy.OldInvite))
        assertEquals(RoomLeftWhy.OldInvite, room.left.value)
    }

    @Test
    fun theJoinUnderWayIsNamedUntilTheRoomAnswers() {
        // Its Join shows Joining… while the join is for it, and only it.
        val room = RoomModel()
        room.joinLink(inviteB)
        assertEquals(inviteB, room.joiningFor.value)
        room.apply(Event.RoomJoined(view("room-b")))
        assertNull(room.joiningFor.value)

        room.send(RoomCommand.Leave)
        room.apply(Event.RoomLeft(RoomLeftWhy.Left))
        room.rejoin("room-b")
        assertEquals("room-b", room.joiningFor.value)
        room.apply(Event.RoomLeft(RoomLeftWhy.Unreachable))
        assertNull(room.joiningFor.value)
    }
}
