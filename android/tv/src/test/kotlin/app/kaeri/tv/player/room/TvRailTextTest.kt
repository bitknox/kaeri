// The TV rail's show and D-pad hint by font scale: nothing cut at Android's text sizes.

package app.kaeri.tv.player.room

import org.junit.Assert.assertEquals
import org.junit.Test

class TvRailTextTest {
    @Test
    fun upToTheStandardSizesTheShowTakesTwoLinesWithTheHintUnderTheBar() {
        for (scale in listOf(0.85f, 1f, 1.15f)) assertEquals("$scale", TvRailText(showLines = 2, hintUnderProgress = true, episodeName = true), tvRailText(scale))
    }

    @Test
    fun at13TheHintMovesToTheRoomsColumn() {
        assertEquals(TvRailText(showLines = 2, hintUnderProgress = false, episodeName = true), tvRailText(1.3f))
    }

    @Test
    fun from15TheShowTakesOneLineTheEpisodeGoesByItsNumberAndTheHintIsBackUnderTheBar() {
        for (scale in listOf(1.5f, 1.7f, 1.8f, 2f)) assertEquals("$scale", TvRailText(showLines = 1, hintUnderProgress = true, episodeName = false), tvRailText(scale))
    }

    @Test
    fun theEpisodesNameGivesWayToTheShowsTitleOnOneLine() {
        val line = "Episode 9 · The Last Lamplighter" // i18n-skip: a made-up episode
        assertEquals(line, tvRailText(1.3f).episode(line, "Episode 9"))
        assertEquals("Episode 9", tvRailText(2f).episode(line, "Episode 9"))
    }
}
