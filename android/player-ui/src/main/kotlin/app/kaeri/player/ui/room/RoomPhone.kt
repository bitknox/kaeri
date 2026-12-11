// The room on an Android phone, upright: the video on top at 232 dp, then the room's header, its
// line, Carry on when the wait reaches 20 s, the faces, and the chat with its bar. Material 3's
// own controls on solid Raised surfaces; Android draws no glass. Sideways is the full picture with
// the faces strip at the top centre (RoomStrip).

package app.kaeri.player.ui.room

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import app.kaeri.design.NameFade
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.material3.TextButton
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.rememberTextMeasurer
import app.kaeri.i18n.Strings
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imeAnimationTarget
import androidx.compose.foundation.layout.imeAnimationSource
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.collectLatest
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.runtime.withFrameMillis
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.kaeri.design.FaceRing
import app.kaeri.design.MoreFace
import app.kaeri.design.ObiSilk
import app.kaeri.design.RoomFace
import app.kaeri.design.RoomGlyphs
import app.kaeri.design.ShowTitle
import app.kaeri.design.SwapFade
import app.kaeri.design.rememberAnimationsRemoved
import app.kaeri.design.rememberRoomNow
import app.kaeri.design.tabular
import kotlin.math.roundToInt
import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.RoomCommand
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomView
import app.kaeri.store.room.Ring
import app.kaeri.store.room.RoomLine
import app.kaeri.store.room.RoomInvited
import app.kaeri.store.room.RoomModel
import app.kaeri.store.room.RoomWords
import app.kaeri.ui.REACTIONS
import app.kaeri.ui.reactionGlyph
import app.kaeri.ui.reactionLabel

/**
 * The least the conversation keeps while the keyboard is up: three lines of its text, their two
 * gaps and its padding, about 96 dp at the usual font size. A line is measured as its row draws
 * it, not taken from the style's line height: a row can stand taller than that (the fonts' own
 * ascent and descent), and then three line heights held two whole lines and a cut one. The text
 * follows the reader's font size, so the floor does too. With the keyboard down there is none:
 * nothing moves (F72).
 */
internal fun roomChatFloor(line: Dp): Dp = if (line > 0.dp) line * 3 + 8.dp * 2 + 10.dp * 2 else 0.dp

/**
 * The least the conversation keeps while the keyboard is up even under the header: its newest
 * line and its padding. Less than that, the header goes rather than the line (F66, F101).
 */
internal fun roomChatLeast(line: Dp): Dp = if (line > 0.dp) line + 10.dp * 2 else 0.dp

/** One line of the conversation as its row draws it, while the keyboard is up; 0 dp with it down. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun roomChatLine(): Dp {
    if (!WindowInsets.isImeVisible) return 0.dp
    val style = MaterialTheme.typography.bodyMedium
    val density = LocalDensity.current
    val measurer = rememberTextMeasurer(cacheSize = 1)
    return remember(style, density, measurer) { with(density) { measurer.measure("Ag", style).size.height.toDp() } }
}

/**
 * [header], then [top] at its own height and [chat] in what is left, until the keyboard leaves
 * too little for all three: then [chat] keeps [floor] (or what the header leaves) and [top] gets
 * the rest, scrolling itself. The header shows whole or not at all, never cut (F101): its height
 * wins over the floor in a window too short for both (a split screen, a freeform window, a
 * keyboard with a banner), and it goes only when it would leave the conversation less than
 * [least], its newest line (beside a sideways picture, F66). A plain Column gives its one
 * weighted child the remainder, which was nothing (F72, F66).
 */
@Composable
internal fun RoomSqueeze(floor: Dp, least: Dp, modifier: Modifier, header: @Composable () -> Unit, top: @Composable () -> Unit, chat: @Composable () -> Unit) {
    androidx.compose.ui.layout.Layout(contents = listOf(header, top, chat), modifier = modifier) { (heads, tops, chats), constraints ->
        val height = constraints.maxHeight
        val measured = heads.firstOrNull()?.measure(constraints.copy(minHeight = 0, maxHeight = height))
        val head = measured?.takeIf { floor <= 0.dp || height - it.height >= least.roundToPx() }
        val under = height - (head?.height ?: 0).coerceAtMost(height)
        val keep = floor.roundToPx().coerceAtMost(under)
        val above = tops.firstOrNull()?.measure(constraints.copy(minHeight = 0, maxHeight = under - keep))
        val rest = under - (above?.height ?: 0)
        val below = chats.firstOrNull()?.measure(constraints.copy(minHeight = rest, maxHeight = rest))
        layout(constraints.maxWidth, height) {
            head?.place(0, 0)
            above?.place(0, head?.height ?: 0)
            below?.place(0, height - rest)
        }
    }
}

