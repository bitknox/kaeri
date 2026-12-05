package app.kaeri.ui

import android.view.ViewGroup
import org.robolectric.RuntimeEnvironment
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import app.kaeri.testkit.captureRoboImage
import app.kaeri.testkit.captureScreenRoboImage
import com.github.takahirom.roborazzi.roborazziSystemPropertyOutputDirectory
import java.time.Clock
import java.time.ZoneId
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import org.junit.After
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import app.kaeri.design.KaeriTheme
import app.kaeri.engine.model.DeviceCodePrompt
import app.kaeri.engine.model.DownloadRow
import app.kaeri.engine.model.DownloadState
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.InviteEndReason
import app.kaeri.engine.model.InviteEnded
import app.kaeri.engine.model.InviteLinkView
import app.kaeri.engine.model.InvitePreview
import app.kaeri.engine.model.InviteUseRow
import app.kaeri.engine.model.StoreInviteRow
import app.kaeri.engine.model.InvitedStore
import app.kaeri.engine.model.ProviderOrigin
import app.kaeri.engine.model.ProviderRow
import app.kaeri.engine.model.ProviderUpdate
import app.kaeri.engine.model.ProxyStatus
import app.kaeri.engine.model.ProxyView
import app.kaeri.engine.model.Release
import app.kaeri.engine.model.ReleaseAsset
import app.kaeri.engine.model.SettingKey
import app.kaeri.engine.model.SettingRow
import app.kaeri.engine.model.TorrentView
import app.kaeri.engine.model.StorePluginRow
import app.kaeri.engine.model.StorePluginStatus
import app.kaeri.engine.model.StoreRow
import app.kaeri.engine.model.StoreState
import app.kaeri.engine.model.UpdateStatus
import app.kaeri.store.ApkFacts
import app.kaeri.store.AppClock
import app.kaeri.store.AppStore
import app.kaeri.store.HAS_TESTING_ENGINE
import app.kaeri.store.TorrentWords
import app.kaeri.store.UpdateFiles
import app.kaeri.store.UpdateHost
import app.kaeri.store.UpdateOffer
import app.kaeri.store.UpdateState
import app.kaeri.testkit.FixtureArt
import app.kaeri.testkit.Scene

/**
 * Settings and what it opens, drawn on the JVM the way [BoardShots] draws the browse screens:
 * a recorded scene replayed into the app's own store, at each board's size, the page opened by its
 * route, and a menu or a sheet opened by tapping what opens it.
 */
@OptIn(com.github.takahirom.roborazzi.ExperimentalRoborazziApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36])
class SettingsShots {
    private val context = RuntimeEnvironment.getApplication()
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    @Before
    fun setUp() {
        assumeTrue(HAS_TESTING_ENGINE)
    }

    @After
    fun tearDown() {
        scope.cancel()
        AppClock.clock = Clock.systemDefaultZone()
    }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings() = shoot("phone-settings", settingsRoute(null))

    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_playback() = shoot("phone-settings-playback", settingsRoute(SettingsPane.Playback))

    /** Watch together's Relays: the list for new rooms with one of your own, the spares, Restore the defaults. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_relays() = shoot("phone-settings-relays", ROOM_RELAYS_ROUTE) { store ->
        val defaults = listOf("wss://relay-1.example", "wss://relay-2.example", "wss://relay-3.example") // i18n-skip
        val spares = listOf("wss://relay-4.example", "wss://relay-5.example") // i18n-skip
        store.apply(listOf(Event.RoomRelays(app.kaeri.engine.model.RoomRelaySettings(defaults = defaults, spares = spares, defaultSpares = spares, chosen = defaults + "wss://relay.home.example")))) // i18n-skip
    }

    /** Playback's Watch together group, scrolled to: Hide chat and the Relays row with its count. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_watch_together() = shoot("phone-settings-watch-together", settingsRoute(SettingsPane.Playback), scrollTo = "Relays") { store -> // i18n-skip
        val defaults = listOf("wss://relay-1.example", "wss://relay-2.example", "wss://relay-3.example") // i18n-skip
        store.apply(listOf(Event.RoomRelays(app.kaeri.engine.model.RoomRelaySettings(defaults = defaults, spares = emptyList(), defaultSpares = emptyList(), chosen = emptyList()))))
    }

    /** Watch together's first row, no name set: the kind of device dimmed, then the privacy line. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_room_name() = shoot("phone-settings-room-name", settingsRoute(SettingsPane.Playback), scrollTo = "Relays") { store -> // i18n-skip
        store.apply(listOf(Event.RoomName(app.kaeri.engine.model.RoomNameView(chosen = null, device = "Android phone", max = 24u)))) // i18n-skip
    }

    /** The row tapped: the same dialog as in the room, Ada in the field, over the page. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_room_name_editing() = shoot(
        "phone-settings-room-name-editing",
        settingsRoute(SettingsPane.Playback),
        scrollTo = "Relays", // i18n-skip
        dialog = app.kaeri.store.room.RoomName("Ada", "Android phone"), // i18n-skip
    ) { store ->
        store.apply(listOf(Event.RoomName(app.kaeri.engine.model.RoomNameView(chosen = null, device = "Android phone", max = 24u)))) // i18n-skip
    }

    /**
     * Opens the name dialog, lets its window show, takes the screen, and closes it so the test can
     * end. On a phone-sized window Robolectric's Compose clock never goes idle while an Android
     * dialog with the platform's width is open (the emulator's 420 dpi phone settles at once).
     */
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

