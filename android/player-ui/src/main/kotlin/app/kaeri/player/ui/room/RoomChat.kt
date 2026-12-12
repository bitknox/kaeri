// The room's chat on the phone: its lines under the faces and the field in the chat bar. The
// room's own words ("Ren paused at 12:04") sit among the typed lines in haze.

package app.kaeri.player.ui.room

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import app.kaeri.design.Motion
import app.kaeri.store.room.RoomWords
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.kaeri.design.ObiSilk
import app.kaeri.engine.model.RoomChatBody
import app.kaeri.engine.model.RoomCommand
import app.kaeri.store.room.RoomCopy
import app.kaeri.store.room.RoomModel
import app.kaeri.ui.SendButton
import app.kaeri.ui.saidText

/** The room's words for this screen's context. */
@Composable
fun roomCopy(): RoomCopy {
    val context = LocalContext.current
    return remember(context) { RoomCopy(context) }
}

/**
 * The conversation, newest at the foot, then "Couldn't send" with Try again when a line never
 * came back. Try again says the line again; a late echo clears the row by itself.
 * [roomOnly]: Hide chat in rooms is on, so only the room's own lines show. [seenAs] is the name
 * the others see; while none is chosen the room's one local line says it, with Set a name
 * ([onSetName]), where [RoomModel.seenAs] placed it.
 */
@Composable
fun RoomChatList(
    room: RoomModel,
    modifier: Modifier = Modifier,
    roomOnly: Boolean = false,
    held: Boolean = false,
    seenAs: String? = null,
    onSetName: () -> Unit = {},
) {
    val c = roomCopy()
    // Held while the room fades out after you left: its lines as they were.
    val conversation = app.kaeri.design.keptWhile(!held, room.conversation.collectAsStateWithLifecycle().value)
    val lines = conversation?.lines.orEmpty().filterNot { it.muted || (roomOnly && it.body !is RoomChatBody.Room) }
    val failed = conversation?.failed?.takeUnless { roomOnly }
    val hint = room.seenAs.collectAsStateWithLifecycle().value?.takeIf { seenAs != null }
    // The line sits after the line it was placed under, or first; a line hidden since goes by the last before it.
    val hintAt = hint?.let { h -> h.after?.let { after -> lines.indexOfLast { it.id <= after } + 1 } ?: 0 }
    val state = rememberLazyListState()
    val count = lines.size + (if (failed != null) 1 else 0) + (if (hint != null) 1 else 0)
    LaunchedEffect(count) { if (count > 0) state.scrollToItem(0) }
    val style = MaterialTheme.typography.bodyMedium
    // Laid out from the foot, newest first: when the keyboard shrinks the list it keeps its
    // newest lines, as a chat does (F72), and a short conversation sits at the bottom. So the
    // local line comes after the line it sits before.
    // Where older lines scroll on under its top edge, a short fade into the room's ground there, so
    // a line cut by the edge fades out rather than reading sliced (F72). Static: no motion of its own.
    val fade = RoomChatFade
    LazyColumn(
        modifier.drawWithContent {
            drawContent()
            if (state.canScrollForward) {
                val tall = fade.toPx().coerceAtMost(size.height)
                drawRect(Brush.verticalGradient(0f to ObiSilk.Ground, 1f to Color.Transparent, endY = tall), size = Size(size.width, tall))
            }
        },
        state = state,
        reverseLayout = true,
        verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.Bottom),
    ) {
        if (failed != null) item(key = "failed") { // i18n-skip: a key
            NotSentRow(room, failed, held, style)
        }
        if (hint != null && hintAt == lines.size) item(key = "seen-as") { SeenAsLine(seenAs.orEmpty(), hint.shows, onSetName) } // i18n-skip: a key
        for (index in lines.indices.reversed()) {
            val line = lines[index]
            item(key = line.id.toLong()) {
                val body = line.body
                // A name changing joins the chat with a fade, as the faces change.
                val renamed = RoomWords.isRename(line)
                val enter = if (renamed) Modifier.animateItem(fadeInSpec = Motion.fadeIn(), placementSpec = null, fadeOutSpec = null) else Modifier
                if (body is RoomChatBody.Said) {
                    Text(saidText(c.chatName(line), body.text, if (line.you) ObiSilk.Haze else Color.Unspecified), style = style, color = ObiSilk.Silk, modifier = enter)
                } else {
                    Text(c.chatSentence(line).orEmpty(), style = style, color = ObiSilk.Haze, modifier = enter)
                }
            }
            if (hint != null && index == hintAt) item(key = "seen-as") { SeenAsLine(seenAs.orEmpty(), hint.shows, onSetName) } // i18n-skip: a key
        }
    }
}