/**
 * The room's top rows (the header, the line and its buttons, the faces and their rule) in a
 * column. With [whole] set, while the keyboard is up and the conversation keeps its floor, a row
 * that doesn't fit whole is left out with every row under it, and the conversation takes its
 * place: the faces show whole or not at all, never cut mid-face with their names gone (F72). The
 * header isn't among them: [RoomSqueeze] keeps it whole above (F101). Otherwise the column scrolls
 * as it did, and its rows keep their state across the keyboard: only the modifier changes.
 *
 * While the keyboard moves, the rows it leaves out (or lets back in) go with it rather than in one
 * frame, on iPhone's timing (F100). Rising, their place closes on the IME animation's fraction
 * and they fade out in the first half of it, so they are gone before the closing edge reaches
 * them. Falling, their place opens on the fraction with them hidden, and they fade in whole
 * ([roomRowsBack]) once it is open, never shown sliced. A row comes back only when it fits whole
 * where the keyboard stops. Compose holds the view's one WindowInsetsAnimationCompat callback, so
 * the fraction is read from the motion's source and target it keeps. With Remove animations a
 * row goes and comes in one frame, as before.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun RoomTopRows(whole: Boolean, content: @Composable () -> Unit) {
    val scroll = androidx.compose.foundation.rememberScrollState()
    val ime = WindowInsets.ime
    val source = WindowInsets.imeAnimationSource
    val target = WindowInsets.imeAnimationTarget
    val bars = WindowInsets.navigationBars
    val still = rememberAnimationsRemoved()
    val density = LocalDensity.current
    // How far the rows the keyboard let back in are faded in, and the first of them.
    var back by remember { mutableFloatStateOf(1f) }
    val returning = remember { RoomRowsReturning() }
    LaunchedEffect(ime, source, target, bars, still, density) {
        if (still) {
            back = 1f
            return@LaunchedEffect
        }
        snapshotFlow {
            val now = ime.getBottom(density)
            val from = source.getBottom(density)
            val to = target.getBottom(density)
            roomKeyboardMotion(now, from, to, bars.getBottom(density)) != null && to < from
        }.distinctUntilChanged().collectLatest { falling ->
            if (falling) {
                back = 0f
            } else if (back < 1f) {
                val start = withFrameMillis { it }
                do {
                    val since = withFrameMillis { it } - start
                    back = roomRowsBack(since)
                } while (since < RoomRowsBackMillis)
            }
        }
    }
    androidx.compose.ui.layout.Layout(
        content = content,
        modifier = Modifier.fillMaxWidth().clipToBounds().then(if (whole) Modifier else Modifier.verticalScroll(scroll)),
    ) { rows, constraints ->
        val loose = constraints.copy(minWidth = 0, minHeight = 0, maxHeight = androidx.compose.ui.unit.Constraints.Infinity)
        val measured = rows.map { it.measure(loose) }
        val budget = constraints.maxHeight
        val motion = if (whole && !still) roomKeyboardMotion(ime.getBottom(this), source.getBottom(this), target.getBottom(this), bars.getBottom(this)) else null
        val plan = roomRowsPlan(
            measured.map { it.height },
            from = if (motion == null) budget else budget + motion.start,
            to = if (motion == null) budget else budget + motion.end,
            fraction = motion?.fraction ?: 1f,
        )
        // Falling, the rows coming back are the ones to fade in once the keyboard is down.
        if (motion != null) returning.first = if (motion.end > motion.start && plan.drawn > plan.whole) plan.whole else Int.MAX_VALUE
        layout(constraints.maxWidth, plan.height.coerceIn(constraints.minHeight, constraints.maxHeight)) {
            val first = returning.first
            var y = 0
            for ((i, row) in measured.subList(0, plan.drawn).withIndex()) {
                val shown = (if (i < plan.whole) 1f else plan.alpha) * (if (i >= first) back else 1f)
                if (shown >= 1f) row.place(0, y) else row.placeWithLayer(0, y) { alpha = shown }
                y += row.height
            }
        }
    }
}

/** The first of the room's top rows the keyboard is letting back in, kept from its fall to their fade. */
private class RoomRowsReturning {
    var first = Int.MAX_VALUE
}

/** How long the rows the keyboard let back in take to fade in once their place is open: Motion.fadeIn's. */
internal const val RoomRowsBackMillis = 200L

/**
 * How far the rows the keyboard let back in are faded in, [millis] after their place opened:
 * Motion.fadeIn's 200 ms on its curve, as iPhone's faces come back after the keyboard's motion.
 */
internal fun roomRowsBack(millis: Long): Float = LinearOutSlowInEasing.transform((millis.toFloat() / RoomRowsBackMillis).coerceIn(0f, 1f))

/**
 * The keyboard part way through its motion, as the room's top rows see it: how much more height
 * they have at the motion's [start] and at its [end] than now (negative: less), and how far along
 * it is, the IME animation's interpolated [fraction].
 */
internal class RoomKeyboardMotion(val start: Int, val end: Int, val fraction: Float)

/**
 * The keyboard's motion from its bottom insets: [now], the motion's [source] and [target], and
 * the navigation [bars] the field also clears. Null when it isn't moving. The field rides the
 * larger of the keyboard and the bars (RoomChatBar), so the rows' height moves by that.
 */
internal fun roomKeyboardMotion(now: Int, source: Int, target: Int, bars: Int): RoomKeyboardMotion? {
    if (source == target || now == target || now < minOf(source, target) || now > maxOf(source, target)) return null
    fun pad(inset: Int) = maxOf(inset, bars)
    return RoomKeyboardMotion(start = pad(now) - pad(source), end = pad(now) - pad(target), fraction = (now - source).toFloat() / (target - source))
}

/**
 * How the room's whole top rows stand part way through the keyboard's motion: the first [drawn]
 * rows are placed, the first [whole] of them as they are, the rest at [alpha]; the column is
 * [height] tall, so the rows going or coming are cut at its foot as they step aside.
 */
internal class RoomRowsPlan(val drawn: Int, val whole: Int, val alpha: Float, val height: Int)

/**
 * The rows of [heights] that fit whole in the height [from] the motion's start and [to] its end,
 * at [fraction] of the way. Rows in both stay. Rows in only one step aside with the fraction:
 * going, they fade out by half way; coming back, they stay hidden while their place opens, and
 * [roomRowsBack] fades them in once it is. With no motion (from equal to to) it is the rows that
 * fit, all whole.
 */