    /** A name set: the row shows it in the row's own colour. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_room_name_set() = shoot("phone-settings-room-name-set", settingsRoute(SettingsPane.Playback), scrollTo = "Relays") { store -> // i18n-skip
        store.apply(listOf(Event.RoomName(app.kaeri.engine.model.RoomNameView(chosen = "Ada", device = "Android phone", max = 24u)))) // i18n-skip
    }

    /** General: Title language and Show adult titles, under Titles, as the TV's General has them. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_general() = shoot("phone-settings-general", settingsRoute(SettingsPane.General))

    /** Settings, Hidden titles: what Not interested put away, with a way back for each. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_hidden() = shoot("phone-settings-hidden", settingsRoute(SettingsPane.Hidden)) { store ->
        val hidden = listOf(900002u, 900003u, 900004u).mapNotNull { store.titles[it] }.mapIndexed { i, entry ->
            app.kaeri.engine.model.HiddenTitle(entry = entry, untilAirs = i == 0, hiddenAt = System.currentTimeMillis() / 1000 - (i + 1) * 3 * 86_400L)
        }
        store.apply(listOf(Event.HiddenTitles(hidden)))
    }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_notifications() = shoot("phone-settings-notifications", settingsRoute(SettingsPane.Notifications)) { store ->
        // The week coming up, as the engine lists it for the watching scene's shows.
        val now = AppClock.now().epochSecond
        store.apply(
            listOf(
                Event.UpcomingNotices(
                    app.kaeri.engine.model.UpcomingNotices(
                        enabled = false,
                        generatedAt = now,
                        airings = listOf(
                            app.kaeri.engine.model.UpcomingNotice(
                                900002u, "The Library Above the Clouds", 6u, now + 2 * 86_400 + 11_700,
                                app.kaeri.engine.model.NoticeReason.WATCHING, 4u, coverUrl = coverOf(store, 900002u),
                            ),
                            app.kaeri.engine.model.UpcomingNotice(
                                900006u, "Summer Wind Relay", 9u, now + 6 * 86_400 + 18_000,
                                app.kaeri.engine.model.NoticeReason.SWITCHED_ON, 8u, coverUrl = coverOf(store, 900006u), notifies = true,
                            ),
                        ),
                        overrides = 1u,
                    ),
                ),
            ),
        )
    }

    private fun coverOf(store: AppStore, id: UInt): String? = store.titles[id]?.coverUrl

    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_titles() = shoot("phone-settings-titles", settingsRoute(SettingsPane.General), tap = "Title language")

    /** General › Language: the app's languages, each with its flag beside its name. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_language() = shoot("phone-settings-language", settingsRoute(SettingsPane.General), tap = "Language")

    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_sources() = shoot("phone-settings-sources", settingsRoute(SettingsPane.Sources))

    /** Torrents on and connecting directly: no proxy, so no Proxy check row. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_torrents_direct() = shoot("phone-torrents-direct", settingsRoute(SettingsPane.Sources), then = ::directOn)

    /** A proxy set: Edit proxy and the Proxy check row, passed. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_torrents_edit_proxy_row() = shoot("phone-torrents-edit-proxy-row", settingsRoute(SettingsPane.Sources), then = ::proxyOn)

    @Test
    @Config(qualifiers = PHONE)
    fun phone_torrents_edit_proxy() = shoot("phone-torrents-edit-proxy", settingsRoute(SettingsPane.Sources), then = ::proxyOn, tap = "Edit proxy…")

    @Test
    @Config(qualifiers = PHONE)
    fun phone_torrents_edit_proxy_checking() =
        shoot("phone-torrents-edit-proxy-checking", settingsRoute(SettingsPane.Sources), then = ::proxyOn, tap = "Edit proxy…", thenTap = "Save")

    @Test
    @Config(qualifiers = PHONE)
    fun phone_torrents_edit_proxy_failed() = shoot(
        "phone-torrents-edit-proxy-failed",
        settingsRoute(SettingsPane.Sources),
        then = ::proxyOn,
        tap = "Edit proxy…",
        thenTap = "Save",
        after = { it.apply(listOf(Event.ProxyChecked(ProxyStatus.FAILED))) },
    )

    /** Edit proxy passed its check: saved, the sheet closed, and the snackbar says so. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_torrents_edit_proxy_saved() = shoot(
        "phone-torrents-edit-proxy-saved",
        settingsRoute(SettingsPane.Sources),
        then = ::proxyOn,
        tap = "Edit proxy…",
        thenTap = "Save",
        after = { it.apply(listOf(Event.ProxyChecked(ProxyStatus.PASSED))) },
        check = { compose.onNodeWithText(context.getString(TorrentWords.SAID_PROXY)).assertExists() },
    )

    /** The proxy check failed on the saved proxy: the row says so and offers Check now. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_torrents_check_failed() = shoot(
        "phone-torrents-check-failed",
        settingsRoute(SettingsPane.Sources),
        then = { proxyOn(it); it.apply(listOf(Event.TorrentProxy(ProxyStatus.FAILED))) },
    )

    /** Open link or file: the field for a magnet link, and the file picker beside it. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_open_link() = shoot("phone-open-link", settingsRoute(SettingsPane.Sources), then = { it.opened.openPaste() })

    /** A magnet link opened: "Is this ...?", torrent playback off, so Turn on takes Play's place. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_open_link_confirm() = shoot("phone-open-link-confirm", settingsRoute(SettingsPane.Sources), scene = "link_opened")

    /** Change: the titles the link's name could be. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_open_link_change() = shoot("phone-open-link-change", settingsRoute(SettingsPane.Sources), scene = "link_opened", tap = "Change")

    /** The proxy toggle turned on: the form, its check running and its fields locked. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_torrents_proxy_form_checking() = shoot(
        "phone-torrents-proxy-form-checking",
        settingsRoute(SettingsPane.Sources),
        tap = "Route torrent traffic through a proxy",
        fill = ::proxyTyped,
        thenTap = "Save",
        check = {
            compose.onNodeWithText(context.getString(TorrentWords.CHECKING_PROXY)).assertExists()
            compose.onNodeWithText("Proxy host").assertIsNotEnabled()
        },
    )

    /** The check failed: nothing saved, the form stays open and says why. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_torrents_proxy_form_failed() = shoot(
        "phone-torrents-proxy-form-failed",
        settingsRoute(SettingsPane.Sources),
        tap = "Route torrent traffic through a proxy",
        fill = ::proxyTyped,
        thenTap = "Save",
        after = { it.apply(listOf(Event.ProxyChecked(ProxyStatus.FAILED))) },
        check = { compose.onNodeWithText("Not saved", substring = true).assertExists() },
    )

    /** The proxy form's host and port typed. */
    private fun proxyTyped() {
        compose.onNodeWithText("Proxy host").performTextInput("proxy.example")
        compose.onNodeWithText("Proxy port").performTextInput("1080")
        compose.waitForIdle()
    }

