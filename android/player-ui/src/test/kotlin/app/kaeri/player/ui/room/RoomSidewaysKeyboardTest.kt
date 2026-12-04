// Sideways, the room beside the picture keeps its chat field above an open keyboard, as it does
// upright (F66: on a phone turned sideways the keyboard covered the field and Send).

package app.kaeri.player.ui.room

import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomConversation
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomView
import app.kaeri.store.room.RoomModel
import kotlin.math.roundToInt
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w800dp-h360dp-land")
class RoomSidewaysKeyboardTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val view = RoomView(
        roomId = "room-1",
        name = "Mika's room",
        episode = RoomEpisode(900001u, "7"),
        position = 404.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-1",
    )

    /** The keyboard open, [height] tall, as the window hands it to the app drawn edge to edge. */
    private fun keyboard(height: Int) = compose.runOnUiThread {
        val activity = compose.activity
        val ime = WindowInsetsCompat.Type.ime()
        val insets = WindowInsetsCompat.Builder()
            .setInsets(ime, Insets.of(0, 0, 0, (height * activity.resources.displayMetrics.density).roundToInt()))
            .setVisible(ime, true)
            .build()
        val content = activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
        ViewCompat.dispatchApplyWindowInsets(content, insets)
    }

    @Test
    fun theFieldStaysAboveAnOpenKeyboardSideways() {
        val room = RoomModel { }
        compose.runOnUiThread { room.show(view, conversation = RoomConversation(lines = emptyList(), marks = emptyList(), failed = null)) }
        // The room beside the picture, as RoomAround draws it: the upright room less its video.
        compose.setContent {
            Box(Modifier.width(RoomSideWidth).fillMaxHeight()) {
                RoomUpright(room, 404.0, video = {}, showVideo = false)
            }
        }
        // A sideways phone's keyboard takes about two thirds of its height (the F66 shot: 685 of 1080 px).
        keyboard(230)
        compose.waitForIdle()

        val screen = compose.onRoot().getBoundsInRoot()
        val keyboardTop = screen.bottom - 230.dp
        // Bounds in the root are clipped to it: a field pushed off the screen has no height.
        for ((name, at) in listOf(
            "the field" to compose.onNode(hasSetTextAction()).getBoundsInRoot(),
            "Send" to compose.onNodeWithContentDescription("Send").getBoundsInRoot(),
        )) {
            assertTrue("$name is shown: ${at.top}..${at.bottom}", at.bottom > at.top)
            assertTrue("$name ends at ${at.bottom}, the keyboard starts at $keyboardTop", at.bottom <= keyboardTop)
        }
    }
}
