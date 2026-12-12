package app.kaeri.player

import androidx.activity.ComponentActivity
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.ui.unit.dp
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import app.kaeri.design.KaeriTheme
import app.kaeri.design.LocalRoomClock
import app.kaeri.design.RoomClock
import app.kaeri.engine.model.Event
import app.kaeri.player.ui.room.BeforePlayPanel
import app.kaeri.player.ui.room.ChoosingPanel
import app.kaeri.player.ui.room.InvitedPanel
import app.kaeri.player.ui.room.LoadingPanel
import app.kaeri.player.ui.room.NoSourcePanel
import app.kaeri.player.ui.room.RoomBar
import app.kaeri.player.ui.room.RoomOpen
import app.kaeri.player.ui.room.RoomPhone
import app.kaeri.player.ui.room.RoomSourceChoice
import app.kaeri.store.AppStore
import app.kaeri.engine.model.MemberState
import app.kaeri.engine.model.MoveCandidate
import app.kaeri.engine.model.PausedFor
import app.kaeri.engine.model.RelayHealth
import app.kaeri.engine.model.RoomChatBody
import app.kaeri.engine.model.RoomChatLine
import app.kaeri.engine.model.RoomChatState
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomConversation
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomEpisodeInfo
import app.kaeri.engine.model.RoomMember
import app.kaeri.engine.model.RoomMoveOffer
import app.kaeri.engine.model.RoomMoved
import app.kaeri.engine.model.RoomView
import app.kaeri.engine.model.WaitReason
import app.kaeri.store.room.RoomInvited
import app.kaeri.testkit.FixtureArt
import app.kaeri.testkit.captureRoboImage
import app.kaeri.ui.LocalAppStore
import com.github.takahirom.roborazzi.captureScreenRoboImage
import com.github.takahirom.roborazzi.roborazziSystemPropertyOutputDirectory
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The room board's Android phone frames, drawn on the JVM against the stand-in room: upright at
 * 412 × 915 dp, sideways at 915 × 412, every state the board lists and the sheets behind ⋮.
 * Made-up names and the board's made-up show; the clock is held still.
 *
 * `./gradlew :player-ui:testFixturesDebugUnitTest --tests '*RoomShots*' -Proborazzi.test.record=true`
 */
@OptIn(com.github.takahirom.roborazzi.ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], qualifiers = PlayerShots.PHONE_PORTRAIT)
class RoomShots {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    @After
    fun tearDown() = scope.cancel()

    private val now = 1_800_000_000_000L
    private val pos = 724.0
    private fun ago(s: Int) = now - s * 1000L

    private val relays = listOf(
        RelayHealth("wss://relay-one.example", true, 40u),
        RelayHealth("wss://relay-two.example", true, 40u),
        RelayHealth("wss://relay-three.example", true, 40u),
    )

    private fun view(
        waiting: List<PausedFor> = emptyList(),
        canCarryOn: Boolean = false,
        beforePlay: Boolean = false,
        playing: Boolean = true,
        connection: RoomConnection = RoomConnection.Connected,
        relays: List<RelayHealth> = this.relays,
        nameChosen: Boolean = true,
    ) = RoomView(
        roomId = "room-1",
        name = "Mika's room",
        episode = RoomEpisode(900001u, "9"),
        roomEpisode = RoomEpisodeInfo(900001u, "9", "Natsukaze Relay", "The Long Leg", null, null),
        position = pos,
        positionAtMs = now,
        connection = connection,
        link = "https://kaeri.app/r#v1.Q2m4xR9dK7tWbH3nPzL8sYe",
        beforePlay = beforePlay,
        playing = playing,
        waiting = waiting,
        canCarryOn = canCarryOn,
        relays = relays,
        moveCandidates = listOf(
            MoveCandidate("mika", "Mika", muted = false, ticked = true),
            MoveCandidate("ren", "Ren", muted = false, ticked = true),
            MoveCandidate("taro", "Taro", muted = true, ticked = false),
        ),
        nameChosen = nameChosen,
    )

    private fun ada(state: MemberState = MemberState.WATCHING) = RoomMember("ada", "Ada", you = true, state = state)
    private fun mika(state: MemberState = MemberState.WATCHING) = RoomMember("mika", "Mika", you = false, state = state)
    private fun ren(state: MemberState = MemberState.WATCHING, secs: Int = 0, behind: Float? = null) =
        RoomMember("ren", "Ren", you = false, state = state, sinceMs = ago(secs), behindS = behind)

