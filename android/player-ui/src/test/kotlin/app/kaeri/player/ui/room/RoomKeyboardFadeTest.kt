// The room's top rows on the keyboard's own motion, on iPhone's timing (F100): rising, the faces
// and their rule fade out in the first half while their place closes with the keyboard; falling,
// their place opens with it while they stay hidden, and they fade in whole once it is open.

package app.kaeri.player.ui.room

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RoomKeyboardFadeTest {
    // The line, its buttons, the faces and their rule, in px.
    private val rows = listOf(120, 60, 200, 40)

    // 180 px keep the line and its buttons; 420 px keep every row.
    private fun rising(fraction: Float) = roomRowsPlan(rows, from = 420, to = 180, fraction = fraction)
    private fun falling(fraction: Float) = roomRowsPlan(rows, from = 180, to = 420, fraction = fraction)

    @Test
    fun theFacesFadeOutInTheFirstHalfOfTheRise() {
        val start = rising(0f)
        assertEquals(1f, start.alpha, 0f)
        assertEquals(4, start.drawn)
        assertEquals(420, start.height)

        // A quarter of the way up they are half gone, and their place a quarter closed.
        val quarter = rising(0.25f)
        assertEquals(0.5f, quarter.alpha, 0f)
        assertEquals(180 + 180, quarter.height)

        // Half way up they are gone, before the closing edge reaches them.
        val half = rising(0.5f)
        assertEquals(0f, half.alpha, 0f)
        assertEquals(2, half.whole)
        assertEquals(4, half.drawn)
        assertEquals(180 + 120, half.height)

        val end = rising(1f)
        assertEquals(0f, end.alpha, 0f)
        assertEquals(180, end.height)
    }

    @Test
    fun theirPlaceOpensWithTheFallWhileTheyStayHidden() {
        for ((fraction, height) in listOf(0f to 180, 0.5f to 300, 1f to 420)) {
            val plan = falling(fraction)
            assertEquals("hidden at $fraction", 0f, plan.alpha, 0f)
            assertEquals("the place at $fraction", height, plan.height)
        }
    }

    @Test
    fun theyFadeInWholeOnceTheirPlaceIsOpen() {
        assertEquals(0f, roomRowsBack(0), 0.001f)
        val mid = roomRowsBack(100)
        assertTrue("part way at 100 ms: $mid", mid > 0f && mid < 1f)
        // Motion.fadeIn's 200 ms: with the keyboard's fall before it, whole about 0.4 s after the
        // keyboard starts down, as on iPhone.
        assertEquals(1f, roomRowsBack(RoomRowsBackMillis), 0.001f)
        assertEquals(1f, roomRowsBack(400), 0.001f)
    }

    @Test
    fun aRowComesBackOnlyWhenItFitsWholeWhereTheKeyboardStops() {
        // The keyboard falls only partway (a shorter panel): room for the faces but not their rule.
        val plan = roomRowsPlan(rows, from = 180, to = 400, fraction = 0.5f)
        assertEquals(0f, plan.alpha, 0f)
        assertEquals(2, plan.whole)
        assertEquals(3, plan.drawn)
        assertEquals(180 + 100, plan.height)
    }

    @Test
    fun withTheKeyboardStillTheRowsThatFitShowWhole() {
        val plan = roomRowsPlan(rows, from = 300, to = 300, fraction = 1f)
        assertEquals(1f, plan.alpha, 0f)
        assertEquals(2, plan.whole)
        assertEquals(2, plan.drawn)
        assertEquals(180, plan.height)
    }

    @Test
    fun theMotionFollowsTheKeyboardAndTheBarsTheFieldClears() {
        // Rising from nothing to 800 px over 60 px of bars, a quarter of the way.
        val motion = roomKeyboardMotion(now = 200, source = 0, target = 800, bars = 60)!!
        assertEquals(0.25f, motion.fraction, 0f)
        assertEquals(140, motion.start)
        assertEquals(-600, motion.end)
        // Falling, three quarters of the way down.
        val down = roomKeyboardMotion(now = 200, source = 800, target = 0, bars = 60)!!
        assertEquals(0.75f, down.fraction, 0f)
        assertEquals(-600, down.start)
        assertEquals(140, down.end)
        // Settled, or insets that are no motion at all (a keyboard set without one): nothing moves.
        assertNull(roomKeyboardMotion(now = 800, source = 0, target = 800, bars = 60))
        assertNull(roomKeyboardMotion(now = 330, source = 0, target = 0, bars = 60))
    }
}
