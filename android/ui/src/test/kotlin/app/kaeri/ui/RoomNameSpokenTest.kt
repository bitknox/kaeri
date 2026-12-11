// Your name in rooms, heard (the name-a11y board): the field says who sees the name and, while
// empty, what that means; the lines on screen aren't stops of their own; the counter shows from
// 20 and says the limit in words; a cut paste says it was shortened. The Settings row is one
// button that says what it opens.

package app.kaeri.ui

import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.RoomNameView
import app.kaeri.store.AppStore
import app.kaeri.store.room.RoomCopy
import app.kaeri.store.room.RoomName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomNameSpokenTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    @After
    fun tearDown() = scope.cancel()

    private val c get() = RoomCopy(compose.activity)
    private val device = "Android phone" // i18n-skip: the fixtures' device word

    private fun dialog(chosen: String? = null) {
        compose.setContent { RoomNameDialog(RoomName(chosen, device), onSave = {}, onDismiss = {}) }
        compose.waitForIdle()
    }

    private fun field(): SemanticsNodeInteraction = compose.onNode(hasSetTextAction())

    private fun SemanticsNodeInteraction.state(): String? =
        fetchSemanticsNode().config.getOrNull(SemanticsProperties.StateDescription)

    /** The counter's spoken words, found by what it shows. */
    private fun counterSays(count: Int): String =
        compose.onNode(androidx.compose.ui.test.hasContentDescription(c.nameCountSpoken(count, 24)).or(androidx.compose.ui.test.hasContentDescription(c.nameCut(24))), useUnmergedTree = true)
            .fetchSemanticsNode().config[SemanticsProperties.ContentDescription].joinToString()

    @Test
    fun anEmptyFieldSaysWhoSeesTheNameThenWhatEmptyMeans() {
        dialog()
        assertEquals("${c.NAME_LINE} ${c.nameEmpty(device)}", field().state()) // i18n-skip
        // Said from the field only: neither line is a stop of its own.
        compose.onAllNodesWithText(c.NAME_LINE).assertCountEquals(0)
        compose.onAllNodesWithText(c.nameEmpty(device)).assertCountEquals(0)
    }

    @Test
    fun aNamedFieldSaysOnlyWhoSeesIt() {
        dialog("Ada")
        assertEquals(c.NAME_LINE, field().state())
    }

    /** The counter speaks only through its own words, so it is found by its polite live region. */
    private fun counters() = compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.LiveRegion), useUnmergedTree = true)

    @Test
    fun theCounterShowsFromTwentyCharacters() {
        dialog()
        counters().assertCountEquals(0)
        field().performTextReplacement("Ada from the third ") // i18n-skip: 19 characters
        counters().assertCountEquals(0)
        field().performTextReplacement("Ada from the third f") // i18n-skip: 20 characters
        counters().assertCountEquals(1)
    }

    @Test
    fun aFullNameIsSaidInWords() {
        dialog()
        field().performTextReplacement("Ada from the third floor") // i18n-skip: 24 characters
        assertEquals(c.nameCountSpoken(24, 24), counterSays(24))
    }

    @Test
    fun aCutPasteSaysItWasShortened() {
        dialog()
        field().performTextReplacement("Ada from the third floor, flat 3") // i18n-skip: 32 characters
        assertEquals(c.nameCut(24), counterSays(24))
    }

    @Test
    fun oneMoreLetterAtTheLimitIsNotAPaste() {
        dialog()
        field().performTextReplacement("Ada from the third floor") // i18n-skip: 24 characters
        field().performTextInput("x")
        assertEquals(c.nameCountSpoken(24, 24), counterSays(24))
    }

    private fun row(chosen: String?) {
        val store = AppStore(scope, clock = { 0L })
        store.apply(listOf(Event.RoomName(RoomNameView(chosen = chosen, device = device, max = 24u))))
        compose.setContent {
            CompositionLocalProvider(LocalAppStore provides store) { RoomNameRow(Place.Only) }
        }
        compose.waitForIdle()
    }

    private fun SemanticsNodeInteraction.said(): String =
        fetchSemanticsNode().config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString() ?: ""

    @Test
    fun theUnnamedRowSaysWhatEmptyMeansAndWhatItOpens() {
        row(null)
        val node = compose.onNode(hasClickAction())
        assertEquals("${c.NAME_TITLE}, ${c.nameEmpty(device)} ${c.NAME_LINE}", node.said()) // i18n-skip
        assertEquals(c.NAME_OWN_HINT, node.fetchSemanticsNode().config[SemanticsActions.OnClick].label)
        assertEquals(androidx.compose.ui.semantics.Role.Button, node.fetchSemanticsNode().config.getOrNull(SemanticsProperties.Role))
    }

    @Test
    fun theNamedRowSaysTheName() {
        row("Ada")
        assertEquals("${c.NAME_TITLE}, Ada. ${c.NAME_LINE}", compose.onNode(hasClickAction()).said()) // i18n-skip
    }
}