    private val three = listOf(ada(), mika(), ren())

    private fun waitRen(secs: Int, reason: WaitReason = WaitReason.LOADING) = listOf(PausedFor(id = "ren", name = "Ren", you = false, reason = reason, sinceMs = ago(secs)))

    private fun said(id: ULong, from: String, text: String, you: Boolean = false) = RoomChatLine(id, from, you, RoomChatBody.Said(text), false)

    private val talk = listOf(
        said(1u, "Mika", "everyone here?"),
        said(2u, "Ren", "yes, go"),
        said(3u, "Ren", "back in two, kettle"),
        said(4u, "Ada", "the relay handoff at the bridge", you = true),
        said(5u, "Mika", "every week this song"),
    )

    private fun shoot(
        name: String,
        view: RoomView,
        members: List<RoomMember>,
        full: Boolean = false,
        controls: Boolean = true,
        opened: RoomOpen = RoomOpen.None,
        invited: RoomInvited? = null,
        offer: RoomMoveOffer? = null,
        chat: List<RoomChatLine> = talk,
        screen: Boolean = false,
        panel: (@androidx.compose.runtime.Composable (Modifier) -> Unit)? = null,
        /** The player's own room layout sideways, as a turned phone and a tablet draw it. */
        around: Boolean = false,
        hideChat: Boolean = false,
        /** With [around]: held upright (a tablet in portrait), and the room opened beside the picture. */
        upright: Boolean = false,
        roomOpen: Boolean = false,
        /** What happens on screen before the capture (a scroll). */
        then: () -> Unit = {},
        /** Your name in rooms as the engine said it; none said leaves the name's line and Change out. */
        yourName: app.kaeri.store.room.RoomName? = null,
        /** The name dialog opened over the room, last: the screen is taken without waiting for idle. */
        dialog: app.kaeri.store.room.RoomName? = null,
    ) {
        val store = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        compose.runOnUiThread {
            store.room.setHideChat(compose.activity, hideChat)
            store.apply(Event.RoomChatState(RoomChatState(maxLength = 150u)))
            store.room.showName(yourName)
            store.room.show(view, members, invited = invited, offer = offer, conversation = RoomConversation(lines = chat, marks = emptyList(), failed = null))
        }
        val art = FixtureArt.bytes("${FixtureArt.HOST}banner/900001.jpg")!!
        val still = android.graphics.BitmapFactory.decodeByteArray(art, 0, art.size).asImageBitmap()
        val dialogOpen = androidx.compose.runtime.mutableStateOf(false)
        compose.setContent {
            KaeriTheme {
                if (dialogOpen.value && dialog != null) app.kaeri.ui.RoomNameDialog(dialog, onSave = {}, onDismiss = {})
                CompositionLocalProvider(LocalAppStore provides store, LocalRoomClock provides RoomClock({ now }, ticks = false)) {
                    if (around) {
                        app.kaeri.player.ui.room.RoomAround(
                            store.room,
                            inRoom = true,
                            sideways = !upright,
                            roomOpen = roomOpen,
                            positionS = pos,
                            controls = controls,
                            player = { m -> Image(still, null, m, contentScale = ContentScale.Crop) },
                            panel = panel,
                        )
                    } else RoomPhone(
                        store.room,
                        full = full,
                        positionS = pos,
                        controls = controls,
                        video = { m -> Image(still, null, m, contentScale = ContentScale.Crop) },
                        panel = panel,
                        opened = opened,
                        invited = invited,
                    )
                }
            }
        }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        then()
        compose.waitForIdle()
        val path = "${roborazziSystemPropertyOutputDirectory()}/room-$name.png"
        if (dialog != null) return dialogShot(dialogOpen, path)
        if (screen) captureScreenRoboImage(path) else compose.onRoot().captureRoboImage(path)
    }

    // The board's eight Android frames.

    @Test
    fun before_play() = shoot(
        "before-play",
        view(beforePlay = true),
        listOf(ada(), mika(), ren(MemberState.LOADING, 4)),
        chat = listOf(said(1u, "Mika", "everyone here?"), said(2u, "Ren", "two minutes, making tea"), said(3u, "Ada", "ready when you are", you = true)),
        panel = { m -> BeforePlayPanel(started = false, modifier = m) {} },
    )

