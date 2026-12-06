// The review's captures for what the testing engine's fake room has no scene for, as a phone draws
// it: the room alert for each reason a join can end, and Everyone after someone left (the sheet
// opens from More, which takes five people; the fake room's Left has three).
// `./gradlew :player-ui:testFixturesDebugUnitTest --tests '*RoomReviewShots*' -Proborazzi.test.record=true`

package app.kaeri.player.ui.room

import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import app.kaeri.design.KaeriTheme
import app.kaeri.design.ObiSilk
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.Msg
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomLeftWhy
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomTarget
import app.kaeri.engine.model.RoomView
import app.kaeri.player.PlayerShots
import app.kaeri.store.room.RoomModel
import com.github.takahirom.roborazzi.captureScreenRoboImage
import com.github.takahirom.roborazzi.roborazziSystemPropertyOutputDirectory
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@OptIn(com.github.takahirom.roborazzi.ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], qualifiers = PlayerShots.PHONE_PORTRAIT)
class RoomReviewShots {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private fun shoot(name: String, why: RoomLeftWhy) {
        val room = RoomModel()
        room.invitedBy(RoomTarget(link = "https://kaeri.app/r#v1.invite", relays = emptyList(), by = "Mika", title = null, episode = null))
        room.join()
        room.apply(Event.RoomLeft(why))
        compose.setContent {
            KaeriTheme {
                Box(Modifier.fillMaxSize().background(ObiSilk.Ground)) {
                    room.left.collectAsState().value?.let { RoomLeftAlert(room, it) }
                }
            }
        }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        captureScreenRoboImage("${roborazziSystemPropertyOutputDirectory()}/room-alert-$name.png")
    }

    @Test
    fun replaced() = shoot("replaced", RoomLeftWhy.Failed(Msg.RoomLookReplaced))

    @Test
    fun no_answer() = shoot("no-answer", RoomLeftWhy.Failed(Msg.RoomLookNoAnswer))

    @Test
    fun unreachable() = shoot("unreachable", RoomLeftWhy.Unreachable)

    /** Ren left a minute ago: the sheet's count and its rows. */
    @Test
    fun everyone_after_one_left() {
        val now = 1_800_000_000_000L
        val view = RoomView(
            roomId = "room-1",
            name = "Mika's room",
            episode = RoomEpisode(900001u, "9"),
            position = 12.0,
            positionAtMs = 0,
            connection = RoomConnection.Connected,
            link = "https://kaeri.app/r#v1.room-1",
        )
        val people = listOf(
            RoomMember("me", "Ada", you = true, state = MemberState.WATCHING),
            RoomMember("mika", "Mika", you = false, state = MemberState.WATCHING),
            RoomMember("ren", "Ren", you = false, state = MemberState.LEFT, sinceMs = now - 60_000),
        )
        compose.setContent {
            KaeriTheme {
                Box(Modifier.fillMaxSize().background(ObiSilk.Ground)) { EveryoneContent(view, people, now) }
            }
        }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        captureScreenRoboImage("${roborazziSystemPropertyOutputDirectory()}/room-everyone-after-one-left.png")
    }
}