    /** Torrents on, connecting directly. */
    private fun directOn(store: AppStore) {
        val view = store.settings.view.value ?: return
        store.apply(
            listOf(
                Event.Settings(
                    view.copy(
                        rows = view.rows.map { if (it.key == SettingKey.TORRENTS) it.copy(value = "on") else it },
                        sources = view.sources.copy(torrent = true),
                        torrent = TorrentView(null),
                    ),
                ),
                Event.TorrentProxy(ProxyStatus.DIRECT),
            ),
        )
    }

    /** Torrents on, behind a saved SOCKS5 proxy whose check passed. */
    /** [rows] with Use UDP trackers, off, as the engine sends it beside a saved proxy; the recorded scene predates the row. */
    private fun withUdpTrackersRow(rows: List<SettingRow>): List<SettingRow> =
        if (rows.any { it.key == SettingKey.UDP_TRACKERS_WITH_PROXY }) rows
        else rows + rows.first { it.key == SettingKey.TORRENTS }.copy(key = SettingKey.UDP_TRACKERS_WITH_PROXY, value = "off")

    private fun proxyOn(store: AppStore) {
        val view = store.settings.view.value ?: return
        store.apply(
            listOf(
                Event.Settings(
                    view.copy(
                        rows = withUdpTrackersRow(view.rows.map { if (it.key == SettingKey.TORRENTS) it.copy(value = "on") else it }),
                        sources = view.sources.copy(torrent = true),
                        torrent = TorrentView(ProxyView("proxy.example", 1080u, "mika")),
                    ),
                ),
                Event.TorrentProxy(ProxyStatus.PASSED),
            ),
        )
    }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_accounts() = shoot("phone-settings-accounts", settingsRoute(SettingsPane.Accounts))

    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_downloads() = shoot("phone-settings-downloads", settingsRoute(SettingsPane.Downloads))