    @Test
    fun watching() = shoot("watching", view(), three)

    /** Hide chat in rooms: the people and the room's own lines stay; what people said and the field go. */
    @Test
    fun hide_chat() = shoot(
        "hide-chat",
        view(),
        three,
        chat = talk + RoomChatLine(6u, "Ren", false, RoomChatBody.Room(app.kaeri.engine.model.RoomMessage(app.kaeri.engine.model.RoomMessageKind.Joined("Ren"), "Ren joined")), false),
        hideChat = true,
    )

    // The room's panels over the full picture: a phone held sideways, and a tablet.

    @Test
    @Config(qualifiers = PlayerShots.PHONE_LANDSCAPE)
    fun sideways_no_source() = shoot("sideways-no-source", view(), listOf(ada(MemberState.NO_SOURCE), mika(), ren()), around = true, controls = false, panel = { m -> NoSourcePanel("9", m) })

    @Test
    @Config(qualifiers = PlayerShots.PHONE_LANDSCAPE)
    fun sideways_before_play() = shoot("sideways-before-play", view(beforePlay = true), listOf(ada(), mika(), ren(MemberState.LOADING, 4)), around = true, controls = false, panel = { m -> BeforePlayPanel(started = false, modifier = m) {} })

    @Test
    @Config(qualifiers = PlayerShots.PHONE_LANDSCAPE)
    fun sideways_you_loading() = shoot(
        "sideways-you-loading",
        view(listOf(PausedFor(id = "ada", name = "Ada", you = true, reason = WaitReason.LOADING, sinceMs = ago(7))), playing = false),
        listOf(ada(MemberState.LOADING), mika(), ren()),
        around = true,
        controls = false,
        panel = { m -> LoadingPanel(7, canDontWait = false, modifier = m) },
    )

    @Test
    @Config(qualifiers = TABLET)
    fun tablet_no_source() = shoot("tablet-no-source", view(), listOf(ada(MemberState.NO_SOURCE), mika(), ren()), around = true, controls = false, panel = { m -> NoSourcePanel("9", m) })

    @Test
    @Config(qualifiers = TABLET)
    fun tablet_room_open() = shoot("tablet-room-open", view(), three, around = true, controls = false, roomOpen = true)

    // A tablet held upright has the phone's upright room, until a tablet layout is drawn.
    @Test
    @Config(qualifiers = TABLET_PORTRAIT)
    fun tablet_upright() = shoot("tablet-upright", view(), three, around = true, upright = true, controls = false)

    // Sideways, Watch together in the chrome opens every room control beside the picture.
    @Test
    @Config(qualifiers = PlayerShots.PHONE_LANDSCAPE)
    fun sideways_room_open() = shoot("sideways-room-open", view(), three, around = true, controls = false, roomOpen = true)

    @Test
    @Config(qualifiers = TABLET)
    fun tablet_paused_for_ren() = shoot("tablet-paused-for-ren", view(waitRen(6), playing = false), listOf(ada(), mika(), ren(MemberState.LOADING, 6)), around = true, controls = false)

    @Test
    fun paused_for_ren() = shoot("paused-for-ren", view(waitRen(6), playing = false), listOf(ada(), mika(), ren(MemberState.LOADING, 6)))

    /** Ren seeking after a jump: the room waits with the seeking line. */
    @Test
    fun paused_for_ren_seeking() = shoot("paused-for-ren-seeking", view(waitRen(4, WaitReason.SEEKING), playing = false), listOf(ada(), mika(), ren(MemberState.BUFFERING, 4)))

    @Test
    fun twenty_seconds() = shoot("twenty-seconds", view(waitRen(20), canCarryOn = true, playing = false), listOf(ada(), mika(), ren(MemberState.LOADING, 20)))

    @Test
    fun more_menu() = shoot("more-menu", view(), three, opened = RoomOpen.Menu, screen = true)

    @Test
    fun leave_asks() = shoot("leave-asks", view(), three, opened = RoomOpen.Leave, screen = true)

