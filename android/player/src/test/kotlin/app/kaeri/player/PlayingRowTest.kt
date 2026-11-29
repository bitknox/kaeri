// The playing row's detail line in the Episodes panel: the time left only once a length is known.

package app.kaeri.player

import app.kaeri.engine.model.EpisodeRow
import app.kaeri.i18n.Strings
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class PlayingRowTest {
    private val context = RuntimeEnvironment.getApplication()

    private fun row(durationSecs: ULong?) = EpisodeRow(
        number = "7", title = "Episode title 7", thumbnail = null, description = null, // i18n-skip
        durationSecs = durationSecs, watched = 0.0, completed = false, kind = null, skippable = false,
        airsAt = null, synopsisPending = false, spoilerAhead = false,
    )

    private fun detail(row: EpisodeRow, position: Double, duration: Double?) =
        PanelWords.detail(context, row, current = true, metadataOnly = false, position = position, duration = duration)

    @Test
    fun withNoLengthKnownThePlayingRowClaimsNoTimeLeft() {
        assertEquals("Playing", detail(row(null), position = 30.0, duration = null)) // i18n-skip
        assertEquals("Playing", detail(row(null), position = 30.0, duration = 0.0)) // i18n-skip
    }

    @Test
    fun theTimeLeftComesFromMpvsLengthThenTheTables() {
        val elevenLeft = Strings.episodeRowPlaying(context, Strings.timeMinutesLeft(context, 11))
        assertEquals(elevenLeft, detail(row(null), position = 780.0, duration = 1440.0))
        assertEquals(elevenLeft, detail(row(1440u), position = 780.0, duration = null))
    }
}
