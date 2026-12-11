package app.kaeri.store.room

import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.PausedFor
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomView
import app.kaeri.engine.model.WaitReason
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/**
 * Session F70: the room waited for Ren's seek. Its line said "Seeking · 7 s" and Ren's row said
 * "Loading · 7 s" for the same wait. The row says the wait's own reason, as the line does.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomWaitWordTest {
    private val c = RoomCopy(RuntimeEnvironment.getApplication())
    private val ren = RoomMember("ren", "Ren", you = false, state = MemberState.LOADING, sinceMs = 0)

    private fun waiting(reason: WaitReason) = RoomView(
        roomId = "room-a",
        name = "Ada's room",
        episode = RoomEpisode(900001u, "7"),
        position = 300.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-a",
        playing = true,
        waiting = listOf(PausedFor("ren", "Ren", you = false, reason = reason, sinceMs = 0)),
    )

    @Test
    fun aRowTheRoomWaitsOnForASeekSaysSeekingAsTheLineDoes() {
        val view = waiting(WaitReason.SEEKING)
        assertEquals(c.reasonFor(WaitReason.SEEKING, 7), RoomWords.word(c, view, ren, 7_000))
        assertEquals(c.pausedFor("Ren"), RoomWords.line(c, view, listOf(ren), 7_000, 300.0).title)
        assertEquals(c.reasonFor(WaitReason.SEEKING, 7), RoomWords.line(c, view, listOf(ren), 7_000, 300.0).detail)
    }

    @Test
    fun loadingStaysLoading() {
        assertEquals(c.loading(7), RoomWords.word(c, waiting(WaitReason.LOADING), ren, 7_000))
        // Not waited on at all: the member's own state.
        val free = waiting(WaitReason.SEEKING).copy(waiting = emptyList())
        assertEquals(c.loading(7), RoomWords.word(c, free, ren, 7_000))
    }

    /** 0.6.1 E13: someone the room waits for and can't hear reads Reconnecting, on the row and the line. */
    @Test
    fun aWaitForSomeoneUnheardSaysReconnecting() {
        val view = waiting(WaitReason.RECONNECTING)
        val gone = ren.copy(state = MemberState.RECONNECTING)
        assertEquals(c.RECONNECTING, RoomWords.word(c, view, gone, 16_000))
        val line = RoomWords.line(c, view, listOf(gone), 16_000, 300.0)
        assertEquals(c.pausedFor("Ren"), line.title)
        assertEquals(c.reasonFor(WaitReason.RECONNECTING, 16), line.detail)
        assertEquals(c.still(view.waiting), c.stillReconnecting("Ren", 1))
    }
}