internal fun roomRowsPlan(heights: List<Int>, from: Int, to: Int, fraction: Float): RoomRowsPlan {
    fun fit(budget: Int): Int {
        var used = 0
        var count = 0
        for (height in heights) {
            if (height > budget - used) break
            used += height
            count++
        }
        return count
    }
    val before = fit(from)
    val after = fit(to)
    val whole = minOf(before, after)
    val drawn = maxOf(before, after)
    val along = fraction.coerceIn(0f, 1f)
    val (alpha, place) = when {
        before > after -> (1f - along * 2f).coerceAtLeast(0f) to 1f - along
        after > before -> 0f to along
        else -> 1f to 1f
    }
    val stay = heights.subList(0, whole).sum()
    val moving = heights.subList(whole, drawn).sum()
    return RoomRowsPlan(drawn, whole, alpha, stay + (moving * place).roundToInt())
}

/** The video's height when the room is upright on a phone. */
val RoomVideoHeight = 232.dp

/**
 * The upright video's height for a room [width] wide: 16:9 of it, never under the phone's 232
 * (a tablet held upright shows the whole picture, not a band of it).
 */
fun roomVideoHeight(width: androidx.compose.ui.unit.Dp): androidx.compose.ui.unit.Dp = maxOf(RoomVideoHeight, width * 9f / 16f)

/** The upright video's height for this window's width. */
@Composable
fun roomVideoHeight(): androidx.compose.ui.unit.Dp = roomVideoHeight(androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp.dp)

internal fun Ring.face(): FaceRing = when (this) {
    Ring.Water -> FaceRing.Water
    Ring.Haze -> FaceRing.Haze
    Ring.Arc -> FaceRing.Arc
    Ring.None -> FaceRing.None
}

/** One person's face as the room sees them now. */
@Composable
fun PersonFace(view: RoomView, member: RoomMember, now: Long, disc: Dp, modifier: Modifier = Modifier, ground: Color = ObiSilk.Ground) {
    val look = RoomWords.look(view, member, now)
    RoomFace(
        initial = app.kaeri.store.room.RoomNames.initial(member.name),
        disc = disc,
        ring = look.ring.face(),
        modifier = modifier,
        arc = look.arc,
        dim = look.dim,
        badge = look.badge,
        error = look.error,
        ground = ground,
    )
}

/** Which sheet or dialog the room has open over it. */
enum class RoomOpen { None, Menu, Leave, Invite, Details, EditRelays, Move, Everyone, React, Name }

/**
 * The upright room under the video. [video] draws the picture into the box it is given; [panel]
 * lays a panel over the video (before play, invited, no source, choosing) when there is one.
 * [positionS] is the room's place, for the line. [full] turns the phone sideways (or, under
 * rotation lock, the full screen button asks to).
 */
