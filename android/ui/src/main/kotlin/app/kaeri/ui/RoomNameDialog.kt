// Your name in rooms, the phone's editor: one Material dialog for Settings, the room and the
// invite screen. The privacy line above an outlined field labelled Name, Material's counter
// always, and what an empty name means; Cancel and Save.

package app.kaeri.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.Alignment
import androidx.compose.ui.semantics.semantics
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
                Text(c.NAME_LINE, color = ObiSilk.Haze)
                OutlinedTextField(
                    value = typed,
                    onValueChange = { typed = cleaned(it) },
                    label = { Text(c.NAME_FIELD) },
                    placeholder = { Text(name.device, color = ObiSilk.Haze) },
                    singleLine = true,
                    supportingText = {
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Text(if (typed.text.isEmpty()) c.nameEmpty(name.device) else "", Modifier.weight(1f), color = ObiSilk.Haze)
                            // The count is read out once the name is full, not at every letter.
                            val counter = c.nameCount(count, name.max)
                            Text(
                                counter,
                                style = androidx.compose.material3.LocalTextStyle.current.tabular(),
                                color = if (full) ObiSilk.Silk else ObiSilk.Haze,
                                modifier = Modifier.clearAndSetSemantics {
                                    contentDescription = if (full) counter else ""
                                    liveRegion = LiveRegionMode.Polite
                                },
                            )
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
                    modifier = Modifier.fillMaxWidth().padding(top = 20.dp).focusRequester(focus),
                )
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(c.CANCEL, color = ObiSilk.Amber) } },
        confirmButton = { TextButton(onClick = save) { Text(c.NAME_SAVE, color = ObiSilk.Amber) } },
    )
}

/**
 * Settings ▸ Playback ▸ Watch together's first row: Your name in rooms, then the name, or the
 * kind of device dimmed while none is set, then the privacy line, with a pen. It opens the same
 * dialog as the room.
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
        modifier = Modifier.heightIn(min = 72.dp).semantics(mergeDescendants = true) {},
    ) { selected ->
        val secondary = if (selected) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurfaceVariant
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Column(Modifier.weight(1f)) {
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
