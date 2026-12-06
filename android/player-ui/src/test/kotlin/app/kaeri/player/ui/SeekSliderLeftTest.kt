// The seek line leaving the screen under a moving finger (F64): the room's side closing mid-drag
// took the line away before the release, so the scrub stayed on for good, the controls held and the
// bubble up. The finger never let go, so the scrub drops and nothing is sought.

package app.kaeri.player.ui

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import app.kaeri.design.KaeriTheme
import app.kaeri.engine.model.Command
import app.kaeri.engine.model.PlayerCommand
import app.kaeri.player.PlayerModel
import app.kaeri.player.ScriptedMpv
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class SeekSliderLeftTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    @After
    fun tearDown() = scope.cancel()

    private val sent = mutableListOf<Command>()
    private val model = PlayerModel(send = { sent += it }, backend = { ScriptedMpv() }, scope = scope, now = { 0L }, hwdec = "no")

    private fun sought(): Boolean = sent.any {
        (it is Command.Player && it.v1 is PlayerCommand.SeekTo) || (it is Command.Control && it.command is PlayerCommand.SeekTo)
    }

    @Test
    fun aLineThatLeavesUnderTheFingerDropsTheScrubAndSeeksNothing() {
        var shown by mutableStateOf(true)
        compose.setContent {
            KaeriTheme {
                Box(Modifier.width(360.dp).testTag("line")) { // i18n-skip: a test tag
                    if (shown) SeekSlider(model, null, emptyList(), Modifier.fillMaxWidth())
                }
            }
        }
        compose.waitForIdle()
        compose.onNodeWithTag("line").performTouchInput { // i18n-skip: a test tag
            down(centerLeft + Offset(40f, 0f))
            moveBy(Offset(120f, 0f))
            moveBy(Offset(120f, 0f))
        }
        compose.waitForIdle()
        assertNotNull("the drag scrubs", model.scrubbing)

        // The line goes with the finger still down.
        compose.runOnUiThread { shown = false }
        compose.waitForIdle()
        assertNull("the scrub drops", model.scrubbing)
        assertFalse("nothing holds the controls up", "scrub" in model.holds) // i18n-skip: a hold's name
        assertEquals("the time goes back to the player's", 0.0, model.position, 0.0)
        assertFalse("nothing is sought: the finger never let go", sought())
    }
}