@Composable
fun RoomUpright(
    room: RoomModel,
    positionS: Double,
    video: @Composable (Modifier) -> Unit,
    modifier: Modifier = Modifier,
    panel: (@Composable (Modifier) -> Unit)? = null,
    onBack: () -> Unit = {},
    onSubtitles: () -> Unit = {},
    onCopyLink: () -> Unit = {},
    opened: RoomOpen = RoomOpen.None,
    /** Without the video's box: the room beside a sideways picture, which is the video. */
    showVideo: Boolean = true,
    /** The Join screen with a TV driven from this phone: "Join on Living room" hands it the invite. */
    joinOnTv: Pair<String, () -> Unit>? = null,
    /**
     * The Join screen's invite: Join and Not now in the line, no Invite or More in the header, no
     * chat. Only the Join screen passes it, so an invite never takes over the room you are in.
     */
    invited: RoomInvited? = null,
    /** Where your name in rooms is read and changed: the room itself, or the real one behind the Join screen's glimpse. */
    names: RoomModel = room,
) {
    // Once you leave, the room fades out as it was: its view, people and offer are kept while it does.
    val live = room.view.collectAsStateWithLifecycle().value
    val view = app.kaeri.design.keptWhile(live != null, live)
    val members = app.kaeri.design.keptWhile(live != null, room.members.collectAsStateWithLifecycle().value)
    val offer = app.kaeri.design.keptWhile(live != null, room.offer.collectAsStateWithLifecycle().value)
    val now = rememberRoomNow()
    val c = roomCopy()
    var open by remember(opened) { mutableStateOf(opened) }
    // Hide chat in rooms: the people and the room's own lines stay; what people said, reactions and the field go.
    val context = LocalContext.current
    androidx.compose.runtime.LaunchedEffect(room) { room.loadHideChat(context) }
    val hideChat by room.hideChat.collectAsStateWithLifecycle()
    val joiningFor by room.joiningFor.collectAsStateWithLifecycle()
    val name by names.name.collectAsStateWithLifecycle()
    androidx.compose.runtime.LaunchedEffect(names) { if (names.name.value == null) names.loadName() }
    val shown = view ?: return

    // The Join screen has no chat to keep at the bottom, so it scrolls: over a sideways player a
    // phone is too short for the still, the line, Join and the faces at once.
    val joinScreen = invited != null
    Column(
        modifier.fillMaxSize().background(ObiSilk.Ground)
            .then(if (joinScreen) Modifier.verticalScroll(androidx.compose.foundation.rememberScrollState()) else Modifier),
    ) {
        // Everything over the chat bar takes what the bar leaves, the keyboard under it included: the
        // field always shows over the keyboard (F66), and the conversation keeps three lines while
        // the header, the line and the faces give way and scroll (F72).
        Column(Modifier.fillMaxWidth().then(if (joinScreen) Modifier else Modifier.weight(1f).clipToBounds())) {
            if (showVideo) {
                Box(Modifier.fillMaxWidth().background(Color.Black).statusBarsPadding().height(roomVideoHeight())) {
                    video(Modifier.fillMaxSize())
                    panel?.invoke(Modifier.fillMaxSize())
                }
            } else {
                Spacer(Modifier.statusBarsPadding().height(8.dp))
            }
            val header: @Composable () -> Unit = {
                RoomHeader(
                    view = shown,
                    count = members.count { it.state != MemberState.LEFT },
                    onBack = onBack,
                    // Beside a sideways picture, back closes the room's side, not the room to the bar.
                    backLabel = if (showVideo) c.CLOSE_TO_BAR else c.CLOSE,
                    // Not joined yet: nothing in the room is yours to invite to, move or leave.
                    onInvite = if (invited != null) null else { { open = RoomOpen.Invite } },
                    onMore = if (invited != null) null else { { open = RoomOpen.Menu } },
                    heading = if (invited != null) c.INVITATION else null,
                    menu = {
                        RoomMenu(
                            expanded = open == RoomOpen.Menu,
                            onDismiss = { open = RoomOpen.None },
                            onLeave = { open = RoomOpen.Leave },
                            onCopy = { open = RoomOpen.None; onCopyLink() },
                            onName = { open = RoomOpen.Name },
                            onMove = { open = RoomOpen.Move },
                            onDetails = { open = RoomOpen.Details },
                            onSubtitles = { open = RoomOpen.None; onSubtitles() },
                        )
                    },
                )
            }
            val top: @Composable () -> Unit = {
                // The line, and what it brings forward: Carry on at 20 s, Join / Not now, Go along / Stay here.
                val line: RoomLine
                var buttons: (@Composable () -> Unit)? = null
                val inv = invited
                val off = offer
                if (inv != null) {
                    // The card over the still names the show and the episode; the line says who asked, and the cap past it.
                    // An invite made with no name carries none: "You're invited".
                    line = RoomLine(inv.by?.let { c.invited(it) } ?: c.INVITED, if (inv.over) c.overCap(inv.names.size) else "")
                    buttons = {
                        Column {
                            PairButtons(if (inv.over) c.JOIN_ANYWAY else c.JOIN, c.NOT_NOW, { room.join(inv.over) }, { room.notNow(); onBack() }, joining = joiningFor != null && joiningFor == inv.invite)
                            joinOnTv?.let { (tv, join) ->
                                TextButton(onClick = join, modifier = Modifier.padding(top = 4.dp)) {
                                    Text(Strings.partyJoinOnDevice(LocalContext.current, tv), color = ObiSilk.Silk, fontSize = 15.sp)
                                }
                            }
                            name?.let { InvitedAs(it.shown) { open = RoomOpen.Name } }
                        }
                    }
                } else if (off != null) {
                    line = RoomLine(c.movedTheRoom(off.by), c.goAlong(off.names, RoomWords.clock(positionS)))
                    buttons = {
                        PairButtons(c.GO_ALONG, c.STAY_HERE, { room.send(RoomCommand.AnswerMove(off.id, true)) }, { room.send(RoomCommand.AnswerMove(off.id, false)) })
                    }
                } else {
                    line = RoomWords.line(c, shown, members, now, positionS)
                    RoomWords.carryLabel(c, shown, now)?.let { label -> buttons = { CarryOnButton(label) { room.send(RoomCommand.CarryOn) } } }
                }
                RoomLineBlock(line, Modifier.padding(start = 16.dp, end = 16.dp, top = 4.dp))
                // The buttons as they last were, so Carry on or Go along fades out drawn, not as nothing.
                val drawn = app.kaeri.design.keptWhile(buttons != null, buttons)
                SwapFade(buttons != null, label = "room-carry") { has -> // i18n-skip
                    if (has) Box(Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp)) { drawn?.invoke() } else Spacer(Modifier.height(0.dp))
                }
                FacesRow(
                    shown,
                    members,
                    now,
                    Modifier.padding(start = 16.dp, end = 16.dp, top = 14.dp),
                    // Not joined yet, your face isn't in the room: Change on the invite line is.
                    onYou = if (inv == null) ({ open = RoomOpen.Name }) else null,
                ) { open = RoomOpen.Everyone }
                HorizontalDivider(Modifier.padding(start = 16.dp, end = 16.dp, top = 14.dp), color = ObiSilk.FaintRule)
            }
            if (joinScreen) {
                header()
                top()
                // No composer below it on the Join screen, so it clears the gesture bar itself.
                Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp)) {
                    Text(c.CHAT_OPENS, Modifier.navigationBarsPadding(), style = TextStyle(fontSize = 14.sp, lineHeight = 20.sp, color = ObiSilk.Haze))
                }
            } else {
                val line = roomChatLine()
                val floor = roomChatFloor(line)
                RoomSqueeze(
                    floor = floor,
                    least = roomChatLeast(line),
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    header = header,
                    top = { RoomTopRows(whole = floor > 0.dp) { top() } },
                    chat = {
                        Box(Modifier.fillMaxSize().padding(horizontal = 16.dp, vertical = 10.dp), contentAlignment = Alignment.BottomStart) {
                            RoomChatList(
                                room,
                                Modifier.fillMaxWidth().then(if (hideChat) Modifier.navigationBarsPadding() else Modifier),
                                roomOnly = hideChat,
                                held = live == null,
                                seenAs = name?.shown,
                                onSetName = { open = RoomOpen.Name },
                            )
                        }
                    },
                )
            }
        }
        if (invited == null && !hideChat) RoomChatBar(room, open == RoomOpen.React, { open = if (it) RoomOpen.React else RoomOpen.None })
    }

    when (open) {
        RoomOpen.Leave -> LeaveDialog(onLeave = { open = RoomOpen.None; room.send(RoomCommand.Leave); onBack() }, onCancel = { open = RoomOpen.None })
        RoomOpen.Invite -> InviteSheet(shown, onCopy = onCopyLink, onNew = { room.send(RoomCommand.NewInvite) }, onDismiss = { open = RoomOpen.None })
        RoomOpen.Details -> DetailsSheet(shown, onEdit = { open = RoomOpen.EditRelays }, onDismiss = { open = RoomOpen.None })
        RoomOpen.EditRelays -> EditRelaysSheet(shown, onDone = { room.send(RoomCommand.EditRelays(it)); open = RoomOpen.None }, onDismiss = { open = RoomOpen.None })
        RoomOpen.Move -> MoveSheet(shown, positionS, members.firstOrNull { it.you }?.name ?: c.YOU, onMove = { room.send(RoomCommand.MoveRoom(it)); open = RoomOpen.None }, onDismiss = { open = RoomOpen.None })
        RoomOpen.Everyone -> EveryoneSheet(shown, members, now, onDismiss = { open = RoomOpen.None })
        RoomOpen.Name -> name?.let { n ->
            app.kaeri.ui.RoomNameDialog(n, onSave = { names.rename(it); open = RoomOpen.None }, onDismiss = { open = RoomOpen.None })
        }
        else -> Unit
    }
}

