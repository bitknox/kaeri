package app.kaeri.ui

import app.kaeri.engine.model.Entry
import app.kaeri.engine.model.EpisodeRow
import app.kaeri.engine.model.TitleProgress
import app.kaeri.store.CalendarModel
import java.time.Instant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The calendar dates each row by its own instant and marks it watched by its own episode. */
class CalendarDatesTest {
    private val day = 86_400L
    private val anchor = 1_800_000_000L

    /**
     * A page loaded a day after the window was made: its rows count down from then, so the anchor
     * plus that countdown put the broadcast a day early.
     */
    @Test
    fun a_page_loaded_a_day_later_keeps_its_days() {
        val airs = anchor + 3 * day
        val row = Entry(id = 1u, title = "Lantern Harbour", airingIn = airs - (anchor + day), airingAt = airs, airingEpisode = 8u)
        val window = CalendarModel.Window(anchor = anchor, rows = listOf(row))
        assertEquals(Instant.ofEpochSecond(airs - day), Instant.ofEpochSecond(anchor).plusSeconds(row.airingIn!!))
        assertEquals(listOf(Instant.ofEpochSecond(airs)), window.broadcasts().map { it.airs })
    }

    /**
     * Nine episodes watched, out of order, count past episode 8 and 9, though 8 is unwatched and 9
     * has not aired: only the rows the engine marks are watched.
     */
    @Test
    fun only_the_rows_the_engine_marks_are_watched() {
        val progress = TitleProgress(done = 9u, next = 8u)
        fun row(episode: UInt, watched: Boolean) = Broadcast(
            Entry(id = 1u, title = "Lantern Harbour", progress = progress, airingAt = anchor, airingEpisode = episode, airingWatched = watched),
            episode,
            Instant.ofEpochSecond(anchor),
        )
        assertTrue(progress.done >= 9u)
        assertTrue(row(7u, watched = true).watched)
        assertFalse(row(8u, watched = false).watched)
        assertFalse(row(9u, watched = false).watched)
    }

    private fun episode(number: String, completed: Boolean) = EpisodeRow(
        number = number, title = null, thumbnail = null, description = null,
        durationSecs = null, watched = if (completed) 1.0 else 0.0, completed = completed, kind = null, skippable = false,
        airsAt = null,
    )

    /** An episode watched since the calendar came is ticked by its table; the others keep their mark. */
    @Test
    fun the_episode_table_ticks_a_broadcast_watched_since() {
        val broadcast = Broadcast(
            Entry(id = 1u, title = "Lantern Harbour", airingAt = anchor, airingEpisode = 8u),
            8u,
            Instant.ofEpochSecond(anchor),
        )
        val table = listOf(episode("7", true), episode("8", true), episode("9", false))
        assertTrue(broadcast.markedBy(table).watched)
        assertFalse(broadcast.markedBy(listOf(episode("7", true), episode("9", true))).watched)
        assertFalse(broadcast.markedBy(null).watched)
    }
}
