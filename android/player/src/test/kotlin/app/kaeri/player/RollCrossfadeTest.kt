// Up next rolls on with no black between the episodes (U1): the last frame stays over the video
// until the next episode's first frame, then crossfades away over it. A roll that fails or is kept
// lets it go the way those states always have.

package app.kaeri.player

import android.graphics.Bitmap
import app.kaeri.engine.model.Ending
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.NextEpisode
import app.kaeri.engine.model.PlayerCommand
import app.kaeri.engine.model.PlayerOp
import app.kaeri.engine.model.PlayerUi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RollCrossfadeTest {
    private val last = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888)

    /** Episode 7 on screen with Up next counting from 42 s; the picture copies as [last]. */
    private fun TestScope.counting(): Rig {
        val rig = Rig(this)
        rig.opened()
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        rig.model.snapshot = { last }
        rig.ui(1u, PlayerUi.UpNext(NextEpisode("8", "A Town Without Night", null), true, 42.0, 10u, 3u))
        rig.playhead(42.0)
        return rig
    }

    /** The engine's roll: episode 8 staged and loaded in the same player. */
    private fun Rig.nextLoads() {
        ui(2u, PlayerUi.Starting(900_001u, "Stardust Wayfarer", "8", null, null, null))
        ops(1u, PlayerOp.Stop)
        ops(2u, PlayerOp.Load("/media/8.mkv", emptyList()))
        emit(MpvEvent.of(MpvNative.Event.START_FILE))
        settle()
    }

    @Test
    fun atZeroTheLastFrameStaysUntilTheNextFirstFrameThenCrossfadesAway() = runTest {
        val rig = counting()
        rig.playhead(52.0)
        rig.settle()
        assertEquals(1, rig.controls.count { it == PlayerCommand.PlayNext })
        assertTrue(rig.model.rollHeld)
        assertEquals("copied before the next load", last, rig.model.heldPicture?.bitmap)

        // Loading: no picture yet, the last frame is still there.
        rig.nextLoads()
        assertFalse(rig.model.hasPicture)
        assertTrue(rig.model.holdsPicture)
        assertNotNull(rig.model.heldPicture)
        assertFalse("no starting screen over the held frame", rig.model.startingUp)
        assertFalse(rig.model.showsBuffering)
        advanceTimeBy(PlayerTiming.BUFFERING_AFTER + 300)
        rig.settle()
        assertTrue("a slow load shows the loading line over it", rig.model.showsBuffering)

        // The next episode's first frame: the crossfade starts, on the roll's curve.
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        assertTrue(rig.model.hasPicture)
        assertFalse(rig.model.rollHeld)
        assertTrue(rig.model.heldForRoll)
        assertNotNull("crossfading away", rig.model.heldPicture)
        advanceTimeBy(PlayerModel.HELD_FADE + 1)
        rig.settle()
        assertNull(rig.model.heldPicture)
    }

    @Test
    fun playNowHoldsTheLastFrameAsZeroDoes() = runTest {
        val rig = counting()
        rig.model.playNext()
        rig.settle()
        assertTrue(rig.model.rollHeld)
        assertEquals(last, rig.model.heldPicture?.bitmap)
    }

    @Test
    fun aRollAfterTheFileEndedHoldsThePictureFromNearItsEnd() = runTest {
        val rig = Rig(this)
        rig.opened()
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        rig.emit(MpvEvent.property("duration", MpvValue.Real(60.0)))
        rig.model.snapshot = { last }
        rig.playhead(59.7)
        rig.settle()
        // mpv ended the file: the surface no longer shows it, so a copy now would be black.
        rig.model.snapshot = { null }
        rig.emit(MpvEvent.of(MpvNative.Event.END_FILE))
        rig.model.apply(Event.PlaybackEnded(false, Ending.Complete("8"), true))
        rig.settle()
        assertTrue(rig.model.rollHeld)
        assertEquals(last, rig.model.heldPicture?.bitmap)
    }

    @Test
    fun aRollThatFailsLetsTheFrameGoUnderTheFailure() = runTest {
        val rig = counting()
        rig.playhead(52.0)
        rig.settle()
        rig.nextLoads()
        rig.model.apply(Event.PlaybackEnded(false, Ending.Failed, false))
        rig.settle()
        assertFalse(rig.model.rollHeld)
        assertTrue("the failure shows as ever", rig.model.startingUp)
        advanceTimeBy(PlayerModel.HELD_FADE + 1)
        rig.settle()
        assertNull(rig.model.heldPicture)
    }

    @Test
    fun aRollTheEngineKeptFromGivesThePictureBack() = runTest {
        val rig = counting()
        rig.playhead(52.0)
        rig.settle()
        assertTrue(rig.model.rollHeld)
        rig.model.apply(Event.PlaybackKept)
        assertFalse(rig.model.rollHeld)
        advanceTimeBy(PlayerModel.HELD_FADE + 1)
        rig.settle()
        assertNull(rig.model.heldPicture)
    }
}
