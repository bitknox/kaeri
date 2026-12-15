// A face's letter grows with the font scale until it fills what its disc fits, then stays (F105).

package app.kaeri.player.ui.room

import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.kaeri.design.COUNT_FITS
import app.kaeri.design.COUNT_SHARE
import app.kaeri.design.LETTER_FITS
import app.kaeri.design.LETTER_SHARE
import app.kaeri.design.faceTextSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FaceTextSizeTest {
    /** The letter's size on screen, in dp, at [fontScale]. */
    private fun letter(disc: Dp, fontScale: Float, share: Float = LETTER_SHARE, fits: Float = LETTER_FITS): Float {
        val density = Density(density = 1f, fontScale = fontScale)
        return with(density) { faceTextSize(disc, share, fits, density).toDp().value }
    }

    @Test
    fun atTheStandardSizeItIsTheShareOfTheDisc() {
        assertEquals(22f * LETTER_SHARE, letter(22.dp, 1f), 0.01f)
        assertEquals(48f * LETTER_SHARE, letter(48.dp, 1f), 0.01f)
    }

    @Test
    fun itGrowsWithTheFontScaleWhileItFits() {
        // 0.42 × 1.3 = 0.546 of the disc: still inside 0.6, so it grows like any text.
        assertEquals(22f * LETTER_SHARE * 1.3f, letter(22.dp, 1.3f), 0.01f)
    }

    @Test
    fun pastWhatTheDiscFitsItStays() {
        // 0.42 × 2 = 0.84 of the disc spilled out of the bar's rings; it stops at 0.6.
        assertEquals(22f * LETTER_FITS, letter(22.dp, 2f), 0.01f)
        assertEquals(36f * LETTER_FITS, letter(36.dp, 3f), 0.01f)
        assertEquals(48f * COUNT_FITS, letter(48.dp, 2f, COUNT_SHARE, COUNT_FITS), 0.01f)
    }

    @Test
    fun neverSmallerThanAtTheStandardSizeAndNeverPastTheFit() {
        for (disc in listOf(22.dp, 32.dp, 36.dp, 48.dp)) {
            var last = 0f
            for (scale in listOf(0.85f, 1f, 1.15f, 1.3f, 1.5f, 1.8f, 2f)) {
                val size = letter(disc, scale)
                assertTrue("$disc at $scale grows or stays", size >= last - 0.001f)
                assertTrue("$disc at $scale fits its disc", size <= disc.value * LETTER_FITS + 0.001f)
                last = size
            }
            assertTrue("$disc at 2.0 is at least its standard size", letter(disc, 2f) >= letter(disc, 1f))
        }
    }
}