    @Test
    @Config(qualifiers = PlayerShots.PHONE_LANDSCAPE)
    fun sideways_buffering() = shoot("sideways-buffering", view(waitRen(3, WaitReason.BUFFERING), playing = false), listOf(ada(), mika(), ren(MemberState.BUFFERING, 3)), full = true, controls = false)

    @Test
    @Config(qualifiers = PlayerShots.PHONE_LANDSCAPE)
    fun sideways_twenty_seconds() = shoot("sideways-twenty-seconds", view(waitRen(20), canCarryOn = true, playing = false), listOf(ada(), mika(), ren(MemberState.LOADING, 20)), full = true)

    // Every other state the board names for every platform.

    @Test
    fun invited() = shoot(
        "invited",
        view(),
        listOf(mika(), ren()),
        invited = RoomInvited("https://kaeri.app/r#v1.Q2m4xR9dK7tWbH3nPzL8sYe", "Mika", "Natsukaze Relay", "9", listOf("Mika", "Ren")),
        panel = { m -> InvitedPanel("Natsukaze Relay", "Episode 9 · The Long Leg", m) },
    )

    // The invite over a solo player held sideways: Join and Not now are a scroll away, not cut off.
    @Test
    @Config(qualifiers = PlayerShots.PHONE_LANDSCAPE)
    fun invited_sideways() = shoot(
        "invited-sideways",
        view(),
        listOf(mika(), ren()),
        invited = RoomInvited("https://kaeri.app/r#v1.Q2m4xR9dK7tWbH3nPzL8sYe", "Mika", "Natsukaze Relay", "9", listOf("Mika", "Ren")),
        panel = { m -> InvitedPanel("Natsukaze Relay", "Episode 9 · The Long Leg", m) },
        then = { compose.onNodeWithText(app.kaeri.store.room.RoomCopy(compose.activity).JOIN).performScrollTo().assertIsDisplayed() },
    )

    @Test
    fun invited_over_cap() = shoot(
        "invited-over-cap",
        view(),
        listOf("Mika", "Ren", "Sora", "Kenji", "Noa", "Yui", "Taro", "Hana", "Kai", "Rio").map { RoomMember(it.lowercase(), it, false, MemberState.WATCHING) },
        invited = RoomInvited("https://kaeri.app/r#v1.Q2m4xR9dK7tWbH3nPzL8sYe", "Mika", "Natsukaze Relay", "9", listOf("Mika", "Ren", "Sora", "Kenji", "Noa", "Yui", "Taro", "Hana", "Kai", "Rio")),
        panel = { m -> InvitedPanel("Natsukaze Relay", "Episode 9 · The Long Leg", m) },
    )

    @Test
    fun six_people() = shoot(
        "six-people",
        view(),
        three + listOf(
            RoomMember("sora", "Sora", false, MemberState.WATCHING),
            RoomMember("kenji", "Kenji", false, MemberState.PLAYER_CLOSED),
            RoomMember("noa", "Noa", false, MemberState.RECONNECTING),
        ),
    )

    @Test
    fun everyone() = shoot(
        "everyone",
        view(),
        three + listOf(
            RoomMember("sora", "Sora", false, MemberState.WATCHING),
            RoomMember("kenji", "Kenji", false, MemberState.PLAYER_CLOSED),
            RoomMember("noa", "Noa", false, MemberState.RECONNECTING),
        ),
        opened = RoomOpen.Everyone,
        screen = true,
    )

    @Test
    fun paused_by_mika() = shoot(
        "paused-by-mika",
        view(playing = false).copy(pausedBy = "Mika"),
        listOf(ada(MemberState.PAUSED), mika(MemberState.PAUSED).copy(pausedRoom = true), ren(MemberState.PAUSED)),
    )

    @Test
    fun ren_behind() = shoot("ren-behind", view(), listOf(ada(), mika(), ren(MemberState.BEHIND, behind = 4f)))

    @Test
    fun you_loading() = shoot(
        "you-loading",
        view(listOf(PausedFor(id = "ada", name = "Ada", you = true, reason = WaitReason.LOADING, sinceMs = ago(5))), playing = false).copy(canDontWait = true),
        listOf(ada(MemberState.LOADING).copy(sinceMs = ago(5)), mika(), ren()),
        panel = { m -> LoadingPanel(5, canDontWait = true, modifier = m) },
    )

