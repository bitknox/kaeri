// The TV player panel's tabs: Down pressed while the tabs still crossfade lands in the tab coming
// in, so focus never goes with the rows of the tab fading out.

package app.kaeri.tv

import android.content.ComponentName
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.requestFocus
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import app.kaeri.engine.model.Event
import app.kaeri.player.PanelTab
import app.kaeri.player.PlayerModel
import app.kaeri.player.ScriptedMpv
import app.kaeri.store.AppStore
import app.kaeri.testkit.FixtureArt
import app.kaeri.tv.player.TvPlayerPanel
import app.kaeri.tv.ui.LocalAppStore
import app.kaeri.tv.ui.TvTheme

@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = TvShots.TV)
class TvPanelTabFocusTest {
    val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(
        object : ExternalResource() {
            override fun before() {
                val app = RuntimeEnvironment.getApplication()
                shadowOf(app.packageManager).addActivityIfNotPresent(ComponentName(app, ComponentActivity::class.java))
            }
        },
    ).around(compose)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    @After
    fun tearDown() = scope.cancel()

    private val model = PlayerModel(send = {}, backend = { ScriptedMpv() }, scope = scope, now = { 0L }, hwdec = "no")

    @Test
    fun downDuringTheTabCrossfadeLandsInTheTabComingIn() {
        val store = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        compose.runOnUiThread {
            model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "7", null, 1.0)) // i18n-skip
            model.panelTab = PanelTab.Episodes
        }
        compose.setContent {
            TvTheme {
                CompositionLocalProvider(LocalAppStore provides store) {
                    Box(Modifier.fillMaxSize()) { TvPlayerPanel(model, Modifier) }
                }
            }
        }
        compose.waitForIdle()
        compose.onNodeWithTag("tv-panel-tab-episodes").requestFocus()
        compose.waitForIdle()

        // Right to Sources, and Down 100 ms into the 300 ms crossfade.
        compose.mainClock.autoAdvance = false
        compose.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionRight) }
        compose.mainClock.advanceTimeBy(100)
        compose.onNodeWithTag("tv-panel-tab-sources").assertIsFocusedNode()
        compose.onNode(isFocused()).performKeyInput { pressKey(Key.DirectionDown) }
        compose.mainClock.advanceTimeBy(1_000)
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()

        // Focus is on a row of Sources, still in the panel.
        compose.onNode(isFocused() and hasAnyAncestor(hasTestTag("tv-panel-sources"))).assertExists()
    }

    private fun androidx.compose.ui.test.SemanticsNodeInteraction.assertIsFocusedNode() =
        assert(isFocused())
}
