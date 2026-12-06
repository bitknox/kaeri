// The room's line as a screen reader has it: the words as shown, read out only when its key
// changes, never on a tick of its clock.

package app.kaeri.player.ui.room

import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import app.kaeri.store.room.RoomLine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomLineSpokenTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private fun spoken(): Pair<String, Boolean> {
        val node = compose.onNode(hasContentDescription("Watching together", substring = true)).fetchSemanticsNode()
        val desc = node.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString() ?: ""
        return desc to (node.config.getOrNull(SemanticsProperties.LiveRegion) != null)
    }

    @Test
    fun theLineReadsTheClockAsShownAndOnlyANewKeyIsReadOut() {
        // While playing the key leaves the clock out, as RoomWords.lineKey does.
        var line by mutableStateOf(RoomLine("Watching together", "Episode 7 · 0:00", key = "watching|7"))
        compose.setContent { RoomLineBlock(line) }
        assertEquals("Watching together. Episode 7 · 0:00" to true, spoken())

        // The clock ticks: focus reads the shown time, and nothing is read out.
        line = RoomLine("Watching together", "Episode 7 · 18:49", key = "watching|7")
        compose.waitForIdle()
        val (ticked, tickedLive) = spoken()
        assertEquals("Watching together. Episode 7 · 18:49", ticked)
        assertFalse(tickedLive)

        // A new key (the next episode) is read out again, with its own words.
        line = RoomLine("Watching together", "Episode 8 · 0:00", key = "watching|8")
        compose.waitForIdle()
        assertEquals("Watching together. Episode 8 · 0:00" to true, spoken())
    }

    @Test
    fun theLiveRegionLastsWhileTheKeysWordsShow() {
        assertTrue(roomLineLive("Paused. Episode 7 · 3:04", "Paused. Episode 7 · 3:04"))
        assertFalse(roomLineLive("Watching together. Episode 7 · 3:05", "Watching together. Episode 7 · 3:04"))
    }
}
