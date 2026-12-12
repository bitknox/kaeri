// Your name in rooms on the TV: a full-screen entry over whatever opened it (Settings ▸ Playback,
// or your own row on the room's rail). The title, the privacy line, the field with its count,
// and the TV's own keyboard under it: focus starts in the field, so the keyboard comes up; its
// action key saves and Back cancels. A remote reaches only the field, so the entry says its title
// and the privacy line as it opens, and the field says what an empty name means.

package app.kaeri.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.tv.material3.Text
import app.kaeri.design.ObiSilk
import app.kaeri.design.tabular
import app.kaeri.store.room.RoomCopy
import app.kaeri.store.room.RoomName
import app.kaeri.store.room.RoomNames

/**
 * The entry for [name], over the whole screen. Save (the keyboard's action key) sends the
 * field's text, empty included; the engine trims it. Back cancels.
 */
@Composable
fun TvNameEntry(name: RoomName, onSave: (String) -> Unit, onCancel: () -> Unit) {
    val context = LocalContext.current
    val c = remember(context) { RoomCopy(context) }
    val start = name.chosen.orEmpty()
    var typed by rememberSaveable(stateSaver = TextFieldValue.Saver) { mutableStateOf(TextFieldValue(start, TextRange(start.length))) }
    val count = RoomNames.count(typed.text)
    val full = count >= name.max
    // A paste cut to fit, said once by the counter; the next edit clears it.
    var cut by remember { mutableStateOf(false) }
    val field = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { field.requestFocus() } }
    Dialog(onDismissRequest = onCancel, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Box(Modifier.fillMaxSize().background(ObiSilk.Ground).semantics { paneTitle = "${c.NAME_TITLE}. ${c.NAME_LINE}" }) { // i18n-skip: two sentences
            Column(Modifier.fillMaxWidth().padding(horizontal = 48.dp, vertical = 27.dp)) {
                Text(c.NAME_TITLE, fontSize = 28.sp, lineHeight = 36.sp, fontWeight = FontWeight.Medium, color = ObiSilk.Silk, modifier = Modifier.semantics { heading() })
                Text(c.NAME_LINE, fontSize = 16.sp, lineHeight = 22.sp, color = ObiSilk.Haze, modifier = Modifier.padding(top = 6.dp))
                Row(
                    Modifier.padding(top = 18.dp).fillMaxWidth().height(52.dp)
                        .background(ObiSilk.Raised, RoundedCornerShape(12.dp))
                        .border(2.dp, ObiSilk.Silk, RoundedCornerShape(12.dp))
                        .padding(horizontal = 18.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                        // The field says what empty means; the device word alone would sound like the name.
                        if (typed.text.isEmpty()) Text(name.device, fontSize = 20.sp, color = ObiSilk.Haze, maxLines = 1, modifier = Modifier.clearAndSetSemantics {})
                        BasicTextField(
                            value = typed,
                            onValueChange = {
                                val text = RoomNames.clean(it.text)
                                cut = text != it.text && RoomNames.count(it.text) > name.max && RoomNames.count(it.text) - count > 1
                                typed = if (text == it.text) it else TextFieldValue(text, TextRange(it.selection.end.coerceAtMost(text.length)))
                            },
                            singleLine = true,
                            textStyle = TextStyle(fontSize = 20.sp, color = ObiSilk.Silk),
                            cursorBrush = SolidColor(ObiSilk.Silk),
                            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Words, autoCorrectEnabled = false, imeAction = ImeAction.Done),
                            keyboardActions = KeyboardActions(onDone = { onSave(typed.text) }),
                            modifier = Modifier.fillMaxWidth().focusRequester(field).semantics {
                                // Labelled Name; the entry said the privacy line as it opened.
                                contentDescription = c.NAME_FIELD
                                if (typed.text.isEmpty()) stateDescription = c.nameEmpty(name.device)
                            },
                        )
                    }
                    Text(
                        c.nameCount(count, name.max),
                        style = TextStyle(fontSize = 15.sp, color = if (full) ObiSilk.Silk else ObiSilk.Haze).tabular(),
                        modifier = Modifier.clearAndSetSemantics {
                            // Said once in words when full; a cut paste says it was shortened.
                            contentDescription = when {
                                cut -> c.nameCut(name.max)
                                full -> c.nameCountSpoken(count, name.max)
                                else -> ""
                            }
                            liveRegion = LiveRegionMode.Polite
                        },
                    )
                }
                if (typed.text.isEmpty()) {
                    Text(c.nameEmpty(name.device), fontSize = 14.sp, color = ObiSilk.Haze, modifier = Modifier.padding(top = 8.dp).clearAndSetSemantics {})
                }
            }
        }
    }
}
