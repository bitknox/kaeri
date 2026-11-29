// A cast and Play on TV in the system's media controls while the show is private: "Playing in
// Kaeri", with no show, episode or art, and back to the show once it is no longer held.

package app.kaeri.app

import app.kaeri.app.tv.CastSessionPlayer
import app.kaeri.app.tv.TvSessionPlayer
import app.kaeri.engine.ffi.FfiNowCard
import app.kaeri.i18n.Strings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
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
}
