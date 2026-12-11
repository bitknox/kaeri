// The Up next card fades out with what it showed: at the roll the next episode's own card (episode
// 9) arrives at once, and the fading card turned to "Episode 9" over the held episode 7 frame.

package app.kaeri.player.ui

import android.graphics.Bitmap
import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import app.kaeri.design.KaeriTheme
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.NextEpisode
import app.kaeri.engine.model.PlayerOp
import app.kaeri.engine.model.PlayerUi
import app.kaeri.i18n.Strings
import app.kaeri.player.MpvEvent
import app.kaeri.player.MpvNative
import app.kaeri.player.MpvValue
import app.kaeri.player.PlayerModel
import app.kaeri.player.ScriptedMpv
import app.kaeri.store.AppStore
import app.kaeri.ui.LocalAppStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class UpNextExitTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var time = 0L
    private lateinit var mpv: ScriptedMpv

    private fun onUi(block: () -> Unit) {
        compose.runOnUiThread(block)
        compose.waitForIdle()
    }

    @Test
    fun theFadingCardKeepsTheEpisodeItShowed() {
        val model = PlayerModel(send = {}, backend = { ScriptedMpv().also { mpv = it } }, scope = scope, now = { time }, hwdec = "no")
        val store = AppStore(scope, clock = { 0L })
        onUi { model.apply(Event.PlayerOps(1u, listOf(PlayerOp.Open(false, null, null), PlayerOp.Load("/media/7.mkv", emptyList())))) }
        for (event in listOf(
            MpvEvent.of(MpvNative.Event.START_FILE),
            MpvEvent.of(MpvNative.Event.FILE_LOADED),
            MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART),
            MpvEvent.property("duration", MpvValue.Real(600.0)),
        )) onUi { mpv.emit(event) }
        onUi {
            model.snapshot = { Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888) }
            model.apply(Event.PlayerUi(1u, PlayerUi.UpNext(NextEpisode("8", "A Town Without Night", null), true, 570.0, 10u, 3u)))
        }
        onUi { mpv.emit(MpvEvent.property("time-pos", MpvValue.Real(575.0))) }
        compose.setContent {
            KaeriTheme {
                CompositionLocalProvider(LocalAppStore provides store) {
                    CornerCard(model, chromeVisible = false, throughGround = { 0f })
                }
            }
        }
        val context = compose.activity
        val eight = Strings.episodeNumberPlain(context, "8")
        val nine = Strings.episodeNumberPlain(context, "9")
        compose.onNodeWithText(eight).assertExists()

        // Zero: the roll, and at once episode 8's start with its own Up next.
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { mpv.emit(MpvEvent.property("time-pos", MpvValue.Real(580.0))) }
        compose.runOnUiThread {
            model.apply(Event.PlayerUi(2u, PlayerUi.Starting(900_001u, "Stardust Wayfarer", "8", null, null, null)))
            model.apply(Event.PlayerUi(2u, PlayerUi.UpNext(NextEpisode("9", "The Last Lamplighter", null), true, null, 10u, 3u)))
        }
        compose.mainClock.advanceTimeByFrame()
        compose.mainClock.advanceTimeByFrame()
        compose.onAllNodesWithText(nine).assertCountEquals(0)
    }
}