/**
 * The header row, at least 64 dp: back, the show and "Episode 9 · 3 in the room", Invite, More.
 * The title and the line wrap with no limit (F105), so a long title or the largest font is never
 * cut; the buttons keep their places at the top. With
 * [heading] (the Join screen's "Invitation") it says that alone: the invite's card below names the
 * show and the episode, and the room's count is its faces'.
 */
@Composable
internal fun RoomHeader(view: RoomView, count: Int, onBack: () -> Unit, onInvite: (() -> Unit)?, onMore: (() -> Unit)?, backLabel: String? = null, heading: String? = null, menu: @Composable () -> Unit) {
    val c = roomCopy()
    Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 4.dp, vertical = 8.dp), verticalAlignment = Alignment.Top) {
        IconButton(onClick = onBack, modifier = Modifier.size(48.dp)) {
            Icon(RoomGlyphs.Back, contentDescription = backLabel ?: c.CLOSE_TO_BAR, tint = ObiSilk.Silk, modifier = Modifier.size(24.dp))
        }
        // Two lines of text centre on the 48 dp buttons at 1.0; larger, they start at the top.
        Column(Modifier.weight(1f).heightIn(min = 48.dp).padding(start = 4.dp), verticalArrangement = Arrangement.Center) {
            Text(heading ?: view.roomEpisode?.title ?: view.name, style = ShowTitle.row.copy(lineHeight = 22.sp), color = ObiSilk.Silk)
            if (heading == null) Text(
                c.inTheRoom(view.episode?.episode ?: "", count),
                style = TextStyle(fontSize = 14.sp, lineHeight = 20.sp).tabular(),
                color = ObiSilk.Haze,
            )
        }
        if (onInvite != null) IconButton(onClick = onInvite, modifier = Modifier.size(48.dp)) {
            Icon(RoomGlyphs.Invite, contentDescription = c.INVITE, tint = ObiSilk.Silk, modifier = Modifier.size(24.dp))
        }
        if (onMore != null) Box {
            IconButton(onClick = onMore, modifier = Modifier.size(48.dp)) {
                Icon(RoomGlyphs.More, contentDescription = c.MORE, tint = ObiSilk.Silk, modifier = Modifier.size(24.dp))
            }
            menu()
        }
    }
}

/** The ⋮ menu: Leave the room…, Copy invite link, Change your name…, Move to a new room…, Details, Subtitles and audio. */
@Composable
internal fun RoomMenu(
    expanded: Boolean,
    onDismiss: () -> Unit,
    onLeave: () -> Unit,
    onCopy: () -> Unit,
    onName: () -> Unit,
    onMove: () -> Unit,
    onDetails: () -> Unit,
    onSubtitles: () -> Unit,
) {
    val c = roomCopy()
    DropdownMenu(expanded, onDismiss, containerColor = ObiSilk.RaisedHigh, modifier = Modifier.width(240.dp)) {
        val colors = MenuDefaults.itemColors(textColor = ObiSilk.Silk, leadingIconColor = ObiSilk.Silk)
        @Composable
        fun item(icon: ImageVector, text: String, onClick: () -> Unit) = DropdownMenuItem(
            text = { Text(text, fontSize = 15.sp) },
            onClick = onClick,
            leadingIcon = { Icon(icon, contentDescription = null, modifier = Modifier.size(22.dp)) },
            colors = colors,
            modifier = Modifier.height(48.dp),
        )
        item(RoomGlyphs.Leave, c.LEAVE_MORE, onLeave)
        item(RoomGlyphs.Copy, c.COPY_INVITE, onCopy)
        item(RoomGlyphs.Pen, c.NAME_CHANGE, onName)
        item(RoomGlyphs.People, c.MOVE_MORE, onMove)
        item(RoomGlyphs.Info, c.DETAILS, onDetails)
        item(RoomGlyphs.Captions, c.SUBTITLES_AUDIO, onSubtitles)
    }
}

/**
 * The room's line: 22/500 over a 14 haze detail, read out when its words change. Its clock and
 * seconds tick every second: they are read as shown when the line is focused, but not read out.
 */
@Composable
fun RoomLineBlock(line: RoomLine, modifier: Modifier = Modifier, titleSize: Int = 22, titleLine: Int = 28) {
    val words = if (line.detail.isEmpty()) line.title else line.title + ". " + line.detail // i18n-skip
    val live = roomLineLive(words, remember(line.key) { words })
    Column(
        modifier.fillMaxWidth().clearAndSetSemantics {
            contentDescription = words
            if (live) liveRegion = LiveRegionMode.Polite
        },
    ) {
        Text(line.title, style = TextStyle(fontSize = titleSize.sp, lineHeight = titleLine.sp, fontWeight = FontWeight.Medium), color = ObiSilk.Silk)
        if (line.detail.isNotEmpty()) Text(line.detail, style = TextStyle(fontSize = 14.sp, lineHeight = 20.sp).tabular(), color = ObiSilk.Haze)
    }
}

/**
 * Whether the room's line is a live region now: while its words are still the ones its key came
 * with. A new key reads the line out once; the first tick of its clock or seconds takes the live
 * region away in the same change, so the ticks are never read out, and the words stay current.
 */
