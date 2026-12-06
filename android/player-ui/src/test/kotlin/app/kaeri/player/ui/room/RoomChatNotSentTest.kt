// A line no relay echoed: the conversation says "Couldn't send" with Try again, which says it
// again, and the field that took the line back lets it go once the line is sent after all.

package app.kaeri.player.ui.room

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.height
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.dp
import app.kaeri.engine.model.RoomChatBody
import app.kaeri.engine.model.RoomChatLine
import app.kaeri.engine.model.RoomCommand
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomConversation
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomView
import app.kaeri.store.room.RoomModel
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomChatNotSentTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val view = RoomView(
        roomId = "room-1",
        name = "Mika's room",
        episode = RoomEpisode(900001u, "9"),
        position = 12.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.room-1",
    )

    private val sent = mutableListOf<RoomCommand>()
    private val line = "Wait for the bridge scene"

    private fun said(text: String) = RoomChatLine(1u, "Ada", true, RoomChatBody.Said(text), false)

    private fun shown(room: RoomModel, lines: List<RoomChatLine>, failed: String?) =
        compose.runOnUiThread { room.show(view, conversation = RoomConversation(lines = lines, marks = emptyList(), failed = failed)) }

    private fun field(): String =
        compose.onNode(hasSetTextAction()).fetchSemanticsNode().config[SemanticsProperties.EditableText].text

    private fun chat(room: RoomModel) = compose.setContent {
        Column {
            RoomChatList(room, Modifier.height(240.dp))
            RoomChatField(room)
        }
    }

    @Test
    fun aLineNotSentSaysSoAndTryAgainSaysItAgain() {
        val room = RoomModel { sent += it }
        shown(room, emptyList(), failed = line)
        chat(room)
        compose.onNodeWithText("Couldn't send").assertExists()

        compose.onNodeWithText("Try again").performClick()
        compose.waitForIdle()
        assertEquals(listOf<RoomCommand>(RoomCommand.Say(line)), sent)
    }

    @Test
    fun aLateEchoTakesTheLineOutOfTheFieldSoSendCannotSayItTwice() {
        val room = RoomModel { sent += it }
        shown(room, emptyList(), failed = line)
        chat(room)
        compose.waitForIdle()
        assertEquals("the line comes back into the empty field", line, field())

        // A relay echoes it after all: the line shows and the failure clears.
        shown(room, listOf(said(line)), failed = null)
        compose.waitForIdle()
        compose.onNodeWithText("Couldn't send").assertDoesNotExist()
        assertEquals("the field lets the sent line go", "", field())
    }

    @Test
    fun aFieldChangedSinceKeepsWhatWasTyped() {
        val room = RoomModel { sent += it }
        shown(room, emptyList(), failed = line)
        chat(room)
        compose.waitForIdle()
        compose.onNode(hasSetTextAction()).performTextReplacement("Something else")
        shown(room, listOf(said(line)), failed = null)
        compose.waitForIdle()
        assertEquals("Something else", field())
    }
}