    @Test
    fun no_source() = shoot(
        "no-source",
        view(),
        listOf(ada(MemberState.NO_SOURCE), mika(), ren()),
        panel = { m -> NoSourcePanel("9", m) },
    )

    @Test
    fun choosing() = shoot(
        "choosing",
        view(),
        listOf(ada(MemberState.CHOOSING), mika(), ren()),
        panel = { m -> ChoosingPanel("9", listOf(RoomSourceChoice("Local files", "1080p · 1.2 GB"), RoomSourceChoice("night-index", "720p · 640 MB")), 0, m) },
    )

    @Test
    fun ren_other_episode() = shoot("ren-other-episode", view(), listOf(ada(), mika(), ren(MemberState.OTHER_EPISODE).copy(episode = RoomEpisode(900001u, "8"))))

    @Test
    fun reconnecting() = shoot("reconnecting", view(connection = RoomConnection.Reconnecting(0u)), three)

    @Test
    fun relay_down() = shoot(
        "relay-down",
        view(relays = listOf(relays[0], relays[1].copy(healthy = false, rttMs = null), relays[2])),
        three,
    )

    @Test
    fun go_along() = shoot(
        "go-along",
        view(),
        listOf(ada(), ren(), RoomMember("taro", "Taro", false, MemberState.WATCHING), mika(MemberState.LEFT).copy(sinceMs = ago(1))),
        offer = RoomMoveOffer("offer-1", "Mika", listOf("Ren"), "Natsukaze Relay", "9", now + 60_000),
    )

    @Test
    fun after_move() = shoot(
        "after-move",
        view().copy(moved = RoomMoved("Mika", listOf("Ada", "Ren"))),
        listOf(RoomMember("taro", "Taro", true, MemberState.WATCHING), ren(MemberState.LEFT, 1), RoomMember("ada", "Ada", false, MemberState.LEFT, sinceMs = ago(1))),
    )

    @Test
    fun invite_sheet() = shoot("invite", view(), three, opened = RoomOpen.Invite, screen = true)

    @Test
    fun details_sheet() = shoot(
        "details",
        view(relays = listOf(relays[0], relays[1].copy(healthy = false, rttMs = null), relays[2])),
        three,
        opened = RoomOpen.Details,
        screen = true,
    )

    @Test
    fun edit_relays_sheet() = shoot("edit-relays", view(), three, opened = RoomOpen.EditRelays, screen = true)

    @Test
    fun move_sheet() = shoot("move", view(), three, opened = RoomOpen.Move, screen = true)

    @Test
    fun room_bar() {
        val store = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        compose.runOnUiThread { store.room.show(view(waitRen(6), playing = false), listOf(ada(), mika(), ren(MemberState.LOADING, 6))) }
        val art = FixtureArt.bytes("${FixtureArt.HOST}banner/900001.jpg")!!
        val still = android.graphics.BitmapFactory.decodeByteArray(art, 0, art.size).asImageBitmap()
        compose.setContent {
            KaeriTheme {
                CompositionLocalProvider(LocalAppStore provides store, LocalRoomClock provides RoomClock({ now }, ticks = false)) {
                    androidx.compose.foundation.layout.Box(
                        Modifier.fillMaxSize().background(app.kaeri.design.ObiSilk.Ground).padding(start = 12.dp, end = 12.dp, bottom = 96.dp),
                        contentAlignment = androidx.compose.ui.Alignment.BottomCenter,
                    ) {
                        RoomBar(store.room, pos, still = { m -> Image(still, null, m, contentScale = ContentScale.Crop) })
                    }
                }
            }
        }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/room-bar.png")
    }

    private companion object {
        /** A 10-inch tablet held sideways. */
        const val TABLET = "w1280dp-h800dp-land-xhdpi"

        /** The same tablet held upright. */
        const val TABLET_PORTRAIT = "w800dp-h1280dp-port-xhdpi"
    }

    // Your name in rooms (board: room-name, Android phone). You are the Android phone, no name set.