    @Test
    @Config(qualifiers = PHONE)
    fun phone_first_play_demo_source() = shoot("phone-first-play-demo-source", settingsRoute(SettingsPane.Sources), scene = "demo_only")

    @Test
    @Config(qualifiers = PHONE)
    fun phone_first_play_crash_saved() = shoot("phone-first-play-crash-saved", settingsRoute(SettingsPane.About), scene = "crash_saved")

    @Test
    @Config(qualifiers = PHONE)
    fun phone_first_play_crash_off() = shoot("phone-first-play-crash-off", settingsRoute(SettingsPane.About), scene = "crash_off")

    @Test
    @Config(qualifiers = PHONE)
    fun phone_first_play_report() = shoot("phone-first-play-report", settingsRoute(SettingsPane.About), scene = "crash_saved", tap = "Report a bug", screen = true)

    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_about() = shoot("phone-settings-about", settingsRoute(SettingsPane.About))

    @Test
    @Config(qualifiers = TABLET)
    fun tablet_settings() = shoot("tablet-settings", settingsRoute(SettingsPane.Playback))

    @Test
    @Config(qualifiers = TABLET)
    fun tablet_settings_titles() = shoot("tablet-settings-titles", settingsRoute(SettingsPane.General), tap = "Title language", dismiss = true)

    @Test
    @Config(qualifiers = PHONE)
    fun phone_accounts_signed_out() = shoot("phone-accounts-signed-out", settingsRoute(SettingsPane.Accounts), scene = "fresh")

    @Test
    @Config(qualifiers = PHONE)
    fun phone_kitsu_sheet() = shoot("phone-kitsu-sheet", settingsRoute(SettingsPane.Accounts), scene = "fresh", tap = "Sign in", tapIndex = 2)

    @Test
    @Config(qualifiers = PHONE)
    fun phone_device_code() = shoot("phone-device-code", settingsRoute(SettingsPane.Accounts), scene = "fresh", screen = true) { store ->
        store.apply(listOf(Event.DeviceCode(DeviceCodePrompt(tracker = "trakt", code = "4F2K9QX1", url = "https://trakt.example/activate"))))
    }

    // The audit's states: before an answer, empty, the delete confirmation, tablet widths.

    /** Lawful sources: the Your sources page with a folder-less phone's servers, one matching and one signed out. */
    @Test
    @Config(qualifiers = PHONE)
    fun phone_providers_servers() = shoot("phone-providers-servers", PROVIDERS_ROUTE, scene = "sources_busy")

    @Test
    @Config(qualifiers = PHONE)
    fun phone_licensed() = shoot("phone-licensed", LICENSED_ROUTE, scene = "licensed")

    @Test
    @Config(qualifiers = PHONE)
    fun phone_add_server() = shoot("phone-add-server", ADD_SERVER_ROUTE, scene = "servers")

