// Sending from the keyboard puts the keyboard away, as the iPhone's Return does: the room is to
// watch, and a keyboard left up covered it until the player closed. The Send button keeps the
// field, for a few lines in a row.

package app.kaeri.player.ui.room

import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import app.kaeri.engine.model.RoomCommand
import app.kaeri.store.room.RoomModel
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomChatSendTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private fun bar(sent: MutableList<RoomCommand>) {
        val room = RoomModel { sent += it }
        compose.setContent {
            var reacting by remember { mutableStateOf(false) }
            RoomChatBar(room, reacting, { reacting = it })
        }
        compose.onNode(hasSetTextAction()).performClick()
        compose.onNode(hasSetTextAction()).performTextInput("everyone here?")
        compose.onNode(hasSetTextAction()).assertIsFocused()
    }

    @Test
    fun theKeyboardsSendSaysItAndPutsTheKeyboardAway() {
        val sent = mutableListOf<RoomCommand>()
        bar(sent)

        compose.onNode(hasSetTextAction()).performImeAction()
        compose.waitForIdle()

        assertEquals(listOf<RoomCommand>(RoomCommand.Say("everyone here?")), sent)
        compose.onNode(hasSetTextAction()).assertIsNotFocused()
    }

    @Test
    fun theSendButtonSaysItAndKeepsTheField() {
        val sent = mutableListOf<RoomCommand>()
        bar(sent)

        compose.onNodeWithContentDescription("Send").performClick()
        compose.waitForIdle()

        assertEquals(listOf<RoomCommand>(RoomCommand.Say("everyone here?")), sent)
        compose.onNode(hasSetTextAction()).assertIsFocused()
    }
}