internal fun roomLineLive(words: String, keyWords: String): Boolean = words == keyWords

/** Carry on: the amber pill, 44 high. */
@Composable
fun CarryOnButton(label: String, modifier: Modifier = Modifier, height: Dp = 44.dp, joining: Boolean = false, onClick: () -> Unit) {
    Button(
        onClick = onClick,
        modifier = modifier.height(height),
        shape = CircleShape,
        colors = ButtonDefaults.buttonColors(containerColor = ObiSilk.Amber, contentColor = ObiSilk.Ground),
        contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 20.dp),
    ) { app.kaeri.ui.JoiningLabel(label, joining, androidx.compose.ui.text.TextStyle(fontSize = 15.sp, fontWeight = FontWeight.Medium)) }
}

/** A filled pair: the amber action and a tonal one beside it. [joining] shows Joining… in the amber one. */
@Composable
internal fun PairButtons(first: String, second: String, onFirst: () -> Unit, onSecond: () -> Unit, joining: Boolean = false) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        CarryOnButton(first, joining = joining, onClick = onFirst)
        FilledTonalButton(
            onClick = onSecond,
            modifier = Modifier.height(44.dp),
            shape = CircleShape,
            colors = ButtonDefaults.filledTonalButtonColors(containerColor = ObiSilk.RaisedSelected, contentColor = ObiSilk.Silk),
            contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 20.dp),
        ) { Text(second, fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1) }
    }
}

/**
 * The faces, 48 dp discs in 88 dp columns, each with its name and its one word: up to four, then
 * three and More with "All watching" or "2 not watching", which opens everyone. [onYou] makes
 * your own face a button that opens the name editor; a long press shows your whole name over
 * Change your name….
 */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