    @Test
    @Config(qualifiers = PHONE)
    fun phone_providers_empty() = shoot("phone-providers-empty", PROVIDERS_ROUTE) { it.apply(listOf(Event.Providers(emptyList()))) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_providers_unanswered() = shoot("phone-providers-unanswered", PROVIDERS_ROUTE, exclude = { it is Event.Providers })

    @Test
    @Config(qualifiers = PHONE)
    fun phone_stores_unanswered() = shoot("phone-stores-unanswered", STORES_ROUTE, exclude = { it is Event.Stores })

    @Test
    @Config(qualifiers = PHONE)
    fun phone_downloads_empty() = shoot("phone-downloads-empty", DOWNLOADS_ROUTE) { it.apply(listOf(Event.Downloads(emptyList()))) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_downloads_delete() =
        shoot("phone-downloads-delete", DOWNLOADS_ROUTE, tap = "Episode 8", longPress = true, thenTap = "Delete download") {
            it.apply(listOf(Event.Downloads(DOWNLOADS)))
        }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_providers_offline() = shoot("phone-providers-offline", PROVIDERS_ROUTE) {
        it.apply(listOf(Event.Connectivity(offline = true), Event.Providers(PROVIDERS)))
    }

    @Test
    @Config(qualifiers = TABLET)
    fun tablet_providers() = shoot("tablet-providers", PROVIDERS_ROUTE) { it.apply(listOf(Event.Providers(PROVIDERS))) }

    @Test
    @Config(qualifiers = TABLET)
    fun tablet_store() = shoot("tablet-store", storeRoute("hotaru")) { it.apply(listOf(Event.Stores(listOf(HOTARU)))) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_providers() = shoot("phone-providers", PROVIDERS_ROUTE) { it.apply(listOf(Event.Providers(PROVIDERS))) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_providers_reorder() = shoot("phone-providers-reorder", PROVIDERS_ROUTE, tap = "Reorder", byDescription = true, screen = true) {
        it.apply(listOf(Event.Providers(PROVIDERS)))
    }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_provider() = shoot("phone-provider", providerRoute("mukashi")) { it.apply(listOf(Event.Providers(PROVIDERS))) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_store() = shoot("phone-store", storeRoute("hotaru")) { it.apply(listOf(Event.Stores(listOf(HOTARU)))) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_stores() = shoot("phone-stores", STORES_ROUTE) { it.apply(listOf(Event.Stores(listOf(HOTARU)))) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_join_store() = shoot("phone-join-store", settingsRoute(SettingsPane.Sources), screen = true) { store ->
        store.stores.openJoin(INVITE)
        // AndroidJoinStore's preview: who runs it, its four plugins and where each stands here.
        val invited = InvitedStore(INVITE, "Hotaru Plugins", "https://plugins.hotaru.example", "plugins.hotaru.example", "9f3c 1a2b 77de 0c41", alreadyJoined = false, owners = listOf("Ren"), plugins = HOTARU.plugins, deviceLabel = "Android phone")
        store.apply(listOf(Event.StorePreview(InvitePreview.Store(invited))))
    }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_store_invites() = shoot("phone-store-invites", storeRoute("hotaru")) { ownerInvites(it) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_store_invite_sheet() = shoot("phone-store-invite-sheet", storeRoute("hotaru"), tap = "Invite someone…", screen = true) { ownerInvites(it) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_store_invite_uses() = shoot("phone-store-invite-uses", storeRoute("hotaru"), tap = "Invite for Film club", screen = true) { ownerInvites(it) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_store_invite_made() = shoot("phone-store-invite-made", storeRoute("hotaru"), screen = true) { store ->
        ownerInvites(store)
        store.apply(listOf(Event.InviteLink(InviteLinkView("hotaru", "http://127.0.0.1:8787/join/club#key", "Film club", 1_793_000_000L, 5u, 1_793_000_000L))))
    }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_join_group() = shoot("phone-join-group", settingsRoute(SettingsPane.Sources), screen = true) { store ->
        store.stores.openJoin(INVITE)
        val invited = InvitedStore(INVITE, "Hotaru Plugins", "https://plugins.hotaru.example", "plugins.hotaru.example", "9f3c 1a2b 77de 0c41", alreadyJoined = false, owners = listOf("Ren"), plugins = HOTARU.plugins, deviceLabel = "Android phone", namesJoiner = true)
        store.apply(listOf(Event.StorePreview(InvitePreview.Store(invited))))
    }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_join_ended() = shoot("phone-join-ended", settingsRoute(SettingsPane.Sources), screen = true) { store ->
        store.stores.openJoin(INVITE)
        store.apply(listOf(Event.StorePreview(InvitePreview.Failed("This invite was cancelled. Ask Ren for a new one.", "ren@hotaru.example"))))
    }

    private fun ownerInvites(store: AppStore) {
        val owned = HOTARU.copy(owner = true, member = "Ren")
        val club = StoreInviteRow(
            id = "i1", name = "Film club", device = false, expiresAt = 1_793_000_000L, owner = false, used = 2u, max = 5u, until = 1_793_000_000L,
            ended = null, uses = listOf(InviteUseRow("m1", "Aiko", 1_792_000_000L, false), InviteUseRow("m2", "Daichi", 1_792_100_000L, false)),
        )
        val once = StoreInviteRow(id = "i2", name = "Mika", device = false, expiresAt = 1_793_000_000L, owner = false, used = 0u, max = 1u, until = 1_793_000_000L, ended = null, uses = emptyList())
        val done = StoreInviteRow(id = "i3", name = "Poster night", device = false, expiresAt = 1_791_000_000L, owner = false, used = 5u, max = 5u, until = null, ended = InviteEnded(InviteEndReason.USED_UP, 1_791_500_000L), uses = emptyList())
        store.apply(listOf(Event.Stores(listOf(owned)), Event.StoreMembers("hotaru", emptyList(), listOf(club, once), listOf(done), true, null)))
    }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_store_update() = shoot("phone-store-update", storeRoute("hotaru"), tap = "Update") { it.apply(listOf(Event.Stores(listOf(HOTARU)))) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_downloads() = shoot("phone-downloads", DOWNLOADS_ROUTE) { it.apply(listOf(Event.Downloads(DOWNLOADS))) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_about_update() = shoot("phone-settings-about-update", settingsRoute(SettingsPane.About)) { offerUpdate(it) }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_about_downloading() = shoot("phone-settings-about-downloading", settingsRoute(SettingsPane.About)) { store ->
        offerUpdate(store)
        downloadUpdate(store)
    }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_settings_about_failed() = shoot("phone-settings-about-failed", settingsRoute(SettingsPane.About)) { store ->
        offerUpdate(store)
        store.updates.press()
        // A file that is not the release's.
        scope.launch(start = CoroutineStart.UNDISPATCHED) { store.updates.run { _, into, _, _ -> into.parentFile?.mkdirs(); into.writeText("not the release") } }
        val deadline = System.currentTimeMillis() + 5_000
        while (store.updates.state.value !is UpdateState.Failed && System.currentTimeMillis() < deadline) Thread.sleep(10)
    }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_update_allow() = shoot("phone-update-allow", settingsRoute(SettingsPane.About), screen = true) { store ->
        offerUpdate(store, allowed = false)
        store.updates.press()
    }

    @Test
    @Config(qualifiers = PHONE)
    fun phone_update_notice() = shoot("phone-update-notice", DOWNLOADS_ROUTE, screen = true) { store ->
        store.apply(listOf(Event.Downloads(DOWNLOADS)))
        offerUpdate(store)
        downloadUpdate(store)
    }

    /** Android, as the update sees it in a shot: it allows the install, or not, and does nothing. */
    private class ShotHost(private val allowed: Boolean) : UpdateHost {
        override fun canInstall() = allowed
        override fun openInstallSettings(offer: UpdateOffer) {}
        override fun returnedFromSettings() {}
        override fun startDownload(offer: UpdateOffer) = true
        override fun stopDownload() {}
        override fun inspect(file: java.io.File): ApkFacts? = null
        override fun installed() = ApkFacts("app.kaeri.app", 200000099, emptySet())
        override fun install(file: java.io.File, offer: UpdateOffer) {}
        override fun abandonInstall() {}
    }

    /** v0.10.3, as the engine reports it, in a build that installs it. */
    private fun offerUpdate(store: AppStore, allowed: Boolean = true) {
        store.updates.attach(ShotHost(allowed), UpdateFiles(compose.activity.cacheDir.resolve("updates")))
        store.apply(listOf(Event.Update(UpdateStatus.Available(RELEASE, notify = false))))
    }

    /** Update pressed, and the download a third of the way. */
    private fun downloadUpdate(store: AppStore) {
        store.updates.press()
        scope.launch(start = CoroutineStart.UNDISPATCHED) {
            store.updates.run { _, _, expected, progress ->
                progress(expected * 34 / 100, expected)
                awaitCancellation()
            }
        }
        val deadline = System.currentTimeMillis() + 5_000
        while ((store.updates.state.value as? UpdateState.Downloading)?.done == 0L && System.currentTimeMillis() < deadline) Thread.sleep(10)
    }

    /**
     * [scene] replayed into a store, the app drawn with [page] open over Continue, and captured
     * once the art has landed. [tap] taps the node with that text first ([tapIndex] of them), and
     * the whole screen is captured, so a menu's or a sheet's window shows; [dismiss] closes the
     * menu again, for the tablet's column, which follows the row tapped. [then] feeds the store
     * more once the page is up.
     */
    private fun shoot(
        name: String,
        page: String,
        tap: String? = null,
        dismiss: Boolean = false,
        scene: String = "watching",
        tapIndex: Int = 0,
        screen: Boolean = false,
        byDescription: Boolean = false,
        /** Events of the scene left out, as an answer that never came. */
        exclude: (Event) -> Boolean = { false },
        /** Whether [tap] is a long press. */
        longPress: Boolean = false,
        /** What to tap next, in the menu or sheet [tap] opened. */
        thenTap: String? = null,
        /** What the engine says once [thenTap] is tapped. */
        after: (AppStore) -> Unit = {},
        /** What to fill in, in the sheet [tap] opened, before [thenTap]. */
        fill: () -> Unit = {},
        /** What must be on screen before the capture. */
        check: () -> Unit = {},
        /** A row below the fold to scroll to before an untapped capture. */
        scrollTo: String? = null,
        /** The name dialog opened over the page, last: the screen is taken without waiting for idle. */
        dialog: app.kaeri.store.room.RoomName? = null,
        then: (AppStore) -> Unit = {},
    ) {
        val recorded = Scene.named(scene)
        AppClock.clock = Clock.fixed(recorded.recordedAt, ZONE)
        val store = AppStore(scope, clock = { 0L }, artworkWithoutEngine = FixtureArt::bytes)
        val events = recorded.events.filter { replayed(it) && !exclude(it) }
        store.apply(events)

        compose.runOnUiThread { WindowCompat.setDecorFitsSystemWindows(compose.activity.window, false) }
        val dialogOpen = androidx.compose.runtime.mutableStateOf(false)
        compose.setContent {
            KaeriTheme {
                AppRoot(store, Destination.Home, startPage = page)
                if (dialogOpen.value && dialog != null) RoomNameDialog(dialog, onSave = {}, onDismiss = {})
            }
        }
        compose.waitForIdle()
        compose.runOnUiThread { systemBars(compose.activity) }
        store.apply(events)
        awaitArt(store)
        compose.mainClock.advanceTimeBy(3_000)
        compose.waitForIdle()
        val file = "${roborazziSystemPropertyOutputDirectory()}/$name.png"
        compose.runOnUiThread { then(store) }
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        if (tap == null) {
            scrollTo?.let {
                compose.onAllNodesWithText(it)[0].performScrollTo()
                compose.waitForIdle()
            }
            if (dialog != null) return dialogShot(dialogOpen, file)
            if (screen) captureScreenRoboImage(file) else compose.onRoot().captureRoboImage(file)
            return
        }
        compose.waitForIdle()
        val nodes = if (byDescription) compose.onAllNodesWithContentDescription(tap) else compose.onAllNodesWithText(tap, substring = longPress)
        // A row below the fold is scrolled to first, as a thumb would.
        runCatching { nodes[tapIndex].performScrollTo() }
        if (longPress) nodes[tapIndex].performTouchInput { longClick() } else nodes[tapIndex].performClick()
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        fill()
        if (thenTap != null) {
            compose.onAllNodesWithText(thenTap)[0].performClick()
            compose.mainClock.advanceTimeBy(1_000)
            compose.waitForIdle()
            compose.runOnUiThread { after(store) }
            compose.mainClock.advanceTimeBy(1_000)
            compose.waitForIdle()
        }
        check()
        if (dismiss) {
            compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
            compose.mainClock.advanceTimeBy(1_000)
            compose.waitForIdle()
            awaitArt(store)
            compose.onRoot().captureRoboImage(file)
        } else {
            captureScreenRoboImage(file)
        }
    }

    private fun awaitArt(store: AppStore) {
        val deadline = System.currentTimeMillis() + 20_000
        var landed = -1
        var still = System.currentTimeMillis()
        while (System.currentTimeMillis() < deadline) {
            compose.waitForIdle()
            val now = store.artwork.landed.value
            if (now != landed) {
                landed = now
                still = System.currentTimeMillis()
            } else if (System.currentTimeMillis() - still > 500) {
                return
            }
            Thread.sleep(20)
        }
    }

    private fun systemBars(activity: ComponentActivity) {
        val bar = (24 * activity.resources.displayMetrics.density).roundToInt()
        val status = WindowInsetsCompat.Type.statusBars()
        val navigation = WindowInsetsCompat.Type.navigationBars()
        val insets = WindowInsetsCompat.Builder()
            .setInsets(status, Insets.of(0, bar, 0, 0))
            .setInsets(navigation, Insets.of(0, 0, 0, bar))
            .setVisible(status, true)
            .setVisible(navigation, true)
            .build()
        val content = activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
        ViewCompat.dispatchApplyWindowInsets(content, insets)
    }

    private companion object {
        val RELEASE = Release(
            version = "0.10.3",
            publishedAt = 1_792_664_639,
            pageUrl = "https://github.com/bitknox/kaeri/releases/tag/v0.10.3",
            android = ReleaseAsset("kaeri-0.10.3-android-arm64.apk", "https://github.com/bitknox/kaeri/releases/download/v0.10.3/kaeri-0.10.3-android-arm64.apk", "0f".repeat(32), 61_400_000uL),
        )

        const val PHONE = "w412dp-h915dp-port-420dpi"
        const val TABLET = "w1280dp-h800dp-land-xhdpi"
        val ZONE: ZoneId = ZoneId.of("Europe/Copenhagen")

        private fun provider(
            id: String,
            name: String,
            kind: String = "plugin",
            origin: ProviderOrigin = ProviderOrigin.Store("hotaru", "Hotaru Plugins"),
            usable: Boolean = true,
            disabled: Boolean = false,
            update: ProviderUpdate? = null,
            hosts: List<String> = emptyList(),
        ) = ProviderRow(
            id = id, kind = kind, state = if (usable) "ready" else "down", latencyMs = if (usable) 240uL else null,
            lastError = if (usable) null else "timed out", usable = usable && !disabled, heldBack = false, name = name,
            version = if (kind == "plugin") "1.4.0" else null, hosts = hosts, origin = origin, disabled = disabled, update = update,
        )

        const val INVITE = "https://plugins.hotaru.example/join/4kq2v9#9f3c1a2b77de0c41"

        /** The boards' store, AndroidStore's: three plugins installed, one with an update, one to install. */
        val HOTARU = StoreRow(
            id = "hotaru", name = "Hotaru Plugins", url = "https://plugins.hotaru.example", host = "plugins.hotaru.example",
            fingerprint = "9f3c 1a2b 77de 0c41", member = "Mika", owner = false, state = StoreState.Ready, checkedAt = null,
            plugins = listOf(
                StorePluginRow("archive", "Hotaru Open Archive", "2.3.0", listOf("open-archive.hotaru.example", "media.open-archive.hotaru.example"), StorePluginStatus.Installed),
                StorePluginRow("mukashi", "Mukashi Archive", "1.5.0", listOf("mukashi-archive.example", "media2.mukashi-archive.example"), StorePluginStatus.Update("1.4.0", listOf("media2.mukashi-archive.example"))),
                StorePluginRow("kobunko", "Kōbunko Film Library", "0.9.1", listOf("films.kobunko.example"), StorePluginStatus.Installed),
                StorePluginRow("shorts", "Atelier Hotaru Shorts", "1.0.2", listOf("shorts.atelier-hotaru.example"), StorePluginStatus.Available),
            ),
        )

        private fun download(id: Long, title: UInt, name: String, episode: String, state: DownloadState, downloaded: ULong, total: ULong, error: String? = null) =
            DownloadRow(
                id = id, anilistId = title, title = name, episode = episode, state = state,
                fraction = if (total > 0uL) downloaded.toDouble() / total.toDouble() else 0.0,
                downloaded = downloaded, total = total, error = error, path = if (state == DownloadState.DONE) "/files/$id.mkv" else null,
            )

        /** AndroidDownloads' queue, on the fixtures' titles. */
        val DOWNLOADS = listOf(
            download(1, 900001u, "Hoshikuzu", "8", DownloadState.DONE, 1_400_000_000uL, 1_400_000_000uL),
            download(2, 900001u, "Hoshikuzu", "9", DownloadState.ACTIVE, 300_000_000uL, 1_400_000_000uL),
            download(3, 900001u, "Hoshikuzu", "10", DownloadState.QUEUED, 0uL, 0uL),
            download(4, 900002u, "Kumo", "3", DownloadState.DONE, 460_000_000uL, 460_000_000uL),
            download(5, 900002u, "Kumo", "4", DownloadState.FAILED, 130_000_000uL, 480_000_000uL, error = "the source stopped responding at 130 MB"),
            download(6, 900003u, "Tsukiakari", "5", DownloadState.PAUSED, 210_000_000uL, 480_000_000uL),
        )

        /** The boards' sources: four plugins and the built-in torrent source, last. */
        val PROVIDERS = listOf(
            provider("archive", "Hotaru Open Archive", hosts = listOf("open-archive.hotaru.example", "media.open-archive.hotaru.example")),
            provider("mukashi", "Mukashi Archive", hosts = listOf("mukashi-archive.example"), update = ProviderUpdate("1.5.0", listOf("media2.mukashi-archive.example"))),
            provider("machi", "Machi Library Films", origin = ProviderOrigin.ByHand, usable = false, hosts = listOf("films.machi.example")),
            provider("kobunko", "Kōbunko Film Library", disabled = true, hosts = listOf("films.kobunko.example")),
            provider("torrent", "torrent", kind = "torrent", origin = ProviderOrigin.BuiltIn),
        )

        fun replayed(event: Event): Boolean = when (event) {
            is Event.JobStarted, is Event.JobNote, is Event.JobDone, is Event.Toast -> false
            else -> true
        }
    }
}
