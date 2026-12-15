// The foot of the TV room's column: the line under the chat ("Write from your phone") shows only
// when it fits whole. Where it would be cut, at large text with four rows, it isn't drawn at all.

package app.kaeri.tv.player.room

import android.content.ComponentName
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.kaeri.tv.TvShots
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = TvShots.TV)
class TvRailFootTest {
    val compose = createAndroidComposeRule<ComponentActivity>()

    /** The app's manifest has no plain activity for the rule to start; it is declared first. */
    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(
        object : ExternalResource() {
            override fun before() {
                val app = RuntimeEnvironment.getApplication()
                shadowOf(app.packageManager).addActivityIfNotPresent(ComponentName(app, ComponentActivity::class.java))
            }
        },
    ).around(compose)

    /** The foot in [height] of column, with the line as the rail draws it: 18 sp a line, 8 dp above. */
    private fun foot(height: Dp, fontScale: Float = 1f, line: Boolean = true) {
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, fontScale)) {
                Box(Modifier.size(200.dp, height)) {
                    TvRailFoot(
                        Modifier.fillMaxSize(),
                        chat = { Box(Modifier.fillMaxSize().testTag("chat")) },
                        line = if (line) {
                            { Text("Write from your phone", fontSize = 13.sp, lineHeight = 18.sp, modifier = Modifier.padding(top = 8.dp)) }
                        } else null,
                    )
                }
            }
        }
    }

    @Test
    fun theLineShowsWhereItFitsAndTheChatTakesTheRest() {
        foot(120.dp)
        compose.onNodeWithText("Write from your phone").assertIsDisplayed()
        compose.onNodeWithTag("chat").assertHeightIsEqualTo(120.dp - 26.dp)
    }

    @Test
    fun theLineShowsWhenItFitsExactly() {
        foot(26.dp)
        compose.onNodeWithText("Write from your phone").assertIsDisplayed()
    }

    @Test
    fun whereOnlyPartOfItFitsTheLineIsntDrawnOrSpoken() {
        // With four rows at 2.0 a few dp are left: the tops of the letters showed there.
        foot(10.dp)
        compose.onNodeWithText("Write from your phone").assertDoesNotExist()
        compose.onNodeWithTag("chat").assertHeightIsEqualTo(10.dp)
    }

    @Test
    fun atLargeTextItNeedsItsLargeHeight() {
        // 40 dp holds the line at 1.0 (26 dp). At 2.0 one line is 36 sp and 8 dp above it, 44 dp, and
        // on a device it wraps in the 200 dp column, which only adds to that.
        foot(40.dp, fontScale = 2f)
        compose.onNodeWithText("Write from your phone").assertDoesNotExist()
    }

    @Test
    fun atLargeTextItShowsWrappedWhereItFits() {
        foot(120.dp, fontScale = 2f)
        compose.onNodeWithText("Write from your phone").assertIsDisplayed()
    }

    @Test
    fun withoutALineTheChatTakesItAll() {
        foot(60.dp, line = false)
        compose.onNodeWithTag("chat").assertHeightIsEqualTo(60.dp)
    }
}
