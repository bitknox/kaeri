// The room on Android TV. The full picture comes first, with the faces strip top right; Down opens
// the people rail beside a 640 × 360 video, with the line, the faces, the chat read-only and
// "Write from your phone". Up reaches Carry on once the wait reaches 20 s; focus never moves on
// its own. Back closes the rail, then asks "Leave the room?" with Leave and Keep watching.

package app.kaeri.tv.player.room

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.clickable
import androidx.compose.ui.layout.SubcomposeLayout
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Text
import app.kaeri.design.FaceRing
import app.kaeri.design.KeptFade
import app.kaeri.design.MoreFace
import app.kaeri.design.NameFade
import app.kaeri.design.Motion
import app.kaeri.design.ObiSilk
import app.kaeri.design.RoomFace
import app.kaeri.design.ShowTitle
import app.kaeri.design.SwapFade
import app.kaeri.design.rememberAnimationsRemoved
import app.kaeri.design.rememberRoomNow
import app.kaeri.design.tabular
import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.RoomChatBody
import app.kaeri.engine.model.RoomCommand
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomView
import app.kaeri.store.room.Ring
import app.kaeri.store.room.RoomCopy
import app.kaeri.store.room.RoomLine
import app.kaeri.store.room.RoomModel
import app.kaeri.store.room.RoomWords
import app.kaeri.tv.ui.AmberButton
import app.kaeri.tv.ui.LocalAppStore
import app.kaeri.tv.ui.TonalButton
import app.kaeri.tv.ui.TvIcons
import app.kaeri.tv.ui.panelFocus

private fun Ring.face(): FaceRing = when (this) {
    Ring.Water -> FaceRing.Water
    Ring.Haze -> FaceRing.Haze
    Ring.Arc -> FaceRing.Arc
    Ring.None -> FaceRing.None
}

@Composable
private fun TvFace(view: RoomView, member: RoomMember, now: Long, disc: Dp, ground: Color) {
    val look = RoomWords.look(view, member, now)
    RoomFace(app.kaeri.store.room.RoomNames.initial(member.name), disc, look.ring.face(), arc = look.arc, dim = look.dim, badge = look.badge, error = look.error, ground = ground)
}

/** What the TV room shows. */
enum class TvRoomMode { Full, Rail, Leave }

/**
 * Where the TV room is, held by the player so its keys reach it: the player's root keeps focus
 * while the controls are hidden, so Down, Up and Back come to [down], [up] and [back] from there.
 */
@Stable
class TvRoomState(start: TvRoomMode = TvRoomMode.Full) {
    var mode by mutableStateOf(start)

    /** What shows under the Leave dialog, and what Back from it returns to. */
    var under by mutableStateOf(if (start == TvRoomMode.Rail) TvRoomMode.Rail else TvRoomMode.Full)
    val carryFocus = FocusRequester()

    /** Your own row on the rail: Down reaches it, and OK there changes your name. */
    val ownFocus = FocusRequester()

    /** Whether Carry on shows now, so Up reaches it. */
    var carry by mutableStateOf(false)

    /** Whether focus is on the room's own buttons: the player leaves it there. */
    var holdsFocus by mutableStateOf(false)

    val rail: Boolean get() = (if (mode == TvRoomMode.Leave) under else mode) == TvRoomMode.Rail

    /** Down on the full picture opens the people rail; on the rail it reaches your own row. */
    fun down(): Boolean {
        if (mode == TvRoomMode.Rail) return runCatching { ownFocus.requestFocus() }.isSuccess
        if (mode != TvRoomMode.Full) return false
        mode = TvRoomMode.Rail
        under = TvRoomMode.Rail
        return true
    }

    /** Back to the full picture, as OK on the rail does to bring the controls up. */
    fun full() {
        mode = TvRoomMode.Full
        under = TvRoomMode.Full
    }

    /** Up reaches Carry on when there is one. */
    fun up(): Boolean = carry && runCatching { carryFocus.requestFocus() }.isSuccess

    /** Back: the rail goes back to the picture, the picture asks to leave, the dialog goes. */
    fun back() {
        when (mode) {
            TvRoomMode.Rail -> { mode = TvRoomMode.Full; under = TvRoomMode.Full }
            TvRoomMode.Full -> { under = TvRoomMode.Full; mode = TvRoomMode.Leave }
            TvRoomMode.Leave -> mode = under
        }
    }
}

