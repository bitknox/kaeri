// What the system's media controls show for a cast or Play on TV while the show is private:
// "Playing in Kaeri", with no show, episode or art, on the notification, the lock screen and
// Bluetooth alike, as for local playback. The controls keep working.

package app.kaeri.app.tv

import android.content.Context
import androidx.media3.common.MediaMetadata
import app.kaeri.engine.core.AnilistId
import app.kaeri.engine.model.PrivateTitle
import app.kaeri.i18n.Strings
import app.kaeri.store.PrivacyModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

internal object PrivateNowPlaying {
    /** The media id a private item goes by, so not even the id names the show. */
    const val MEDIA_ID = "private" // i18n-skip

    /** "Playing in Kaeri", and [line] under it when it doesn't name the show. */
    fun metadata(context: Context, line: String? = null): MediaMetadata {
        val words = Strings.nowPlayingPrivate(context)
        return MediaMetadata.Builder()
            .setTitle(words)
            .setDisplayTitle(words)
            .apply { line?.let { setDescription(it).setStation(it) } }
            .setMediaType(MediaMetadata.MEDIA_TYPE_VIDEO)
            .build()
    }

    /** Whether [privacy] holds the show [id] off the system's surfaces now. */
    fun hides(privacy: PrivacyModel): (AnilistId) -> Boolean = { privacy.holds(PrivateTitle.Show(it)) }

    /** Private mode turned on or off, or a show's own flag changed: [changed] at once. */
    fun follow(scope: CoroutineScope, privacy: PrivacyModel, changed: () -> Unit) {
        scope.launch { combine(privacy.on, privacy.always, privacy.kept) { _, _, _ -> }.collect { changed() } }
    }
}
