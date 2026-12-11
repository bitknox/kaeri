// Share sends the room's latest link (F107): the engine rebuilds the invite once the title lands,
// so a sheet opened before then must not send the first one.

package app.kaeri.player.ui.room

import android.content.Intent
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomView
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomInviteLinkTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private fun view(link: String) = RoomView(roomId = "room-a", name = "Ada", connection = RoomConnection.Connected, link = link, positionAtMs = 0)

    @Test
    fun shareSendsTheLinkTheRoomHasNowNotTheOneTheSheetOpenedWith() {
        val shown = mutableStateOf(view("https://kaeri.app/room#v=3&k=first"))
        compose.setContent { Column { InviteContent(shown.value, onCopy = {}, onNew = {}) } }
        compose.runOnIdle { shown.value = view("https://kaeri.app/room#v=3&k=titled") }
        compose.waitForIdle()

        compose.onNodeWithText(app.kaeri.i18n.Strings.roomShare(compose.activity)).performClick()

        val chooser = shadowOf(compose.activity).nextStartedActivity
        @Suppress("DEPRECATION")
        val send = chooser.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!!
        assertEquals("https://kaeri.app/room#v=3&k=titled", send.getStringExtra(Intent.EXTRA_TEXT))
    }
}
