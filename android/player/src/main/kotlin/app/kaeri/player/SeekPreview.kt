// Scrubbing: the frame under the finger from a second mpv, as the spike measured it (AS8).

package app.kaeri.player

import android.content.Context
import android.graphics.Bitmap
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/**
 * A second mpv with no surface, no audio and no subtitles, which shows the frame at the scrubbing
 * finger: software decoding scaled to the given width, and mpv's own `screenshot-raw` of the frame
 * it lands on. It decodes in software on purpose, leaving the phone's few MediaCodec instances to
 * the player. Opened on the first scrub of a file, kept for the next, closed with the file.
 *
 * While the finger moves it seeks by keyframe, which is quick but lands up to a few seconds before
 * the place; once the finger rests for [REST_MS] it seeks that place exactly, so the frame matches
 * the time over it. One seek at a time: the newest place waits while mpv works, including while
 * the file opens, and a file that never opens takes no seeks.
 */
class SeekPreview internal constructor(private val scope: CoroutineScope, private val connect: () -> PreviewMpv) {
    constructor(context: Context, scope: CoroutineScope, width: Int = 320) : this(scope, { ClientPreview(context, options(width)) })

    /** The frame at the last place asked for, once there is one. */
    var frame by mutableStateOf<Bitmap?>(null)
        private set

    private var mpv: PreviewMpv? = null
    private var source: MpvCall.Load? = null

    /** The file never opened: its places are dropped until another file, or the next scrub after [close]. */
    private var failed = false

    /** The newest place asked for, not yet sought. */
    private var target: Double? = null

    /** The last place reached by keyframe (the open's start is one too), until it is sought exactly. */
    private var rough: Double? = null
    private var busy = false
    private var resting: Job? = null
    private val restarts = Channel<Unit>(Channel.CONFLATED)

    /** Show the frame at [seconds] of [of]. */
    fun show(seconds: Double, of: MpvCall.Load) {
        // A new file opens at the place, by keyframe like a seek.
        if (source != of) return open(of, seconds)
        if (failed) return
        // Still moving: the exact seek waits for the finger to rest again. One already sent runs out.
        if (!busy) resting?.cancel()
        target = seconds
        pump()
    }

    private fun open(of: MpvCall.Load, seconds: Double) {
        close()
        val mpv = connect()
        mpv.listener = { event -> if (event.id == MpvNative.Event.PLAYBACK_RESTART) restarts.trySend(Unit) }
        this.mpv = mpv
        source = of
        busy = true
        scope.launch {
            // Until its first frame, places wait in [target], the newest only.
            val opened = try {
                mpv.open(of.url, of.options + ("start" to seconds.toString()))
                withTimeoutOrNull(OPEN_MS) { restarts.receive() } != null
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                Log.w(PlayerModel.TAG, "the seek preview did not open: $e")
                false
            }
            if (mpv !== this@SeekPreview.mpv) return@launch
            if (!opened) return@launch fail(mpv)
            rough = seconds
            grab(mpv)
            busy = false
            pump()
        }
    }

    /** Seek to the newest place asked for when mpv is free; with none, wait for the finger to rest. */
    private fun pump() {
        val mpv = mpv ?: return
        if (busy) return
        val seconds = target ?: return rest(mpv)
        target = null
        busy = true
        scope.launch {
            seek(mpv, seconds, exact = false)
            if (mpv !== this@SeekPreview.mpv) return@launch
            rough = seconds
            busy = false
            pump()
        }
    }

    /** No newer place for [REST_MS]: the last one, exactly. */
    private fun rest(mpv: PreviewMpv) {
        val seconds = rough ?: return
        resting?.cancel()
        resting = scope.launch {
            delay(REST_MS)
            if (mpv !== this@SeekPreview.mpv || busy || target != null || rough != seconds) return@launch
            rough = null
            busy = true
            seek(mpv, seconds, exact = true)
            if (mpv !== this@SeekPreview.mpv) return@launch
            busy = false
            pump()
        }
    }

