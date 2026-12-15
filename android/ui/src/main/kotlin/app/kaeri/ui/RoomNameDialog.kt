// Your name in rooms, the phone's editor: one Material dialog for Settings, the room and the
// invite screen. The privacy line above an outlined field labelled Name, the counter from 20
// characters, and what an empty name means; Cancel and Save. TalkBack hears the title, the
// field (which says the privacy line and, while empty, what that means), then the buttons.

package app.kaeri.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.Alignment
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.Role
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.kaeri.design.NameFade
import app.kaeri.design.RoomGlyphs
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import app.kaeri.design.ObiSilk
import app.kaeri.design.tabular
import app.kaeri.store.room.RoomCopy
import app.kaeri.store.room.RoomName
import app.kaeri.store.room.RoomNames

/** The field's text after the engine's cleaning, the cursor kept where it was, or at the cut. */
internal fun cleaned(typed: TextFieldValue): TextFieldValue {
    val text = RoomNames.clean(typed.text)
    if (text == typed.text) return typed
    val end = typed.selection.end.coerceAtMost(text.length)
    return TextFieldValue(text, TextRange(end))
}

/**
 * The editor for [name]: it opens with the name chosen, or empty with the kind of device as the
 * placeholder. Save sends the field's text, an empty one included; the engine trims it. Once
 * something is typed a tap outside no longer closes it; Back is Cancel.
 */
@Composable
fun RoomNameDialog(name: RoomName, onSave: (String) -> Unit, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val c = remember(context) { RoomCopy(context) }
    val start = name.chosen.orEmpty()
    var typed by rememberSaveable(stateSaver = TextFieldValue.Saver) { mutableStateOf(TextFieldValue(start, TextRange(start.length))) }
    val changed = typed.text != start
    val count = RoomNames.count(typed.text)
    val full = count >= name.max
    // Set when a paste was cut to fit, said once by the counter's polite live region; the next edit clears it.
    var cut by remember { mutableStateOf(false) }
    val empty = typed.text.isEmpty()
    // What the field says after its label: who sees the name, then what an empty one means.
    val hint = if (empty) "${c.NAME_LINE} ${c.nameEmpty(name.device)}" else c.NAME_LINE // i18n-skip: two sentences
    val save = { onSave(typed.text) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    AlertDialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(dismissOnClickOutside = !changed),
        containerColor = ObiSilk.RaisedHigh,
        title = { Text(c.NAME_TITLE, color = ObiSilk.Silk) },
        text = {
            Column {
                // Heard from the field, not as a stop of its own.
                Text(c.NAME_LINE, color = ObiSilk.Haze, modifier = Modifier.clearAndSetSemantics {})
                OutlinedTextField(
                    value = typed,
                    onValueChange = {
                        val next = cleaned(it)
                        // A paste, not one more letter typed at the limit (the count said that).
                        cut = next.text != it.text && RoomNames.count(it.text) > name.max && RoomNames.count(it.text) - count > 1
                        typed = next
                    },
                    label = { Text(c.NAME_FIELD) },
                    placeholder = { Text(name.device, color = ObiSilk.Haze) },
                    singleLine = true,
                    supportingText = {
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            // The field says it; on screen it stays where it was.
                            Text(if (empty) c.nameEmpty(name.device) else "", Modifier.weight(1f).clearAndSetSemantics {}, color = ObiSilk.Haze)
                            // The counter from 20, as on every platform, so the empty line has the
                            // row; said once in words when the name is full, not at every letter.
                            if (count >= COUNTER_FROM) {
                                Text(
                                    c.nameCount(count, name.max),
                                    style = androidx.compose.material3.LocalTextStyle.current.tabular(),
                                    color = if (full) ObiSilk.Silk else ObiSilk.Haze,
                                    modifier = Modifier.clearAndSetSemantics {
                                        // A cut paste is always full: "Shortened to 24 characters." says both.
                                        contentDescription = when {
                                            cut -> c.nameCut(name.max)
                                            full -> c.nameCountSpoken(count, name.max)
                                            else -> ""
                                        }
                                        liveRegion = LiveRegionMode.Polite
                                    },
                                )
                            }
                        }
                    },
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Words, autoCorrectEnabled = false, imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { save() }),
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedBorderColor = ObiSilk.Amber,
                        focusedLabelColor = ObiSilk.Amber,
                        cursorColor = ObiSilk.Amber,
                        focusedTextColor = ObiSilk.Silk,
                        unfocusedTextColor = ObiSilk.Silk,
                    ),
                    modifier = Modifier.fillMaxWidth().padding(top = 20.dp).focusRequester(focus).semantics { stateDescription = hint },
                )
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(c.CANCEL, color = ObiSilk.Amber) } },
        confirmButton = { TextButton(onClick = save) { Text(c.NAME_SAVE, color = ObiSilk.Amber) } },
    )
}

/** The counter shows from this many characters, as on every other platform. */
internal const val COUNTER_FROM = 20

/**
 * Settings ▸ Playback ▸ Watch together's first row: Your name in rooms, then the name, or the
 * kind of device dimmed while none is set, then the privacy line, with a pen. It opens the same
 * dialog as the room. TalkBack hears it as one button, "Change your name", and while no name is
 * set it says what that means rather than the device word as if it were the name.
 */
@Composable
internal fun RoomNameRow(place: Place) {
    val context = LocalContext.current
    val c = remember(context) { RoomCopy(context) }
    val store = LocalAppStore.current
    val name by store.room.name.collectAsStateWithLifecycle()
    LaunchedEffect(Unit) { store.room.loadName() }
    var editing by rememberSaveable { mutableStateOf(false) }
    val shown = name
    RowFrame(
        place,
        onClick = if (shown != null) ({ editing = true }) else null,
        // The label goes first in the chain so it names the frame's own click.
        modifier = Modifier.semantics(mergeDescendants = true) {
            if (shown != null) {
                role = Role.Button
                onClick(label = c.NAME_OWN_HINT, action = null)
            }
        }.heightIn(min = 72.dp),
    ) { selected ->
        val secondary = if (selected) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurfaceVariant
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            val spoken = shown?.let { n ->
                listOf(c.NAME_TITLE + ",", n.chosen?.let { "$it." } ?: c.nameEmpty(n.device), c.NAME_LINE).joinToString(" ") // i18n-skip: sentences joined
            } ?: c.NAME_TITLE
            Column(Modifier.weight(1f).clearAndSetSemantics { contentDescription = spoken }) {
                Text(c.NAME_TITLE, style = MaterialTheme.typography.titleMedium, color = LocalContentColor.current)
                if (shown != null) {
                    NameFade(shown.chosen to shown.device) { (chosen, device) ->
                        Text(chosen ?: device, style = MaterialTheme.typography.bodyMedium, color = if (chosen != null) LocalContentColor.current else secondary)
                    }
                }
                Text(c.NAME_LINE, style = MaterialTheme.typography.bodyMedium, color = secondary)
            }
            Icon(RoomGlyphs.Pen, contentDescription = null, tint = secondary, modifier = Modifier.size(22.dp))
        }
    }
    if (editing && shown != null) {
        RoomNameDialog(shown, onSave = { store.room.rename(it); editing = false }, onDismiss = { editing = false })
    }
}