/** How tall the fade at the conversation's top edge is: under one line's height (F72). */
internal val RoomChatFade = 16.dp

/** "Couldn't send" and Try again, at the conversation's foot. */
@Composable
private fun NotSentRow(room: RoomModel, failed: String, held: Boolean, style: androidx.compose.ui.text.TextStyle) {
    val c = roomCopy()
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(c.NOT_SENT, style = style, color = ObiSilk.Haze)
        TextButton(onClick = { room.send(RoomCommand.Say(failed)) }, enabled = !held) {
            Text(c.TRY_AGAIN, color = ObiSilk.Amber)
        }
    }
}

/**
 * "Others in the room see you as Android phone." with Set a name as a tonal button. Only this
 * device shows it; it fades out, and the lines under it close up, once a name is set.
 */
@Composable
private fun SeenAsLine(name: String, shows: Boolean, onSetName: () -> Unit) {
    val c = roomCopy()
    AnimatedVisibility(
        visible = shows,
        enter = EnterTransition.None,
        exit = fadeOut(Motion.fadeOut()) + shrinkVertically(Motion.standard()),
    ) {
        // Set a name goes under the line, never beside it.
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            val words = c.seenAs(name)
            val at = words.indexOf(name)
            Text(
                buildAnnotatedString {
                    append(words)
                    if (at >= 0) addStyle(SpanStyle(color = ObiSilk.Silk), at, at + name.length)
                },
                style = MaterialTheme.typography.bodyMedium,
                color = ObiSilk.Haze,
            )
            FilledTonalButton(
                onClick = onSetName,
                modifier = Modifier.height(40.dp),
                shape = CircleShape,
                colors = ButtonDefaults.filledTonalButtonColors(containerColor = ObiSilk.RaisedSelected, contentColor = ObiSilk.Silk),
                contentPadding = PaddingValues(horizontal = 22.dp),
            ) { Text(c.SET_A_NAME, style = MaterialTheme.typography.labelLarge) }
        }
    }
}

/** Say something: the pill field on RaisedHigh and Send on RaisedSelected. */
@Composable
fun RoomChatField(room: RoomModel, modifier: Modifier = Modifier) {
    val c = roomCopy()
    val chat by room.chat.collectAsStateWithLifecycle()
    val conversation by room.conversation.collectAsStateWithLifecycle()
    val max = chat?.maxLength?.toInt() ?: 150
    var value by remember { mutableStateOf("") }
    val focus = androidx.compose.ui.platform.LocalFocusManager.current
    val failed = conversation?.failed
    // A line that was not sent comes back into an empty field. When it is sent after all (a late
    // echo, or Try again) the field lets it go, unless it was changed meanwhile: a Send would say
    // it twice.
    var lastFailed by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(failed) {
        val was = lastFailed
        lastFailed = failed
        if (failed != null && value.isBlank()) value = failed
        else if (failed == null && was != null && value == was) value = ""
    }
    val send = {
        val said = value.trim()
        if (said.isNotEmpty()) {
            room.send(RoomCommand.Say(said))
            value = ""
        }
    }
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier.weight(1f).height(48.dp).clip(CircleShape).background(ObiSilk.RaisedHigh).padding(horizontal = 20.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.weight(1f)) {
                if (value.isEmpty()) Text(c.SAY_SOMETHING, style = MaterialTheme.typography.bodyLarge, color = ObiSilk.Haze, maxLines = 1)
                BasicTextField(
                    value = value,
                    onValueChange = { if (it.length <= max && '\n' !in it) value = it },
                    modifier = Modifier.fillMaxWidth(),
                    singleLine = true,
                    textStyle = MaterialTheme.typography.bodyLarge.copy(color = ObiSilk.Silk),
                    cursorBrush = SolidColor(ObiSilk.Silk),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Send),
                    // The keyboard's Send says it and puts the keyboard away, as the iPhone's Return
                    // does: left up, it covered the room until the player closed. The Send button
                    // keeps the field, for a few lines in a row.
                    keyboardActions = KeyboardActions(onSend = { send(); focus.clearFocus() }),
                )
            }
        }
        SendButton(enabled = value.isNotBlank(), color = ObiSilk.RaisedSelected, onClick = send)
    }
}
