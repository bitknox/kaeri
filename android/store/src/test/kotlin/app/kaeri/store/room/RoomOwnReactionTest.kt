// Your own reaction shows to you too, once a relay has it: a line of its own in your words.

package app.kaeri.store.room

import app.kaeri.engine.model.Reaction
import app.kaeri.engine.model.RoomChatBody
import app.kaeri.engine.model.RoomChatLine
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomOwnReactionTest {
    private val c = RoomCopy(RuntimeEnvironment.getApplication())

    private fun reacted(from: String, you: Boolean, reaction: Reaction, with: List<String> = emptyList(), clock: String? = null) =
        RoomChatLine(1u, from, you, RoomChatBody.Reacted(reaction, 724.0, with), false, clock)

    @Test
    fun yourOwnReactionIsYourLine() {
        assertEquals("You laughed at 12:04", c.chatSentence(reacted("Ada", you = true, Reaction.LAUGH)))
        assertEquals("You gasped at 12:04", c.chatSentence(reacted("Ada", you = true, Reaction.GASP)))
        assertEquals("You clapped at 12:04", c.chatSentence(reacted("Ada", you = true, Reaction.CLAP)))
        assertEquals("You cried at 12:04", c.chatSentence(reacted("Ada", you = true, Reaction.CRY)))
    }

    @Test
    fun someoneElsesReactionKeepsTheirNameAndWhoJoinedIt() {
        assertEquals("Mika and Ren laughed at 12:04", c.chatSentence(reacted("Mika", you = false, Reaction.LAUGH, listOf("Ren"))))
    }

    @Test
    fun theMomentIsTheEnginesClockNotTheSecondFormattedHere() {
        // The engine says the moment for every platform; formatted here, `at` (724 s) would say 12:04.
        assertEquals("You laughed at 12:05", c.chatSentence(reacted("Ada", you = true, Reaction.LAUGH, clock = "12:05")))
        assertEquals("Mika gasped at 1:02:05", c.chatSentence(reacted("Mika", you = false, Reaction.GASP, clock = "1:02:05")))
    }
}
