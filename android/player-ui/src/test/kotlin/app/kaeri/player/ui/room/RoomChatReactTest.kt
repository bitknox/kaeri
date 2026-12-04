// Reacting from the chat bar never brings the keyboard back (F65): Back hides the keyboard but
// leaves the field focused, and a focused field shows the keyboard again as soon as the reaction
// menu gives the window back. So React lets go of the field first.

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
import app.kaeri.engine.model.Reaction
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
class RoomChatReactTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun aReactionLeavesTheChatFieldUnfocusedSoTheKeyboardStaysDown() {
        val sent = mutableListOf<RoomCommand>()
        val room = RoomModel { sent += it }
        compose.setContent {
            var reacting by remember { mutableStateOf(false) }
            RoomChatBar(room, reacting, { reacting = it })
        }
        // The field was typed in; Back hid the keyboard, which leaves it focused.
        compose.onNode(hasSetTextAction()).performClick()
        compose.onNode(hasSetTextAction()).assertIsFocused()

        compose.onNodeWithContentDescription("React").performClick()
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Laugh").performClick()
        compose.waitForIdle()

        assertEquals(listOf<RoomCommand>(RoomCommand.React(Reaction.LAUGH)), sent)
        compose.onNode(hasSetTextAction()).assertIsNotFocused()
    }
}
