// The scrub's preview frame (F36): places asked for while its file opens wait, the newest only; a
// file that never opens takes none; while the finger moves it seeks by keyframe, and once it rests
// it seeks the newest place exactly, so the frame is the one at the time over it.

package app.kaeri.player

import android.graphics.Bitmap
import java.util.IdentityHashMap
import kotlin.math.floor
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class SeekPreviewTest {
    private val file = MpvCall.Load("https://media.example/episode.mkv", emptyMap())
    /** SeekPreview.REST_MS, how long the finger rests before the exact seek. */
    private val rest = 150L

    @Test
    fun placesAskedForWhileTheFileOpensWaitAndOnlyTheNewestIsSought() = runTest {
        val mpv = ScriptedPreview()
        val preview = SeekPreview(backgroundScope) { mpv }
        preview.show(5.0, file)
        runCurrent()
        preview.show(30.0, file)
        preview.show(65.0, file)
        runCurrent()
        assertEquals("nothing is sought before the first frame", emptyList<Seek>(), mpv.seeks)
        mpv.opened()
        runCurrent()
        assertEquals("the newest place, not the start", listOf(Seek(65.0, false)), mpv.seeks)
        advanceTimeBy(rest + 1)
        runCurrent()
        assertEquals(listOf(Seek(65.0, false), Seek(65.0, true)), mpv.seeks)
        assertEquals("the frame at 1:05, not its keyframe at 1:00", 65.0, mpv.shown(preview))
    }

    @Test
    fun theStartAloneIsSoughtExactlyOnceTheFingerRests() = runTest {
        val mpv = ScriptedPreview()
        val preview = SeekPreview(backgroundScope) { mpv }
        preview.show(5.0, file)
        runCurrent()
        mpv.opened()
        runCurrent()
        assertEquals("the open's start lands on its keyframe", 0.0, mpv.shown(preview))
        advanceTimeBy(rest + 1)
        runCurrent()
        assertEquals(listOf(Seek(5.0, true)), mpv.seeks)
        assertEquals(5.0, mpv.shown(preview))
    }

    @Test
    fun aFileThatNeverOpensTakesNoSeeks() = runTest {
        val mpv = ScriptedPreview()
        val preview = SeekPreview(backgroundScope) { mpv }
        preview.show(5.0, file)
        preview.show(65.0, file)
        runCurrent()
        advanceTimeBy(SeekPreview.OPEN_MS + 1)
        runCurrent()
        preview.show(70.0, file)
        advanceTimeBy(rest * 4)
        runCurrent()
        assertEquals(emptyList<Seek>(), mpv.seeks)
        assertEquals("not opened again for every move", 1, mpv.opens)
        assertTrue("shut", mpv.shut)
        assertNull(preview.frame)
    }

    @Test
    fun aFileThatFailsToLoadTakesNoSeeks() = runTest {
        val mpv = ScriptedPreview(breaks = true)
        val preview = SeekPreview(backgroundScope) { mpv }
        preview.show(5.0, file)
        preview.show(65.0, file)
        advanceTimeBy(rest * 4)
        runCurrent()
        assertEquals(emptyList<Seek>(), mpv.seeks)
        assertTrue("shut", mpv.shut)
        assertNull(preview.frame)
    }

    @Test
    fun whileTheFingerMovesItSeeksByKeyframeThenTheNewestPlaceExactlyOnceItRests() = runTest {
        val mpv = ScriptedPreview()
        val preview = SeekPreview(backgroundScope) { mpv }
        preview.show(12.0, file)
        runCurrent()
        mpv.opened()
        runCurrent()
        for (place in listOf(20.0, 31.0, 47.0)) {
            advanceTimeBy(rest / 3)
            preview.show(place, file)
            runCurrent()
        }
        assertEquals("by keyframe while it moves", listOf(Seek(20.0, false), Seek(31.0, false), Seek(47.0, false)), mpv.seeks)
        assertEquals("seconds early meanwhile", 40.0, mpv.shown(preview))
        advanceTimeBy(rest + 1)
        runCurrent()
        assertEquals("one exact seek, of the newest place", listOf(Seek(47.0, true)), mpv.seeks.filter { it.exact })
        assertEquals(Seek(47.0, true), mpv.seeks.last())
        assertEquals(47.0, mpv.shown(preview))
    }

    @Test
    fun aMoveDuringTheExactSeekWaitsForItThenGoesOn() = runTest {
        val mpv = ScriptedPreview()
        val preview = SeekPreview(backgroundScope) { mpv }
        preview.show(47.0, file)
        runCurrent()
        mpv.opened()
        runCurrent()
        mpv.slowExact = true
        advanceTimeBy(rest + 1)
        runCurrent()
        assertEquals(listOf(Seek(47.0, true)), mpv.seeks)
        // The finger moves on while mpv still decodes up to 0:47.
        preview.show(83.0, file)
        runCurrent()
        assertEquals("one seek at a time", 1, mpv.seeks.size)
        mpv.slowExact = false
        mpv.landed()
        runCurrent()
        assertEquals(Seek(83.0, false), mpv.seeks.last())
        advanceTimeBy(rest + 1)
        runCurrent()
        assertEquals(Seek(83.0, true), mpv.seeks.last())
        assertEquals(83.0, mpv.shown(preview))
    }
}

private data class Seek(val seconds: Double, val exact: Boolean)

/** A preview mpv on a file with a keyframe every 10 s: a keyframe seek lands on the one before. */
private class ScriptedPreview(private val breaks: Boolean = false) : PreviewMpv {
    override var listener: ((MpvEvent) -> Unit)? = null
    var opens = 0
    var shut = false
    val seeks = mutableListOf<Seek>()

    /** An exact seek lands only when [landed] says so. */
    var slowExact = false
    private var at = 0.0
    private val frames = IdentityHashMap<Bitmap, Double>()

    override suspend fun open(url: String, options: Map<String, String>) {
        opens++
        if (breaks) error("no such file")
        at = keyframe(options.getValue("start").toDouble())
    }

    /** The file's first frame is up. */
    fun opened() = landed()

    fun landed() {
        listener?.invoke(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
    }

    override suspend fun seek(seconds: Double, exact: Boolean) {
        seeks += Seek(seconds, exact)
        at = if (exact) seconds else keyframe(seconds)
        if (!(exact && slowExact)) landed()
    }

    override suspend fun frame(): Bitmap = Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888).also { frames[it] = at }

    override suspend fun shutdown() {
        shut = true
    }

    /** Where the frame the preview shows was taken. */
    fun shown(preview: SeekPreview): Double? = preview.frame?.let { frames[it] }

    private fun keyframe(seconds: Double) = floor(seconds / 10.0) * 10.0
}
