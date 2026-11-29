// A cast and Play on TV in the system's media controls while the show is private: "Playing in
// Kaeri", with no show, episode or art, and back to the show once it is no longer held.

package app.kaeri.app

import app.kaeri.app.tv.CastSessionPlayer
import app.kaeri.app.tv.TvSessionPlayer
import app.kaeri.engine.ffi.FfiCastCard
import app.kaeri.engine.ffi.FfiCastRouteHint
import app.kaeri.engine.ffi.FfiCastRow
import app.kaeri.engine.ffi.FfiLinkPhase
import app.kaeri.engine.ffi.FfiNowCard
import app.kaeri.engine.ffi.FfiRemoteCard
import app.kaeri.engine.ffi.FfiScreen
import app.kaeri.engine.ffi.FfiTvCommand
import app.kaeri.engine.ffi.FfiVolumeControl
import app.kaeri.i18n.Strings
import app.kaeri.store.CastLink
import app.kaeri.store.CastModel
import app.kaeri.store.CastStage
import app.kaeri.store.TvPlayRequest
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class CastPrivacyTest {
    private val context = RuntimeEnvironment.getApplication()

    private val now = FfiNowCard(
        id = 900001u, title = "The Lantern Road", episode = "7", episodeLine = "Episode 7", loading = false, // i18n-skip
        position = 120.0, duration = 1420.0, paused = false, speed = 1.0, volume = 40.0, audio = emptyList(),
        subtitles = emptyList(), subtitlesOff = false, skip = null,
    )

    private val card = FfiCastCard(
        card = FfiRemoteCard(
            tvName = "Living room", phase = FfiLinkPhase.CONNECTED, phaseLine = null, screen = FfiScreen.Player, // i18n-skip
            now = now, rev = 1u, over = false, reached = true,
        ),
        volumeControl = FfiVolumeControl.LEVEL, muted = false, notice = null, waiting = null, reconnecting = false,
        note = null, canMute = true,
    )

    private class Link(private var card: FfiCastCard) : CastLink {
        override val tvName = "Living room" // i18n-skip
        val cards = Channel<FfiCastCard?>(Channel.UNLIMITED)
        override fun card() = card
        override suspend fun nextCard(): FfiCastCard? = cards.receive()?.also { card = it }
        override fun command(command: FfiTvCommand) {}
        override fun playHere(): Double? = null
        override fun playNext() {}
        override fun cancelNext() {}
        override fun undoSkip() {}
        override fun tryAgain(): Boolean = false
        override fun stop() {}
    }

    @Test
    fun aPrivateCastShowsNoShowInTheSystemsControlsAndFollowsTheModeAtOnce() = runTest {
        val cast = CastModel(CoroutineScope(StandardTestDispatcher(testScheduler)), clock = { 0L })
        val link = Link(card)
        cast.starter = { _, _ -> link }
        val row = FfiCastRow(
            key = "cast:fixture-living", name = "Living room", model = "Chromecast", address = "127.0.0.2", // i18n-skip
            routeHint = FfiCastRouteHint.THROUGH_THIS_DEVICE,
        )
        cast.cast(row, TvPlayRequest(id = 900001u, title = "The Lantern Road", episode = "7", from = null, fromPlayer = true)) // i18n-skip
        link.cards.send(card)
        advanceUntilIdle()
        assertEquals(CastStage.Playing, cast.shown.value?.stage)

        var private = true
        val player = CastSessionPlayer(context, cast, hides = { private })
        val words = Strings.nowPlayingPrivate(context)
        assertEquals(words, player.mediaMetadata.title?.toString())
        assertNull("no episode", player.mediaMetadata.artist)
        assertNull("no art", player.mediaMetadata.artworkUri)
        assertEquals("private", player.currentMediaItem?.mediaId) // i18n-skip

        // Private mode off mid-cast: the show is back as soon as the player is told.
        private = false
        player.changed()
        assertEquals("The Lantern Road", player.mediaMetadata.title?.toString()) // i18n-skip
        assertTrue(player.currentMediaItem?.mediaId?.startsWith("900001") == true)
        player.release()
    }

    @Test
    fun aPrivatePlayOnTvShowsNoShowInTheSystemsControls() {
        val words = Strings.nowPlayingPrivate(context)
        val held = TvSessionPlayer.metadata(context, now, "Living room", privately = true) // i18n-skip
        assertEquals(words, held.title?.toString())
        assertNull(held.artist)
        assertNull(held.subtitle)
        val open = TvSessionPlayer.metadata(context, now, "Living room", privately = false) // i18n-skip
        assertEquals("The Lantern Road", open.title?.toString()) // i18n-skip
    }
}