fun FacesRow(view: RoomView, members: List<RoomMember>, now: Long, modifier: Modifier = Modifier, onYou: (() -> Unit)? = null, onMore: () -> Unit) {
    val c = roomCopy()
    val (shown, hidden) = RoomWords.capped(members.filter { it.state != MemberState.LEFT || it.sinceMs?.let { s -> now - s < LEFT_KEPT_MS } != false })
    var held by remember { mutableStateOf(false) }
    // Named as a group for TalkBack: "People in the room", then each face.
    Row(modifier.fillMaxWidth().semantics { contentDescription = c.PEOPLE }, horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.Top) {
        for (m in shown) {
            val word = RoomWords.word(c, view, m, now)
            val mine = m.you && onYou != null
            Box {
                Column(
                    Modifier.width(88.dp)
                        .then(
                            if (mine) {
                                Modifier.clip(androidx.compose.foundation.shape.RoundedCornerShape(12.dp))
                                    .combinedClickable(
                                        onClickLabel = c.NAME_OWN_HINT,
                                        role = androidx.compose.ui.semantics.Role.Button,
                                        onLongClick = { held = true },
                                        onClick = { onYou?.invoke() },
                                    )
                            } else Modifier,
                        )
                        // Your own: "Android phone, you, Watching", a button that changes your name.
                        .clearAndSetSemantics {
                            contentDescription = if (m.you) c.spokenYou(m.name, word) else c.spoken(m.name, word)
                            if (mine) {
                                role = androidx.compose.ui.semantics.Role.Button
                                onClick(c.NAME_OWN_HINT) { onYou?.invoke(); true }
                            }
                        },
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    PersonFace(view, m, now, 48.dp)
                    // Someone's new name crossfades in over the old; yours reads You.
                    NameFade(if (m.you) c.YOU else m.name, Modifier.padding(top = 4.dp), contentAlignment = Alignment.TopCenter) { name ->
                        Text(name, fontSize = 14.sp, fontWeight = FontWeight.Medium, color = ObiSilk.Silk, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    Text(word, style = TextStyle(fontSize = 12.sp, lineHeight = 16.sp, textAlign = TextAlign.Center).tabular(), color = ObiSilk.Haze, maxLines = 2)
                }
                if (mine) {
                    // The long press: your whole name, as the others see it, over the same item.
                    DropdownMenu(held, { held = false }, containerColor = ObiSilk.RaisedHigh, modifier = Modifier.widthIn(min = 200.dp, max = 280.dp)) {
                        Text(
                            m.name,
                            style = TextStyle(fontSize = 14.sp, lineHeight = 20.sp),
                            color = ObiSilk.Haze,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                        )
                        DropdownMenuItem(
                            text = { Text(c.NAME_CHANGE, fontSize = 15.sp) },
                            onClick = { held = false; onYou?.invoke() },
                            leadingIcon = { Icon(RoomGlyphs.Pen, contentDescription = null, modifier = Modifier.size(22.dp)) },
                            colors = MenuDefaults.itemColors(textColor = ObiSilk.Silk, leadingIconColor = ObiSilk.Silk),
                            modifier = Modifier.height(48.dp),
                        )
                    }
                }
            }
        }
        if (hidden.isNotEmpty()) {
            val word = RoomWords.moreWord(c, hidden)
            Column(
                Modifier.width(88.dp).clip(androidx.compose.foundation.shape.RoundedCornerShape(12.dp)).clickable(onClick = onMore)
                    .clearAndSetSemantics { contentDescription = c.spoken(c.MORE, word) },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                MoreFace(c.plus(hidden.size), 48.dp)
                Text(c.MORE, fontSize = 14.sp, fontWeight = FontWeight.Medium, color = ObiSilk.Silk, modifier = Modifier.padding(top = 4.dp))
                Text(word, fontSize = 12.sp, lineHeight = 16.sp, color = ObiSilk.Haze, textAlign = TextAlign.Center)
            }
        }
    }
}

/**
 * Under Join and Not now on an invite: "Others see you as Android phone" and Change, which opens
 * the name editor. Nobody waits on it; joining goes ahead with the name as it is.
 */
@Composable
internal fun InvitedAs(name: String, onChange: () -> Unit) {
    val c = roomCopy()
    Row(Modifier.padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        NameFade(name, Modifier.weight(1f, fill = false)) { shown ->
            Text(
                c.invitedAs(shown),
                style = TextStyle(fontSize = 15.sp, lineHeight = 20.sp),
                color = ObiSilk.Haze,
            )
        }
        TextButton(onClick = onChange, modifier = Modifier.heightIn(min = 48.dp)) {
            Text(c.INVITED_AS_CHANGE, color = ObiSilk.Amber, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        }
    }
}

/** How long a Left face stays before it goes. */
const val LEFT_KEPT_MS = 4000L

/** The chat bar on the side colour: React, the field, Send. */
@Composable
internal fun RoomChatBar(room: RoomModel, reacting: Boolean, onReacting: (Boolean) -> Unit) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val c = roomCopy()
    val focus = androidx.compose.ui.platform.LocalFocusManager.current
    Row(
        // The app draws edge to edge, so the window doesn't resize for the keyboard: the bar
        // rises above it, or clears the gesture bar when it's down.
        Modifier.fillMaxWidth().background(ObiSilk.RaisedLow)
            .windowInsetsPadding(androidx.compose.foundation.layout.WindowInsets.navigationBars.union(androidx.compose.foundation.layout.WindowInsets.ime))
            .padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box {
            // React lets go of the field first: Back hides the keyboard but leaves the field
            // focused, and a focused field brings the keyboard back as the menu closes.
            IconButton(onClick = { focus.clearFocus(); onReacting(true) }, modifier = Modifier.size(48.dp)) {
                Icon(reactionGlyph(REACTIONS.first()), contentDescription = c.REACT, tint = ObiSilk.Silk, modifier = Modifier.size(24.dp))
            }
            DropdownMenu(reacting, { onReacting(false) }, containerColor = ObiSilk.RaisedHigh) {
                Row {
                    for (r in REACTIONS) {
                        IconButton(onClick = { room.send(RoomCommand.React(r)); onReacting(false) }, modifier = Modifier.size(48.dp)) {
                            Icon(reactionGlyph(r), contentDescription = reactionLabel(context, r), tint = ObiSilk.Silk, modifier = Modifier.size(24.dp))
                        }
                    }
                }
            }
        }
        RoomChatField(room, Modifier.weight(1f))
    }
}

/**
 * The room upright and sideways as one screen. Turning to [full] grows the video to the whole
 * screen while the room's panel fades; with Remove animations it crossfades instead, with no
 * slide or zoom.
 */
@Composable
fun RoomPhone(
    room: RoomModel,
    full: Boolean,
    positionS: Double,
    video: @Composable (Modifier) -> Unit,
    modifier: Modifier = Modifier,
    controls: Boolean = true,
    panel: (@Composable (Modifier) -> Unit)? = null,
    onBack: () -> Unit = {},
    onSubtitles: () -> Unit = {},
    onCopyLink: () -> Unit = {},
    opened: RoomOpen = RoomOpen.None,
    /** The Join screen's invite, as [RoomUpright] takes it. */
    invited: RoomInvited? = null,
) {
    SwapFade(full, modifier.fillMaxSize(), label = "room-full") { sideways -> // i18n-skip
        if (sideways) {
            RoomSideways(room, positionS, video, controls = controls)
        } else {
            RoomUpright(room, positionS, video, panel = panel, onBack = onBack, onSubtitles = onSubtitles, onCopyLink = onCopyLink, opened = opened, invited = invited)
        }
    }
}

/**
 * Player to room: the full picture shrinks to the upright video's place while the room fades in
 * under it. [progress] runs 0 (the player) to 1 (the room). With Remove animations the two
 * crossfade in place.
 */
@Composable
fun RoomMorph(room: RoomModel, inRoom: Boolean, positionS: Double, video: @Composable (Modifier) -> Unit, modifier: Modifier = Modifier) {
    val removed = rememberAnimationsRemoved()
    if (removed) {
        SwapFade(inRoom, modifier.fillMaxSize(), label = "room-morph") { here -> // i18n-skip
            if (here) RoomUpright(room, positionS, video) else Box(Modifier.fillMaxSize().background(Color.Black)) { video(Modifier.fillMaxSize()) }
        }
        return
    }
    BoxWithConstraints(modifier.fillMaxSize().background(ObiSilk.Ground)) {
        val height by animateDpAsState(if (inRoom) roomVideoHeight(maxWidth) else maxHeight, app.kaeri.design.Motion.standard(), label = "morph") // i18n-skip
        val alpha by androidx.compose.animation.core.animateFloatAsState(if (inRoom) 1f else 0f, app.kaeri.design.Motion.standard(), label = "morph-room") // i18n-skip
        Box(Modifier.fillMaxSize().graphicsAlpha(alpha)) { RoomUpright(room, positionS, video = { Box(it) }) }
        Box(Modifier.fillMaxWidth().height(height).background(Color.Black)) { video(Modifier.fillMaxSize()) }
    }
}

private fun Modifier.graphicsAlpha(a: Float) = this.graphicsLayer { alpha = a }

/**
 * The player in the room, on a phone: upright, the player sits in the room's video box over the
 * room; sideways ([sideways]), it fills the screen with the strip over it. [player] is composed
 * in one place whatever the shape, so its video surface lives on through a turn, and the box
 * grows and shrinks between the two (the morph) as the room comes and goes. With Remove
 * animations the box takes its size at once and the room crossfades. In Picture in Picture
 * ([pip]) the picture shows alone: no room, strip or panel over a window nobody can tap.
 */
@Composable
fun RoomAround(
    room: RoomModel,
    inRoom: Boolean,
    sideways: Boolean,
    positionS: Double,
    controls: Boolean,
    player: @Composable (Modifier) -> Unit,
    modifier: Modifier = Modifier,
    panel: (@Composable (Modifier) -> Unit)? = null,
    onBack: () -> Unit = {},
    onSubtitles: () -> Unit = {},
    onCopyLink: () -> Unit = {},
    /** Sideways, the room beside the picture: the chrome's Watch together button opens it. */
    roomOpen: Boolean = false,
    onRoomClose: () -> Unit = {},
    pip: Boolean = false,
    /** The player's own Episodes and Sources panel is open at the end edge, under the strip's place. */
    playerPanel: Boolean = false,
) {
    val removed = rememberAnimationsRemoved()
    val shown = inRoom && !pip
    val upright = shown && !sideways
    BoxWithConstraints(modifier.fillMaxSize().background(if (upright) ObiSilk.Ground else Color.Black)) {
        // Still a crossfade with Remove animations, at full speed: the room and the picture both drawn.
        val roomAlpha = app.kaeri.design.animateKeptAlpha(
            upright,
            if (removed) app.kaeri.design.Motion.fadeIn() else app.kaeri.design.Motion.standard(),
        )
        if (upright || roomAlpha > 0f) {
            Box(Modifier.fillMaxSize().graphicsAlpha(roomAlpha)) {
                RoomUpright(room, positionS, video = { Box(it) }, onBack = onBack, onSubtitles = onSubtitles, onCopyLink = onCopyLink)
            }
        }
        val target = if (upright) roomVideoHeight(maxWidth) else maxHeight
        val height = if (removed) target else animateDpAsState(target, app.kaeri.design.Motion.standard(), label = "room-video").value // i18n-skip
        Box(
            Modifier.fillMaxWidth()
                .then(if (upright) Modifier.statusBarsPadding() else Modifier)
                .height(height)
                .background(Color.Black),
        ) {
            player(Modifier.fillMaxSize())
            // Before play, No source and your own loading lie over the video sideways too.
            if (shown) panel?.invoke(Modifier.fillMaxSize())
        }
        // The strip steps aside while the room is open beside the picture, which shows the same, and
        // while the player's panel is open, which it would lie over.
        val stripAlpha = app.kaeri.design.animateKeptAlpha(
            !roomOpen && !playerPanel,
            if (removed) app.kaeri.design.Motion.fadeIn() else app.kaeri.design.Motion.standard(),
        )
        if (shown && sideways && stripAlpha > 0f) {
            RoomStripOver(room, positionS, controls, Modifier.align(Alignment.TopCenter).graphicsAlpha(stripAlpha))
        }
        // Sideways, every room control is one tap away: Watch together in the chrome opens the
        // upright room, less its video, at the end edge over the picture; Back or a tap on the
        // picture closes it.
        val side = shown && sideways && roomOpen
        val sideWidth = minOf(RoomSideWidth, maxWidth * 0.5f)
        androidx.compose.animation.AnimatedVisibility(
            side,
            modifier = Modifier.fillMaxSize(),
            enter = androidx.compose.animation.fadeIn(app.kaeri.design.Motion.fadeIn()),
            exit = androidx.compose.animation.fadeOut(app.kaeri.design.Motion.fadeOut()),
        ) {
            androidx.activity.compose.BackHandler(onBack = onRoomClose)
            Box(Modifier.fillMaxSize()) {
                Box(
                    Modifier.fillMaxSize()
                        .background(Color.Black.copy(alpha = 0.4f))
                        .clickable(interactionSource = null, indication = null, onClickLabel = null, onClick = onRoomClose),
                )
                RoomUpright(
                    room,
                    positionS,
                    video = {},
                    showVideo = false,
                    onBack = onRoomClose,
                    onSubtitles = onSubtitles,
                    onCopyLink = onCopyLink,
                    modifier = Modifier.align(Alignment.CenterEnd)
                        .width(sideWidth)
                        .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.End)),
                )
            }
        }
    }
}

