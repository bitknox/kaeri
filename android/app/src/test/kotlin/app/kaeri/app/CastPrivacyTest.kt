// A cast and Play on TV in the system's media controls while the show is private: "Playing in
// Kaeri", with no show, episode or art, and back to the show once it is no longer held.

package app.kaeri.app

import app.kaeri.app.tv.CastSessionPlayer
import app.kaeri.app.tv.PrivateNowPlaying
import app.kaeri.app.tv.TvSessionPlayer
import app.kaeri.engine.ffi.FfiNowCard
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.PrivateTitle
import app.kaeri.store.AppStore
import app.kaeri.i18n.Strings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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

    @Test
    fun aPrivateCastShowsNoShowInTheSystemsControls() {
        val words = Strings.nowPlayingPrivate(context)
        val casting = Strings.castNotificationLine(context, "Living room") // i18n-skip
        val held = CastSessionPlayer.metadata(context, now, "Episode 7", casting, "https://art.example/cover.jpg", privately = true) // i18n-skip
        assertEquals(words, held.title?.toString())
        assertNull("no episode", held.artist)
        assertNull("no art", held.artworkUri)
        assertEquals("the TV it casts to, not the show", casting, held.description?.toString())
        assertEquals("private", CastSessionPlayer.mediaId(now, privately = true)) // i18n-skip

        // Private mode off: the show is back.
        val open = CastSessionPlayer.metadata(context, now, "Episode 7", casting, "https://art.example/cover.jpg", privately = false) // i18n-skip
        assertEquals("The Lantern Road", open.title?.toString()) // i18n-skip
        assertEquals("900001-7", CastSessionPlayer.mediaId(now, privately = false)) // i18n-skip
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

    // What both services hand their session player and follow, on the privacy the engine says.
    // The services' own wiring needs a cast or a TV on a media session, which the JVM can't run.
    @Test
    fun theSessionsFollowPrivateModeAndAShowsOwnFlagAtOnce() {
        val store = AppStore(CoroutineScope(Dispatchers.Unconfined), artworkWithoutEngine = { null })
        val hides = PrivateNowPlaying.hides(store.privacy)
        var refreshed = 0
        PrivateNowPlaying.follow(CoroutineScope(Dispatchers.Unconfined), store.privacy) { refreshed += 1 }
        val first = refreshed
        assertFalse(hides(now.id))

        store.apply(Event.Private(true))
        assertTrue("private mode hides the show", hides(now.id))
        assertTrue("and the controls refresh at once", refreshed > first)

        store.apply(Event.Private(false))
        assertFalse(hides(now.id))
        val beforeFlag = refreshed
        store.apply(Event.AlwaysPrivate(PrivateTitle.Show(now.id), true))
        assertTrue("an always-private show stays hidden with the mode off", hides(now.id))
        assertTrue(refreshed > beforeFlag)
        assertFalse("another show is not", hides(900002u))
    }
}
