package app.kaeri.store.room

import app.kaeri.engine.model.Command
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.RoomStartKind
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * The engine plays nothing when a room starts an episode on this device: the app answers with
 * its own play, or the room stays Loading (the room's bar, tapped after Back, opened nothing).
 */
class RoomStartPlayTest {
    @Test
    fun everyRoomStartIsAnsweredWithThePlayOfItsEpisodeFromTheStart() {
        for (kind in RoomStartKind.entries) {
            for (at in listOf(null, 1384.0)) {
                val play = roomStartPlay(Event.RoomStarted(900001u, "7", kind, at))
                assertEquals("$kind $at", Command.Play(900001u, "7", fromStart = true), play)
            }
        }
    }
}