/**
 * The TV room around the player's picture. [state] says where it is; the player sends it Down,
 * Up and Back. [video] draws the picture into the box it is given, which moves between the full
 * screen and the rail, so it is drawn once.
 *
 * The player draws its picture through here in a room and out of one: with no room only the box
 * shows, at the full screen. The picture's view then keeps one place in the window as a room comes
 * and goes. Taken out of the window, a SurfaceView loses its surface and mpv's picture goes black
 * until a new one comes.
 *
 * [episodeLine] is "Episode 9 · The Last Lamplighter"; [episodeLabel] the episode alone, for the
 * rail at large text.
 */
@Composable
fun TvRoom(
    room: RoomModel,
    positionS: Double,
    episodeLine: String,
    episodeLabel: String = episodeLine,
    durationS: Double,
    video: @Composable (Modifier) -> Unit,
    modifier: Modifier = Modifier,
    start: TvRoomMode = TvRoomMode.Full,
    state: TvRoomState = remember(start) { TvRoomState(start) },
    focusCarry: Boolean = false,
    forceStrip: Boolean = false,
    stripTop: Dp = 27.dp,
    onLeft: () -> Unit = {},
) {
    val view by room.view.collectAsStateWithLifecycle()
    val members by room.members.collectAsStateWithLifecycle()
    val offer by room.offer.collectAsStateWithLifecycle()
    val name by room.name.collectAsStateWithLifecycle()
    LaunchedEffect(room) { if (room.name.value == null) room.loadName() }
    var naming by remember { mutableStateOf(false) }
    val now = rememberRoomNow()
    val c = tvRoomCopy()
    val v = view
    val carry = v?.let { RoomWords.carryLabel(c, it, now) }
    val carryFocus = state.carryFocus
    SideEffect { state.carry = carry != null }
    LaunchedEffect(focusCarry, carry != null) { if (focusCarry && carry != null) runCatching { carryFocus.requestFocus() } }
    val mode = state.mode
    // As on the phone, the strip shows for 8 s after anyone's state changes; and while this device
    // is paused with the room, since the controls stay down then.
    val change = members.map { it.id to it.state } to v?.waiting.orEmpty().map { it.id }
    var recent by remember { mutableStateOf(false) }
    LaunchedEffect(change) {
        recent = true
        kotlinx.coroutines.delay(RoomWords.STRIP_AFTER_CHANGE_MS)
        recent = false
    }
    val paused = members.any { it.you && it.state == MemberState.PAUSED }

    BoxWithConstraints(modifier.fillMaxSize().background(ObiSilk.Ground).onFocusChanged { state.holdsFocus = it.hasFocus }) {
        // One video box, drawn once, that moves between the full screen and the rail's 640 x 360,
        // so the picture's surface lives on; the rail's words crossfade around it.
        val removed = rememberAnimationsRemoved()
        val rail = v != null && state.rail
        // Still a crossfade with Remove animations, at full speed: the rail's words and the picture both drawn.
        val railAlpha = app.kaeri.design.animateKeptAlpha(rail)
        if (v != null && (rail || railAlpha > 0f)) {
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = railAlpha }) {
                TvRail(v, members, now, positionS, durationS, episodeLine, episodeLabel, carry, carryFocus, state.ownFocus, onYou = { if (name != null) naming = true }) { room.send(RoomCommand.CarryOn) }
            }
        }
        @Composable
        fun moving(target: Dp, label: String): Dp =
            if (removed) target else animateDpAsState(target, Motion.standard(), label = label).value
        val x = moving(if (rail) 48.dp else 0.dp, "tv-video-x") // i18n-skip
        val y = moving(if (rail) 27.dp else 0.dp, "tv-video-y") // i18n-skip
        val w = moving(if (rail) 640.dp else maxWidth, "tv-video-w") // i18n-skip
        val h = moving(if (rail) 360.dp else maxHeight, "tv-video-h") // i18n-skip
        val corner = moving(if (rail) 12.dp else 0.dp, "tv-video-corner") // i18n-skip
        Box(Modifier.offset(x, y).size(w, h).clip(RoundedCornerShape(corner)).background(Color.Black)) {
            video(Modifier.fillMaxSize())
            // Before play the room waits on this screen: Play for everyone shows on the full picture too,
            // focused, so OK starts the room rather than this player alone.
            if (v != null && v.beforePlay) {
                TvBeforePlay(RoomWords.show(v), episodeLine, started = v.startsAtMs != null || v.waiting.isNotEmpty()) { room.send(RoomCommand.Play(true)) }
            }
        }
        val top = moving(stripTop, "tv-strip-top") // i18n-skip
        if (v != null && !rail) {
            val o = offer
            val wanted = forceStrip || recent || paused || RoomWords.stripWanted(v, members) || o != null || carry != null
            KeptFade(if (wanted) v else null, Modifier.align(Alignment.TopEnd).padding(top = top, end = 48.dp)) { sv ->
                Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    TvStrip(sv, members, now, positionS, carry, carryFocus) { room.send(RoomCommand.CarryOn) }
                    if (o != null) TvOffer(o.by, o.names, RoomWords.clock(positionS), { room.send(RoomCommand.AnswerMove(o.id, true)) }, { room.send(RoomCommand.AnswerMove(o.id, false)) })
                }
            }
        }
        if (v != null && mode == TvRoomMode.Leave) {
            TvLeaveDialog(onLeave = { room.send(RoomCommand.Leave); onLeft() }, onKeep = { state.mode = state.under })
        }
    }
    val n = name
    if (naming && n != null) {
        app.kaeri.tv.ui.TvNameEntry(
            n,
            onSave = { room.rename(it); naming = false; runCatching { state.ownFocus.requestFocus() } },
            onCancel = { naming = false; runCatching { state.ownFocus.requestFocus() } },
        )
    }
}

