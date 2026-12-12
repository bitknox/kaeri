package app.kaeri.tv

import android.content.ComponentName
import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.performTextReplacement
import androidx.tv.material3.ModalNavigationDrawer
import app.kaeri.i18n.Strings
import app.kaeri.store.AppStore
import app.kaeri.store.room.RoomCopy
import app.kaeri.store.room.RoomName
import app.kaeri.tv.shell.Destination
import app.kaeri.tv.shell.Rail
import app.kaeri.tv.shell.RailFocus
import app.kaeri.tv.ui.LocalAppStore
import app.kaeri.tv.ui.TvNameEntry
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * What a screen reader gets from the TV's name entry (the name-a11y board) and the rail's Watch
 * together while a room is up (F111): a remote reaches only focusable things, so they say it all.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomNameTvSpokenTest {
    val compose = createAndroidComposeRule<ComponentActivity>()

    /** The app's manifest has no plain activity for the rule to start; it is declared first, as in TvShots. */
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

    private val c get() = RoomCopy(compose.activity)
    private val device = "Android TV" // i18n-skip: the fixtures' device word

    private fun entry(chosen: String? = null) {
        compose.setContent { TvNameEntry(RoomName(chosen, device), onSave = {}, onCancel = {}) }
        compose.waitForIdle()
    }

    @Test
    fun theEntrySaysItsTitleAndWhoSeesTheNameAsItOpens() {
        entry()
        compose.onNode(SemanticsMatcher.expectValue(SemanticsProperties.PaneTitle, "${c.NAME_TITLE}. ${c.NAME_LINE}")).assertExists() // i18n-skip
    }

    @Test
    fun anEmptyFieldSaysWhatEmptyMeans() {
        entry()
        val field = compose.onNode(hasSetTextAction()).fetchSemanticsNode().config
        assertEquals(listOf(c.NAME_FIELD), field[SemanticsProperties.ContentDescription])
        assertEquals(c.nameEmpty(device), field.getOrNull(SemanticsProperties.StateDescription))
    }

    @Test
    fun aNamedFieldSaysNoEmptyLine() {
        entry("Ada")
        assertNull(compose.onNode(hasSetTextAction()).fetchSemanticsNode().config.getOrNull(SemanticsProperties.StateDescription))
    }

    @Test
    fun aFullNameAndACutPasteAreSaidInWords() {
        entry()
        compose.onNode(hasSetTextAction()).performTextReplacement("Ada from the third floor") // i18n-skip: 24 characters
        compose.onNode(hasContentDescription(c.nameCountSpoken(24, 24)), useUnmergedTree = true).assertExists()
        compose.onNode(hasSetTextAction()).performTextReplacement("Ada from the third floor, flat 3") // i18n-skip: 32 characters
        compose.onNode(hasContentDescription(c.nameCut(24)), useUnmergedTree = true).assertExists()
    }

    private fun rail(current: Destination, inRoom: Boolean) {
        compose.setContent {
            // The rail's private-mode badge reads the store.
            CompositionLocalProvider(LocalAppStore provides AppStore(scope, clock = { 0L })) {
                ModalNavigationDrawer(drawerContent = { Rail(current = current, focus = RailFocus(), onSelect = {}, inRoom = inRoom) }) {}
            }
        }
        compose.waitForIdle()
    }

    private fun togetherState(): String? =
        compose.onNode(hasContentDescription(compose.activity.getString(app.kaeri.i18n.R.string.together_title)), useUnmergedTree = true)
            .fetchSemanticsNode().let { icon ->
                // The icon is labelled; the item it sits in carries the state.
                generateSequence(icon) { it.parent }.firstNotNullOfOrNull { it.config.getOrNull(SemanticsProperties.StateDescription) }
            }

    @Test
    fun watchTogetherSaysYourRoomWhileOneIsUp() {
        rail(Destination.Home, inRoom = true)
        assertEquals(Strings.roomPlaceYours(compose.activity), togetherState())
    }

    @Test
    fun noRoomNoState() {
        rail(Destination.Home, inRoom = false)
        assertNull(togetherState())
    }

    @Test
    fun onWatchTogetherItselfTheDotIsntNeeded() {
        rail(Destination.Together, inRoom = true)
        assertNull(togetherState())
    }
}