/** The room beside a sideways picture: as wide as an upright phone's room. */
val RoomSideWidth = 412.dp

/**
 * A room an invite opened, before joining, as its own upright screen over the app: the still with
 * its card (the show and the episode), "Invitation" over who invited, then Join and Not now, and
 * who is there.
 */
@Composable
fun RoomInvitedScreen(room: RoomModel, invited: RoomInvited, onClose: () -> Unit, joinOnTv: Pair<String, () -> Unit>? = null) {
    // A model of its own shows the glimpse as the room; Join goes out through the real one.
    val glimpse = remember(room) { RoomModel { room.send(it) } }
    androidx.compose.runtime.SideEffect {
        if (glimpse.invited.value != invited) glimpse.show(invited.asView(), invited.glimpse?.members.orEmpty(), invited)
    }
    val art = invited.glimpse?.roomEpisode?.let { it.bannerUrl ?: it.coverUrl }
    val c = roomCopy()
    androidx.compose.runtime.LaunchedEffect(room) { room.loadName() }
    RoomUpright(
        glimpse,
        names = room,
        positionS = 0.0,
        video = { m -> app.kaeri.ui.ArtworkImage(art, ObiSilk.Raised, app.kaeri.ui.pixels(RoomVideoHeight * 2), m) },
        // The room's own show and episode once it answered, the link's own while it is silent; never
        // the link's number with the room's episode name, and no "Episode" with nothing after it.
        panel = { m ->
            val info = invited.asView().roomEpisode
            InvitedPanel(info?.title.orEmpty(), info?.episode?.takeIf { it.isNotBlank() }?.let { c.invitedEpisode(it, info.name) }.orEmpty(), m)
        },
        onBack = onClose,
        joinOnTv = joinOnTv,
        invited = invited,
    )
}
