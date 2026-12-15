// The room's line keeps the player's last place on the room's episode once the player's file is
// gone: on the black frame after an episode's end it read "Episode 7 · 0:00".

package app.kaeri.store.room

import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomView
import org.junit.Assert.assertEquals
import org.junit.Test

class RoomPlaceKeeperTest {
    private fun view(episode: String = "7", position: Double = 1420.0, playing: Boolean = false) = RoomView(
        roomId = "room-a",
        name = "Ada",
        connection = RoomConnection.Connected,
        episode = RoomEpisode(900001u, episode),
        position = position,
        positionAtMs = 1_000,
        playing = playing,
    )

    @Test
    fun theLineFollowsThePlayerWhileItPlaysTheRoomsEpisode() {
        val keeper = RoomPlaceKeeper()
        assertEquals(1419.5, keeper.place(view(), 2_000, 900001u, "7", loaded = true, playerS = 1419.5), 0.0)
    }

    @Test
    fun theEndFrameKeepsWhereThePlayerStoppedNotZero() {
        val keeper = RoomPlaceKeeper()
        keeper.place(view(), 2_000, 900001u, "7", loaded = true, playerS = 1419.5)
        // The file ended: mpv unloaded it, the player reads 0 with no duration.
        assertEquals(1419.5, keeper.place(view(), 3_000, 900001u, "7", loaded = false, playerS = 0.0), 0.0)
        // The player closed: no episode on screen.
        assertEquals(1419.5, keeper.place(view(), 4_000, null, null, loaded = false, playerS = 0.0), 0.0)
    }

    @Test
    fun theNextEpisodesFileBeforeTheRoomMovesOnIsNotTheRoomsPlace() {
        val keeper = RoomPlaceKeeper()
        keeper.place(view(), 2_000, 900001u, "7", loaded = true, playerS = 1419.5)
        assertEquals(1419.5, keeper.place(view(), 3_000, 900001u, "8", loaded = true, playerS = 0.0), 0.0)
    }

    @Test
    fun beforeThePlayerHasTheEpisodeTheLineReadsTheRoomsOwnPlace() {
        val keeper = RoomPlaceKeeper()
        assertEquals(1420.0, keeper.place(view(), 2_000, null, null, loaded = false, playerS = 0.0), 0.0)
    }

    @Test
    fun aNewRoomEpisodeForgetsTheOldPlace() {
        val keeper = RoomPlaceKeeper()
        keeper.place(view(), 2_000, 900001u, "7", loaded = true, playerS = 1419.5)
        assertEquals(0.0, keeper.place(view(episode = "8", position = 0.0), 3_000, 900001u, "7", loaded = false, playerS = 0.0), 0.0)
    }
}
