// Remove animations (animator scale 0) keeps the Up next roll's crossfade (U1, native-ux "Reduce
// Motion keeps the crossfade"): the held last frame still fades over the next episode rather than
// snap. A switch's plain fade follows the system's scale, which shows the scale here is 0.

package app.kaeri.player.ui

import androidx.activity.ComponentActivity
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.MotionDurationScale
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import app.kaeri.design.rememberHeldFade
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class HeldFadeTest {
    /** The system's Remove animations: every animation's clock at 0. */
    private object Removed : MotionDurationScale {
        override val scaleFactor = 0f
    }

    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>(effectContext = Removed)

    /** The held picture's alpha [ms] after its hold lets go. */
    private fun alphaAfter(crossfade: Boolean, ms: Long): Float {
        val up = mutableStateOf(true)
        var alpha: () -> Float = { -1f }
        compose.mainClock.autoAdvance = false
        compose.setContent { alpha = rememberHeldFade(up.value, crossfade, fadeMs = 300) }
        compose.mainClock.advanceTimeByFrame()
        assertEquals("full while it holds", 1f, alpha(), 0f)
        // In a snapshot of its own, applied at once, so the recomposer hears of it. A plain write
        // waits in the global snapshot for an apply notification, and with the clock paused the
        // frames below never send one: nothing recomposed and the fade never started.
        Snapshot.withMutableSnapshot { up.value = false }
        compose.mainClock.advanceTimeByFrame()
        compose.mainClock.advanceTimeBy(ms)
        return alpha()
    }

    @Test
    fun aRollsCrossfadeStillRunsWithRemoveAnimationsOn() {
        val alpha = alphaAfter(crossfade = true, ms = 100)
        assertTrue("part way through the crossfade, not snapped: $alpha", alpha in 0.05f..0.95f)
    }

    @Test
    fun aRollsCrossfadeEndsWithTheFrameGone() {
        assertEquals(0f, alphaAfter(crossfade = true, ms = 1_000), 0.01f)
    }

    @Test
    fun aSwitchsFadeFollowsTheSystemScale() {
        assertEquals("gone at once at scale 0", 0f, alphaAfter(crossfade = false, ms = 100), 0f)
    }
}
