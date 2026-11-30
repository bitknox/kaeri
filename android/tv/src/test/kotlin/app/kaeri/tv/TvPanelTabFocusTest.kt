// The TV player panel's tabs: Down pressed while the tabs still crossfade, or before the tab coming
// in is laid out, lands in that tab; a tab left before then keeps focus on the tabs; and the tab
// fading out takes no focus, so focus never goes with its rows.

package app.kaeri.tv

import android.content.ComponentName
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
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
import org.junit.Assert.assertEquals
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
import app.kaeri.i18n.Strings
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

    /** The panel open on Episodes, focus on its tab, the clock stopped. */
    private fun panelOnTheEpisodesTab() {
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
        compose.mainClock.autoAdvance = false
    }

    private fun press(key: Key) = compose.onNode(isFocused()).performKeyInput { pressKey(key) }

    /** [keys] one after another before any frame, as presses that come between two frames. */
    private fun inOneFrame(keys: List<Key>) = compose.onNode(isFocused()).performKeyInput {
        for (key in keys) {
            keyDown(key)
            keyUp(key)
        }
    }

    /**
     * The tab change reaches composition, and frames run [ms] into the crossfade. The apply notice
     * is sent here, not left to the main looper: a test failing mid-fade before this one can leave
     * the looper's own notice undelivered.
     */
    private fun into(ms: Long) {
        compose.runOnUiThread { Snapshot.sendApplyNotifications() }
        shadowOf(Looper.getMainLooper()).idle()
        compose.mainClock.advanceTimeBy(ms)
    }

    /** Past the crossfade and any wait for a tab's rows. */
    private fun settle() {
        compose.mainClock.advanceTimeBy(1_000)
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
    }

    @Test
    fun downDuringTheTabCrossfadeLandsInTheTabComingIn() {
        panelOnTheEpisodesTab()
        // Right to Sources, and Down 100 ms into the 300 ms crossfade, both tabs drawn.
        press(Key.DirectionRight)
        into(100)
        compose.onNodeWithTag("tv-panel-tab-sources").assertIsFocused()
        compose.onNodeWithTag("tv-panel-sources").assertExists()
        press(Key.DirectionDown)
        settle()
        // Focus is on a row of Sources, still in the panel.
        compose.onNode(isFocused() and hasAnyAncestor(hasTestTag("tv-panel-sources"))).assertExists()
    }

    @Test
    fun rightAndDownInOneFrameLandInTheTabComingIn() {
        panelOnTheEpisodesTab()
        // Both keys before a frame: Sources' rows are not laid out when Down comes.
        inOneFrame(listOf(Key.DirectionRight, Key.DirectionDown))
        settle()
        assertEquals(PanelTab.Sources, model.panelTab)
        compose.onNode(isFocused() and hasAnyAncestor(hasTestTag("tv-panel-sources"))).assertExists()
    }

    @Test
    fun aTabLeftBeforeItsRowsCameKeepsFocusOnTheTabs() {
        panelOnTheEpisodesTab()
        // Down waits for Sources' rows; Left back to Episodes before they come ends that wait.
        inOneFrame(listOf(Key.DirectionRight, Key.DirectionDown, Key.DirectionLeft))
        settle()
        assertEquals(PanelTab.Episodes, model.panelTab)
        compose.onNodeWithTag("tv-panel-tab-episodes").assertIsFocused()
    }

    @Test
    fun theTabFadingOutTakesNoFocus() {
        panelOnTheEpisodesTab()
        val loading = Strings.playerSheetEpisodesLoading(RuntimeEnvironment.getApplication())
        press(Key.DirectionRight)
        into(100)
        // Episodes fades out under Sources: its row is still drawn, and takes no focus.
        compose.onNode(hasText(loading), useUnmergedTree = true).requestFocus()
        compose.onNodeWithTag("tv-panel-tab-sources").assertIsFocused()
        settle()
        compose.onNodeWithTag("tv-panel-tab-sources").assertIsFocused()
    }
}