/** The strip on the full picture: faces at 32, the line's title, and Carry on (focusable) at 20 s. */
@Composable
fun TvStrip(view: RoomView, members: List<RoomMember>, now: Long, positionS: Double, carry: String?, carryFocus: FocusRequester, onCarry: () -> Unit) {
    val c = tvRoomCopy()
    val (shown, hidden) = RoomWords.capped(members.filter { it.state != MemberState.LEFT })
    val line = RoomWords.line(c, view, members, now, positionS)
    val waiting = RoomWords.shownWaits(view, now).isNotEmpty() && carry == null
    val disc = 32.dp
    // Said when the words change, not each second a face's or the line's seconds tick.
    val words = (shown.map { c.spoken(it.name, RoomWords.word(c, view, it, now)) } + line.title).joinToString(". ") // i18n-skip
    val spoken = remember(RoomWords.numberless(words) + line.key) { words }
    Row(
        Modifier.shadow(18.dp, CircleShape).height(disc + 16.dp).clip(CircleShape).background(ObiSilk.Raised)
            .border(1.dp, ObiSilk.Silk.copy(alpha = 0.10f), CircleShape).padding(horizontal = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(Modifier.clearAndSetSemantics { contentDescription = spoken; liveRegion = LiveRegionMode.Polite }, horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            for (m in shown) TvFace(view, m, now, disc, ObiSilk.Raised)
            if (hidden.isNotEmpty()) MoreFace(c.plus(hidden.size), disc)
            Text(
                buildAnnotatedString {
                    append(line.title)
                    if (waiting) withStyle(SpanStyle(color = ObiSilk.Haze, fontWeight = FontWeight.Normal)) { append(c.withSeconds(line.title, RoomWords.waitSeconds(view, now)).removePrefix(line.title)) }
                },
                style = TextStyle(fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = ObiSilk.Silk).tabular(),
                maxLines = 1,
                modifier = Modifier.padding(start = 4.dp, end = 6.dp),
            )
        }
        if (carry != null) {
            AmberButton(onClick = onCarry, modifier = Modifier.focusRequester(carryFocus).offset(x = 4.dp), icon = null, height = disc + 6.dp) {
                Text(carry, fontSize = 14.sp, fontWeight = FontWeight.Medium, maxLines = 1)
            }
        }
    }
}

/** Someone moved the room and ticked this TV: the words, Go along and Stay here. */
@Composable
private fun TvOffer(by: String, others: List<String>, at: String, onGo: () -> Unit, onStay: () -> Unit) {
    val c = tvRoomCopy()
    Column(
        Modifier.width(360.dp).clip(RoundedCornerShape(16.dp)).background(ObiSilk.Raised).border(1.dp, ObiSilk.Silk.copy(alpha = 0.10f), RoundedCornerShape(16.dp)).padding(16.dp),
    ) {
        Text(c.movedTheRoom(by), fontSize = 18.sp, fontWeight = FontWeight.Medium, color = ObiSilk.Silk)
        Text(c.goAlong(others, at), fontSize = 14.sp, lineHeight = 20.sp, color = ObiSilk.Haze, modifier = Modifier.padding(top = 4.dp))
        Row(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            AmberButton(onClick = onGo, icon = null, height = 44.dp) { Text(c.GO_ALONG, fontSize = 16.sp) }
            TonalButton(onClick = onStay, height = 44.dp) { Text(c.STAY_HERE, fontSize = 16.sp) }
        }
    }
}

/** The rail: the video at 640 × 360 with the show and its place under it, the room at the side. */
@Composable
private fun TvRail(
    view: RoomView,
    members: List<RoomMember>,
    now: Long,
    positionS: Double,
    durationS: Double,
    episodeLine: String,
    episodeLabel: String,
    carry: String?,
    carryFocus: FocusRequester,
    ownFocus: FocusRequester,
    onYou: () -> Unit,
    onCarry: () -> Unit,
) {
    val c = tvRoomCopy()
    val line = RoomWords.line(c, view, members, now, positionS)
    var ownFocused by remember { mutableStateOf(false) }
    // From 1.3 the text grows: long names wrap and state words are never cut. Where the D-pad hint
    // goes and how many lines the show takes follow the font scale (tvRailText).
    val fontScale = LocalDensity.current.fontScale
    val large = fontScale >= 1.3f
    val text = tvRailText(fontScale)
    Box(Modifier.fillMaxSize().padding(horizontal = 48.dp, vertical = 27.dp)) {
        Column(Modifier.width(640.dp)) {
            // The video's place: TvRoom draws the one picture over it.
            Spacer(Modifier.size(640.dp, 360.dp))
            Row(Modifier.padding(top = 12.dp).fillMaxWidth(), verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                // The show and its episode share all the clock leaves, the show taking what the episode
                // doesn't. A spacer weighted beside the show would take half of it, and cut the show.
                Row(Modifier.weight(1f), verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(RoomWords.show(view), style = ShowTitle.page.copy(lineHeight = 30.sp), color = ObiSilk.Silk, maxLines = text.showLines, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                    Text(text.episode(episodeLine, episodeLabel), fontSize = 16.sp, color = ObiSilk.Silk, maxLines = 1)
                }
                Text(RoomWords.clock(positionS) + " / " + RoomWords.clock(durationS), style = TextStyle(fontSize = 16.sp, color = ObiSilk.Haze).tabular()) // i18n-skip
            }
            Box(Modifier.padding(top = 10.dp).fillMaxWidth().height(6.dp).clip(CircleShape).background(ObiSilk.Silk.copy(alpha = 0.25f))) {
                Box(Modifier.fillMaxWidth(if (durationS > 0) (positionS / durationS).toFloat().coerceIn(0f, 1f) else 0f).height(6.dp).background(ObiSilk.Silk))
            }
            if (text.hintUnderProgress) Text(c.TV_HINT, fontSize = 14.sp, lineHeight = 20.sp, color = ObiSilk.Haze, modifier = Modifier.padding(top = 10.dp))
        }
        Column(Modifier.align(Alignment.TopEnd).width(200.dp).fillMaxHeight()) {
            TvLineBlock(line)
            if (carry != null) {
                AmberButton(onClick = onCarry, modifier = Modifier.padding(bottom = 14.dp).focusRequester(carryFocus), icon = null, height = 44.dp) {
                    Text(carry, fontSize = 15.sp, maxLines = 2)
                }
            }
            val (shown, hidden) = RoomWords.capped(members.filter { it.state != MemberState.LEFT })
            for (m in shown) {
                // The TV goes by its name as the others see it, the kind of device until one is set.
                val word = RoomWords.word(c, view, m, now)
                val focused = m.you && ownFocused
                val ink = if (focused) ObiSilk.Ground else ObiSilk.Silk
                val quiet = if (focused) ObiSilk.RaisedSelected else ObiSilk.Haze
                Row(
                    // 8 past the column each side, as the board's focused row is, its words still on the column.
                    Modifier.heightIn(min = 56.dp).requiredWidth(216.dp)
                        .clip(RoundedCornerShape(14.dp))
                        .then(
                            if (m.you) {
                                Modifier.focusRequester(ownFocus)
                                    .onFocusChanged { ownFocused = it.isFocused }
                                    .background(if (focused) ObiSilk.Silk else Color.Transparent)
                                    .clickable(interactionSource = null, indication = null, onClickLabel = c.NAME_OWN_HINT, onClick = onYou)
                            } else Modifier,
                        )
                        .padding(horizontal = 8.dp)
                        // Your own: "Android TV, you, Watching", a button that changes your name.
                        .clearAndSetSemantics {
                            contentDescription = if (m.you) c.spokenYou(m.name, word) else c.spoken(m.name, word)
                            if (m.you) {
                                role = Role.Button
                                onClick(c.NAME_OWN_HINT) { onYou(); true }
                            }
                        },
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    TvFace(view, m, now, 36.dp, if (focused) ObiSilk.Silk else ObiSilk.Ground)
                    Column {
                        // A new name crossfades in over the old one in place.
                        NameFade(m.name) { shownName ->
                            Text(
                                buildAnnotatedString {
                                    append(shownName)
                                    if (m.you) withStyle(SpanStyle(fontWeight = FontWeight.Normal, color = quiet)) { append(" " + c.YOU_MARKER) } // i18n-skip: a space
                                },
                                fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold, color = ink, maxLines = if (large) Int.MAX_VALUE else 1, overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Text(word, style = TextStyle(fontSize = 14.sp, lineHeight = 18.sp, color = quiet).tabular())
                    }
                }
            }
            if (hidden.isNotEmpty()) {
                Row(Modifier.heightIn(min = 56.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    MoreFace(c.plus(hidden.size), 36.dp)
                    Column {
                        Text(c.MORE, fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold, color = ObiSilk.Silk)
                        Text(RoomWords.moreWord(c, hidden), fontSize = 14.sp, lineHeight = 18.sp, color = ObiSilk.Haze)
                    }
                }
            }
            Box(Modifier.padding(vertical = 10.dp).fillMaxWidth().height(1.dp).background(ObiSilk.FaintRule))
            // On your own row the line says what OK does there; elsewhere, where to write. It shows
            // only whole: at large text with four rows there's no room for it, and it goes.
            val hideChat = LocalAppStore.current.room.hideChat.collectAsStateWithLifecycle().value
            TvRailFoot(
                Modifier.weight(1f).fillMaxWidth(),
                chat = { Box(Modifier.fillMaxSize(), contentAlignment = Alignment.BottomStart) { TvReadOnlyChat() } },
                line = if (ownFocused || !hideChat) {
                    { Text(if (ownFocused) c.NAME_TV_OK_HINT else c.WRITE_ON_PHONE, fontSize = 13.sp, lineHeight = 18.sp, color = ObiSilk.Haze, modifier = Modifier.padding(top = 8.dp)) }
                } else null,
            )
            if (!text.hintUnderProgress) Text(c.TV_HINT, fontSize = 13.sp, lineHeight = 18.sp, color = ObiSilk.Haze, modifier = Modifier.padding(top = 8.dp))
        }
    }
}

/**
 * The foot of the rail's column: the chat over the line under it. The line goes at the bottom when
 * all of it fits in what the column leaves, and the chat takes the rest. Where only part of it
 * fits, it isn't there at all, neither cut nor spoken, and the chat takes it all. A silent copy
 * of the line, never placed, measures it first.
 */
@Composable
internal fun TvRailFoot(modifier: Modifier, chat: @Composable () -> Unit, line: (@Composable () -> Unit)?) {
    SubcomposeLayout(modifier) { constraints ->
        val width = constraints.maxWidth
        val height = constraints.maxHeight
        val loose = Constraints(maxWidth = width)
        val fits = line != null &&
            subcompose(FootSlot.Probe) { Box(Modifier.clearAndSetSemantics {}) { line() } }.first().measure(loose).height <= height
        val shown = if (fits && line != null) subcompose(FootSlot.Line, line).first().measure(loose) else null
        val chatHeight = height - (shown?.height ?: 0)
        val placedChat = subcompose(FootSlot.Chat, chat).first().measure(Constraints.fixed(width, chatHeight))
        layout(width, height) {
            placedChat.place(0, 0)
            shown?.place(0, chatHeight)
        }
    }
}

private enum class FootSlot { Probe, Line, Chat }

/**
 * The TV rail's row under the video by font scale: how many lines the show takes, whether the D-pad
 * hint sits under the progress bar, and whether the episode line keeps the episode's name.
 */
internal data class TvRailText(val showLines: Int, val hintUnderProgress: Boolean, val episodeName: Boolean) {
    /** The episode as the row says it: [line] with its name, or [label] ("Episode 9") alone. */
    fun episode(line: String, label: String): String = if (episodeName) line else label
}

/**
 * The TV rail's row by font scale, measured on the 960×540 dp canvas (the content ends at 513 dp).
 * Up to 1.3 the show takes two lines and the hint sits under the progress bar, as on the board. At
 * 1.3 the show's two lines leave 28 dp under the bar, and the hint needs 36, so the hint goes to
 * the foot of the room's column. From 1.5 that column is full too (four people end at 491 dp at
 * 2.0), so the show takes one line, and the hint goes back under the bar (484 to 503 dp at 2.0).
 * On that one line the episode's name gives way to the show's title: the row says "Episode 9",
 * as the room's own line does, so the title keeps the width (at 1.7 a full episode line left
 * "St…"). A title too long for its line still ends in "…" there; OK brings up the player's
 * controls, which show it whole.
 */
internal fun tvRailText(fontScale: Float): TvRailText = when {
    fontScale >= 1.5f -> TvRailText(showLines = 1, hintUnderProgress = true, episodeName = false)
    fontScale >= 1.3f -> TvRailText(showLines = 2, hintUnderProgress = false, episodeName = true)
    else -> TvRailText(showLines = 2, hintUnderProgress = true, episodeName = true)
}

@Composable
private fun TvLineBlock(line: RoomLine) {
    // Said when its words change, not each second its clock or seconds tick.
    val words = line.title + ". " + line.detail // i18n-skip
    val spoken = remember(line.key) { words }
    Column(Modifier.padding(bottom = 14.dp).clearAndSetSemantics { contentDescription = spoken; liveRegion = LiveRegionMode.Polite }) {
        Text(line.title, fontSize = 20.sp, lineHeight = 26.sp, fontWeight = FontWeight.Medium, color = ObiSilk.Silk)
        Text(line.detail, style = TextStyle(fontSize = 14.sp, lineHeight = 20.sp, color = ObiSilk.Haze).tabular())
    }
}

/** The last few lines, read-only: the TV has no field; people write from a phone. */
@Composable
private fun TvReadOnlyChat() {
    val store = LocalAppStore.current
    val c = tvRoomCopy()
    val conversation by store.room.conversation.collectAsStateWithLifecycle()
    // Hide chat in rooms: only the room's own lines; what people said and reactions stay away.
    val context = androidx.compose.ui.platform.LocalContext.current
    LaunchedEffect(Unit) { store.room.loadHideChat(context) }
    val hideChat by store.room.hideChat.collectAsStateWithLifecycle()
    val lines = conversation?.lines.orEmpty().filter { !it.muted && (!hideChat || it.body is RoomChatBody.Room) }.takeLast(6)
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for (l in lines) {
            when (val b = l.body) {
                is RoomChatBody.Said -> Text(
                    buildAnnotatedString {
                        withStyle(SpanStyle(fontWeight = FontWeight.SemiBold, color = if (l.you) ObiSilk.Haze else ObiSilk.Silk)) { append(c.chatName(l) + "  ") } // i18n-skip: two spaces
                        append(b.text)
                    },
                    fontSize = 15.sp, lineHeight = 20.sp, color = ObiSilk.Silk,
                )
                else -> Text(c.chatSentence(l).orEmpty(), fontSize = 15.sp, lineHeight = 20.sp, color = ObiSilk.Haze)
            }
        }
    }
}

/**
 * Leave the room? Leave and Keep watching ([keep]); Back keeps watching. Focus stays in it, as in
 * a panel, so the D-pad never reaches what is behind.
 */
@Composable
fun TvLeaveDialog(onLeave: () -> Unit, onKeep: () -> Unit, keep: String? = null) {
    val c = tvRoomCopy()
    val first = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { first.requestFocus() } }
    Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.55f)), contentAlignment = Alignment.Center) {
        Column(Modifier.width(440.dp).clip(RoundedCornerShape(16.dp)).background(ObiSilk.RaisedHigh).panelFocus(c.LEAVE_TITLE).padding(28.dp)) {
            Text(c.LEAVE_TITLE, fontSize = 24.sp, lineHeight = 32.sp, fontWeight = FontWeight.Medium, color = ObiSilk.Silk)
            Text(c.LEAVE_BODY, fontSize = 16.sp, lineHeight = 22.sp, color = ObiSilk.Haze, modifier = Modifier.padding(top = 8.dp))
            Row(Modifier.padding(top = 24.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                TonalButton(onClick = onLeave, modifier = Modifier.focusRequester(first), height = 44.dp) { Text(c.LEAVE, fontSize = 16.sp) }
                TonalButton(onClick = onKeep, height = 44.dp) { Text(keep ?: c.KEEP_WATCHING, fontSize = 16.sp) }
            }
        }
    }
}

/**
 * Why the room dropped this TV, when it didn't leave or go along (a room a phone handed it that
 * could not be reached, was full or came from an older invite): said over whatever shows, with
 * Close, which Back also is.
 */
@Composable
fun TvRoomLeftAlert(why: app.kaeri.engine.model.RoomLeftWhy, onClose: () -> Unit) {
    val c = tvRoomCopy()
    val (title, body) = c.leftAlert(why) ?: return
    val first = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { first.requestFocus() } }
    androidx.activity.compose.BackHandler(onBack = onClose)
    Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.55f)), contentAlignment = Alignment.Center) {
        // The D-pad stays on Close while the alert shows; what is behind can't take focus.
        Column(Modifier.panelFocus(title).width(440.dp).clip(RoundedCornerShape(16.dp)).background(ObiSilk.RaisedHigh).padding(28.dp)) {
            Text(title, fontSize = 24.sp, lineHeight = 32.sp, fontWeight = FontWeight.Medium, color = ObiSilk.Silk)
            if (body.isNotBlank()) Text(body, fontSize = 16.sp, lineHeight = 22.sp, color = ObiSilk.Haze, modifier = Modifier.padding(top = 8.dp))
            Row(Modifier.padding(top = 24.dp)) {
                TonalButton(onClick = onClose, modifier = Modifier.focusRequester(first), height = 44.dp) { Text(c.CLOSE, fontSize = 16.sp) }
            }
        }
    }
}

