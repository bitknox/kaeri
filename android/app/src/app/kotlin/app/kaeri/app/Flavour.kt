// The app flavour's launch: the engine the app ships, in the sandbox, on the real AniList.

package app.kaeri.app

import android.content.Context
import android.content.Intent
import app.kaeri.app.tv.NsdCastBrowser
import app.kaeri.app.tv.NsdTvBrowser
import app.kaeri.engine.ffi.FfiCastBrowser
import app.kaeri.engine.ffi.FfiCloudAuthorizer
import app.kaeri.engine.ffi.FfiPlatform
import app.kaeri.engine.ffi.FfiTvBrowser
import app.kaeri.store.AppLanguage
import app.kaeri.store.AppStore
import app.kaeri.store.EngineHome
import app.kaeri.store.EngineLaunch
import app.kaeri.store.PickedFolders
import app.kaeri.store.enginePlatform

internal object Flavour {
    const val FIXTURES = false

    /** The app flavour updates itself, from the release the engine finds. */
    const val UPDATES = true

    fun launch(context: Context, intent: Intent): EngineLaunch =
        EngineLaunch.app(EngineHome.sandbox(files = context.filesDir, cache = context.cacheDir))
            .copy(
                platform = enginePlatform(context),
                profile = ProfileChoice.saved(context),
                language = AppLanguage.showing(context).tag,
                folderAccess = PickedFolders(context.contentResolver),
                cloudAuthorizer = googleDrive(context),
            )

    /** Play services' grant of Google Drive, on a phone or tablet; a TV keeps the device code. */
    private fun googleDrive(context: Context): FfiCloudAuthorizer? =
        (context.applicationContext as KaeriApp).googleDrive.takeIf { enginePlatform(context) != FfiPlatform.ANDROID_TV }

    /** What the e-ink detection is told of a wide colour gamut in place of the display's answer: nothing. */
    val wideColourGamut: Boolean? = null

    /** The same for the system's e-ink flag: nothing. */
    val einkSupport: String? = null

    /** The engine background work starts while the app is not running: the app's own files. */
    fun background(context: Context): EngineLaunch =
        EngineLaunch.app(EngineHome.sandbox(files = context.filesDir, cache = context.cacheDir))
            .copy(
                folderAccess = PickedFolders(context.contentResolver),
                cloudAuthorizer = googleDrive(context),
                language = AppLanguage.showing(context).tag,
            )

    fun started(context: Context, store: AppStore, intent: Intent, notifier: EpisodeNotifier, player: app.kaeri.player.PlayerModel) {}

    /** An intent for the running app that only the Fixtures build takes: none here. */
    fun newIntent(intent: Intent, player: app.kaeri.player.PlayerModel): Boolean = false

    /** The TVs Android's DNS-SD finds on the network. */
    fun tvBrowser(context: Context, store: AppStore): FfiTvBrowser = NsdTvBrowser(context)

    /** The TVs with Chromecast built in Android's DNS-SD finds on the network. */
    fun castBrowser(context: Context): FfiCastBrowser = NsdCastBrowser(context)

    /** The engine's own cast session, which [app.kaeri.store.CastModel.attach] takes. */
    fun castSession(context: Context, store: AppStore, scope: kotlinx.coroutines.CoroutineScope): app.kaeri.store.CastSessionSource? = null

    /** The app flavour stages no TV scene. */
    suspend fun reachedTv(intent: Intent, store: AppStore): Boolean = true

    /** A reader command on its way to the engine, as it is. */
    fun playerSend(command: app.kaeri.engine.model.Command, send: (app.kaeri.engine.model.Command) -> Unit) = send(command)

    fun readerSend(command: app.kaeri.engine.model.Command, send: (app.kaeri.engine.model.Command) -> Unit) = send(command)

    /** mpv options on top of the player's own: none in the app. */
    fun playerOptions(): List<Pair<String, String>> = emptyList()
}