    private val unnamed = app.kaeri.store.room.RoomName(null, "Android phone")
    private val named = app.kaeri.store.room.RoomName("Ada", "Android phone")
    private fun me(name: String = "Android phone") = RoomMember("me", name, you = true, state = MemberState.WATCHING)
    private val firstTalk = listOf(said(1u, "Mika", "everyone here?"), said(2u, "Ren", "yes, go"))
    private fun room(kind: app.kaeri.engine.model.RoomMessageKind, text: String, id: ULong) =
        RoomChatLine(id, "", false, RoomChatBody.Room(app.kaeri.engine.model.RoomMessage(kind, text)), false)
    /** Your own face, as TalkBack finds it: "Android phone, you, Watching". */
    private fun ownFace() = compose.onNodeWithContentDescription("Android phone, ", substring = true)

    /** Opens the dialog, lets its window show, takes the screen, and closes it so the test can end. */
    private fun dialogShot(open: androidx.compose.runtime.MutableState<Boolean>, path: String) {
        compose.runOnUiThread { open.value = true }
        repeat(10) {
            compose.mainClock.advanceTimeByFrame()
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        }
        compose.mainClock.advanceTimeBy(1_000)
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        captureScreenRoboImage(path)
        compose.runOnUiThread { open.value = false }
        compose.mainClock.advanceTimeBy(1_000)
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
    }

    /** First room: your face reads You; the local line names Android phone, with Set a name. */
    @Test
    fun name_first_time() = shoot("name-first-time", view(nameChosen = false), listOf(me(), mika(), ren()), chat = firstTalk, yourName = unnamed)

    /** First room on a tablet, the room beside the picture: the same local line and Set a name. */
    @Test
    @Config(qualifiers = TABLET)
    fun tablet_name_first_time() = shoot(
        "tablet-name-first-time",
        view(nameChosen = false),
        listOf(me(), mika(), ren()),
        chat = firstTalk + said(3u, "Mika", "the bridge scene again"),
        yourName = unnamed,
        around = true,
        controls = false,
        roomOpen = true,
    )

    /** First room with more said since: where the local line sits once the chat has moved on. */
    @Test
    fun name_first_time_later() = shoot(
        "name-first-time-later",
        view(nameChosen = false),
        listOf(me(), mika(), ren()),
        chat = firstTalk + said(3u, "Mika", "the bridge scene again") + said(4u, "Ren", "every week"),
        yourName = unnamed,
    )

    /** ⋮: Change your name… after Copy invite link. */
    @Test
    fun name_menu() = shoot("name-menu", view(nameChosen = false), listOf(me(), mika(), ren()), chat = firstTalk, yourName = unnamed, opened = RoomOpen.Menu, screen = true)

    /** A long press on your own face: your whole name over Change your name…. */
    @Test
    fun name_own_face_held() = shoot(
        "name-own-face-held",
        view(nameChosen = false),
        listOf(me(), mika(), ren()),
        chat = firstTalk,
        yourName = unnamed,
        screen = true,
        then = { ownFace().performTouchInput { longClick() } },
    )

    // The dialog's three frames, over the room. On a phone-sized window Robolectric's Compose clock
    // never goes idle once an Android dialog with the platform's width is open (focused or not; the
    // emulator's 420 dpi phone settles at once), so the dialog opens last and the screen is taken
    // without waiting for idle. Each opens with what the board shows typed.

    /** A tap on your own face opens the dialog: Ada in the field, 3 / 24. */
    @Test
    fun name_editing() = shoot("name-editing", view(nameChosen = false), listOf(me(), mika(), ren()), chat = firstTalk, yourName = unnamed, dialog = app.kaeri.store.room.RoomName("Ada", "Android phone"))

    /** Empty: the kind of device as the placeholder, and the line saying what empty means. */
    @Test
    fun name_editing_empty() = shoot("name-editing-empty", view(nameChosen = false), listOf(me(), mika(), ren()), chat = firstTalk, yourName = unnamed, dialog = unnamed)

    /** At the limit: the engine's cut leaves 24 of a longer paste; the counter reads 24 / 24. */
    @Test
    fun name_editing_24() = shoot(
        "name-editing-24",
        view(nameChosen = false),
        listOf(me(), mika(), ren()),
        chat = firstTalk,
        yourName = unnamed,
        dialog = app.kaeri.store.room.RoomName(app.kaeri.store.room.RoomNames.clean("Ada from the third floor, flat 3"), "Android phone"),
    )