    private suspend fun seek(mpv: PreviewMpv, seconds: Double, exact: Boolean) {
        try {
            while (restarts.tryReceive().isSuccess) Unit
            mpv.seek(seconds, exact)
            withTimeoutOrNull(SEEK_MS) { restarts.receive() }
            grab(mpv)
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
        }
    }

    private suspend fun grab(mpv: PreviewMpv) {
        val shot = try {
            mpv.frame()
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            null
        }
        if (mpv === this.mpv) shot?.let { frame = it }
    }

    /** The file never opened: shut it, drop the places asked for, and take no more for it. */
    private fun fail(gone: PreviewMpv) {
        shut(gone)
        mpv = null
        failed = true
        target = null
        rough = null
        busy = false
    }

    /** Done with this file, or with previews: the second mpv shuts down. */
    fun close() {
        mpv?.let(::shut)
        resting?.cancel()
        resting = null
        mpv = null
        source = null
        failed = false
        target = null
        rough = null
        busy = false
        frame = null
    }

    private fun shut(gone: PreviewMpv) {
        gone.listener = null
        scope.launch { withContext(NonCancellable) { runCatching { gone.shutdown() } } }
    }

    internal companion object {
        const val OPEN_MS = 10_000L
        const val SEEK_MS = 4_000L

        /** How long the finger rests before the exact seek. */
        const val REST_MS = 150L

        fun options(width: Int): List<Pair<String, String>> = listOf(
            "vo" to "null",
            "ao" to "null",
            "aid" to "no",
            "sid" to "no",
            "pause" to "yes",
            "keep-open" to "always",
            "hwdec" to "no",
            "vd-lavc-threads" to "2",
            "vd-lavc-fast" to "yes",
            "vd-lavc-skiploopfilter" to "all",
            "hr-seek" to "no",
            "demuxer-readahead-secs" to "0",
            "demuxer-max-bytes" to "${4 * 1024 * 1024}",
            "demuxer-max-back-bytes" to "0",
            "sws-scaler" to "fast-bilinear",
            "vf" to "scale=w=$width:h=-2",
        )
    }
}

/** The second mpv as the preview drives it: open a file paused, seek, take the frame. */
internal interface PreviewMpv {
    var listener: ((MpvEvent) -> Unit)?

    /** Start mpv and load [url] with [options], paused. */
    suspend fun open(url: String, options: Map<String, String>)

    /** Seek to [seconds]: to the keyframe before it, or [exact]ly there. */
    suspend fun seek(seconds: Double, exact: Boolean)

    /** The frame it shows, scaled. */
    suspend fun frame(): Bitmap?

    suspend fun shutdown()
}

/** [PreviewMpv] on an [MpvClient] of its own. */
private class ClientPreview(private val context: Context, private val options: List<Pair<String, String>>) : PreviewMpv {
    private val mpv = MpvClient("preview")

    override var listener: ((MpvEvent) -> Unit)?
        get() = mpv.listener
        set(value) { mpv.listener = value }

    override suspend fun open(url: String, options: Map<String, String>) {
        mpv.start(MpvSetup.baseOptions(context) + this.options, emptyList(), logLevel = "error")
        val arguments = mutableMapOf<String, MpvValue>("url" to MpvValue.Text(url), "flags" to MpvValue.Text("replace")) // i18n-skip
        arguments["options"] = MpvValue.Map(options.mapValues { MpvValue.Text(it.value) })
        mpv.command("loadfile", arguments)
    }

    override suspend fun seek(seconds: Double, exact: Boolean) {
        mpv.command("seek", seconds.toString(), if (exact) "absolute+exact" else "absolute+keyframes")
    }

    override suspend fun frame(): Bitmap? = mpv.screenshot("video")

    override suspend fun shutdown() = mpv.shutdown()
}
