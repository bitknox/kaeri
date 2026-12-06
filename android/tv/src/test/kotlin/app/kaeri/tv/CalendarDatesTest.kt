package app.kaeri.tv

import app.kaeri.engine.model.Entry
import app.kaeri.store.CalendarModel
import app.kaeri.tv.screens.airings
import java.time.Instant
import org.junit.Assert.assertEquals
import org.junit.Test

/** The TV calendar dates each row by its own instant, not by the window's anchor. */
class CalendarDatesTest {
    private val day = 86_400L
    private val anchor = 1_800_000_000L

    /**
     * A page loaded a day after the window was made: its rows count down from then, so the anchor
     * plus that countdown put each broadcast a day early, and out of order with the first page's.
     */
    @Test
    fun a_page_loaded_a_day_later_keeps_its_days() {
        val first = Entry(id = 1u, title = "Lantern Harbour", airingIn = 2 * day, airingAt = anchor + 2 * day, airingEpisode = 3u)
        val later = Entry(id = 2u, title = "Paper Kite", airingIn = day + 3_600, airingAt = anchor + 2 * day + 3_600, airingEpisode = 5u)
        val window = CalendarModel.Window(anchor = anchor, rows = listOf(first, later))
        assertEquals(
            listOf(anchor + 2 * day, anchor + 2 * day + 3_600).map(Instant::ofEpochSecond),
            window.airings().map { it.at },
        )
    }
}
