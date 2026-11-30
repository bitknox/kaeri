// A Join or Rejoin while its join is under way: "Joining…" in the same button, which keeps its
// width, and screen readers hear only what shows.

package app.kaeri.ui

import androidx.activity.ComponentActivity
import androidx.compose.material3.Button
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.width
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class JoiningLabelTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun joiningSaysSoInTheSameWidth() {
        var joining by mutableStateOf(false)
        compose.setContent { Button(onClick = {}, modifier = Modifier.testTag("join")) { JoiningLabel("Join", joining) } }
        compose.onNodeWithText("Join").assertExists()
        compose.onNodeWithText("Joining…").assertDoesNotExist()
        val before = compose.onNodeWithTag("join").getUnclippedBoundsInRoot().width

        joining = true
        compose.waitForIdle()
        compose.onNodeWithText("Joining…").assertExists()
        compose.onNodeWithText("Join").assertDoesNotExist()
        assertEquals(before, compose.onNodeWithTag("join").getUnclippedBoundsInRoot().width)

        joining = false
        compose.waitForIdle()
        compose.onNodeWithText("Join").assertExists()
        assertEquals(before, compose.onNodeWithTag("join").getUnclippedBoundsInRoot().width)
    }
}