/**
 * Before play, on the TV: the still at 640 × 360 under a fade, the show and episode, and Play for
 * everyone, focused; the rail beside it as in the room.
 */
@Composable
fun TvBeforePlay(title: String, episodeLine: String, started: Boolean, onPlay: () -> Unit) {
    val c = tvRoomCopy()
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color(0x4D0B0D18), Color(0xE60B0D18)))))
        Column(Modifier.align(Alignment.BottomStart).padding(start = 24.dp, bottom = 20.dp)) {
            Text(title, style = ShowTitle.page.copy(fontSize = 30.sp, lineHeight = 38.sp), color = ObiSilk.Silk)
            Text(episodeLine, fontSize = 16.sp, color = ObiSilk.Silk)
            TonalButton(
                onClick = onPlay,
                modifier = Modifier.padding(top = 14.dp).focusRequester(focus),
                icon = TvIcons.Play,
                enabled = !started,
                height = 44.dp,
            ) { Text(if (started) c.WAITING_FIRST_FRAMES else c.PLAY_FOR_EVERYONE, fontSize = 16.sp) }
        }
    }
}

/** The room's words for this screen's context. */
@Composable
internal fun tvRoomCopy(): RoomCopy {
    val context = LocalContext.current
    return remember(context) { RoomCopy(context) }
}