    /** After Save: the local line has gone; "You're now Ada" in the chat; the others see Ada. */
    @Test
    fun name_after_save() = shoot(
        "name-after-save",
        view(nameChosen = true),
        listOf(me("Ada"), mika(), ren()),
        chat = firstTalk + room(app.kaeri.engine.model.RoomMessageKind.YouRenamed("Ada"), "You're now Ada", 3u),
        yourName = named,
    )

    /** Someone else renamed: "Mac is now Sora" in the chat, their face and name in place. */
    @Test
    fun name_other_renamed() = shoot(
        "name-other-renamed",
        view(),
        listOf(ada(), mika(), RoomMember("sora", "Sora", false, MemberState.WATCHING)),
        chat = firstTalk + room(app.kaeri.engine.model.RoomMessageKind.NameChanged("Mac", "Sora"), "Mac is now Sora", 3u) + said(4u, "Sora", "better"),
        yourName = app.kaeri.store.room.RoomName("Ada", "Android phone"),
    )

    /** Invited: "Others see you as Android phone" with Change, under Join and Not now. */
    @Test
    fun name_invited() = shoot(
        "name-invited",
        view(),
        listOf(mika(), ren()),
        invited = RoomInvited("https://kaeri.app/r#v1.Q2m4xR9dK7tWbH3nPzL8sYe", "Mika", "Natsukaze Relay", "9", listOf("Mika", "Ren")),
        panel = { m -> InvitedPanel("Natsukaze Relay", "Episode 9 · The Long Leg", m) },
        yourName = unnamed,
    )

    /** An invite made with no name set carries none: "You're invited". */
    @Test
    fun name_invited_no_name() = shoot(
        "name-invited-no-name",
        view(),
        listOf(mika(), ren()),
        invited = RoomInvited("https://kaeri.app/r#v1.Q2m4xR9dK7tWbH3nPzL8sYe", null, "Natsukaze Relay", "9", listOf("Mika", "Ren")),
        panel = { m -> InvitedPanel("Natsukaze Relay", "Episode 9 · The Long Leg", m) },
        yourName = named,
    )

    // A long show at any font scale (F105) and the bar's room glyph in every state (F111).
    private val longTitle = "The Paper Balloon Lighthouse Keeper and the Letters of the Seven Winds"
    private fun longView(waiting: List<PausedFor> = emptyList(), playing: Boolean = true) =
        view(waiting, playing = playing).copy(roomEpisode = RoomEpisodeInfo(900001u, "9", longTitle, "The Long Leg", null, null))

    @Test
    fun b061_header_long() = shoot("b061-header-long", longView(), three)

    @Test
    fun b061_header() = shoot("b061-header", view(), three)

    private fun bar(name: String, v: RoomView, members: List<RoomMember>) {
        val store = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        compose.runOnUiThread { store.room.show(v, members) }
        val art = FixtureArt.bytes("${FixtureArt.HOST}banner/900001.jpg")!!
        val still = android.graphics.BitmapFactory.decodeByteArray(art, 0, art.size).asImageBitmap()
        compose.setContent {
            KaeriTheme {
                CompositionLocalProvider(LocalAppStore provides store, LocalRoomClock provides RoomClock({ now }, ticks = false)) {
                    androidx.compose.foundation.layout.Box(
                        Modifier.fillMaxSize().background(app.kaeri.design.ObiSilk.Ground).padding(start = 12.dp, end = 12.dp, bottom = 96.dp),
                        contentAlignment = androidx.compose.ui.Alignment.BottomCenter,
                    ) {
                        RoomBar(store.room, pos, still = { m -> Image(still, null, m, contentScale = ContentScale.Crop) })
                    }
                }
            }
        }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        compose.onRoot().captureRoboImage("${roborazziSystemPropertyOutputDirectory()}/$name.png")
    }

    @Test
    fun b061_bar_playing() = bar("b061-bar-playing", view(), three)

    @Test
    fun b061_bar_paused() = bar("b061-bar-paused", view(waitRen(6), playing = false), listOf(ada(), mika(), ren(MemberState.LOADING, 6)))

    @Test
    fun b061_bar_playing_long() = bar("b061-bar-playing-long", longView(), three)

    @Test
    fun b061_bar_paused_long() = bar("b061-bar-paused-long", longView(waitRen(6), playing = false), listOf(ada(), mika(), ren(MemberState.LOADING, 6)))
}
