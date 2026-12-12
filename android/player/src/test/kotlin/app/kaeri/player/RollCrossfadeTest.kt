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
import app.kaeri.engine.model.PlayerReport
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

        // The next episode's first frame, and its pictures moving: the crossfade starts, on the
        // roll's curve.
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        rig.flows()
        assertTrue(rig.model.hasPicture)
        assertFalse(rig.model.rollHeld)
        assertTrue(rig.model.heldForRoll)
        assertNotNull("crossfading away", rig.model.heldPicture)
        advanceTimeBy(PlayerModel.HELD_FADE + 1)
        rig.settle()
        assertNull(rig.model.heldPicture)
    }

    private val freeze = MpvCall.Set("pause", MpvValue.Flag(true))
    private val thaw = MpvCall.Set("pause", MpvValue.Flag(false))

    private fun Rig.pauseReports() = reports.count { (_, r) -> r is PlayerReport.Property && r.name == "pause" }

    @Test
    fun atZeroMpvStopsThePictureBeforeTheCopySoNothingStepsBack() = runTest {
        val rig = counting()
        rig.playhead(52.0)
        rig.settle()
        assertEquals("paused once, before the copy", listOf(freeze), rig.mpv.calls.filter { it == freeze || it == thaw })

        // mpv's echo of that pause: neither the model nor the engine (and so no room) hears it.
        val said = rig.pauseReports()
        rig.emit(MpvEvent.property("pause", MpvValue.Flag(true)))
        assertFalse(rig.model.paused)
        assertEquals(said, rig.pauseReports())

        // The next file loads unpaused: the pause is undone before its load (the newest; the first
        // is episode 7's own).
        rig.nextLoads()
        val calls = rig.mpv.calls
        val nextLoad = calls.indexOfLast { it is MpvCall.Load }
        assertTrue("episode 8 loaded after episode 7", nextLoad > calls.indexOfFirst { it is MpvCall.Load })
        assertTrue("unpaused before episode 8's load: $calls", calls.indexOf(thaw) in 0 until nextLoad)
        rig.emit(MpvEvent.property("pause", MpvValue.Flag(false)))
        assertFalse(rig.model.paused)
        assertEquals(said, rig.pauseReports())

        // The viewer's own pause afterwards is heard as ever.
        rig.emit(MpvEvent.property("pause", MpvValue.Flag(true)))
        assertTrue(rig.model.paused)
        assertEquals(said + 1, rig.pauseReports())
    }

    @Test
    fun theRoomsRollLoadingAtOnceStillKeepsItsPauseQuiet() = runTest {
        val rig = counting()
        rig.playhead(52.0)
        rig.nextLoads()
        // mpv's word of the pause comes after it was undone: still not the viewer's.
        val said = rig.pauseReports()
        rig.emit(MpvEvent.property("pause", MpvValue.Flag(true)))
        assertFalse(rig.model.paused)
        assertEquals(said, rig.pauseReports())
        // mpv folded the two into that one word: a real pause later is heard.
        advanceTimeBy(PlayerModel.THAW_QUIET + 1)
        rig.emit(MpvEvent.property("pause", MpvValue.Flag(false)))
        rig.emit(MpvEvent.property("pause", MpvValue.Flag(true)))
        assertTrue(rig.model.paused)
    }

    @Test
    fun aRollTheEngineKeptFromPlaysOnUnpaused() = runTest {
        val rig = counting()
        rig.playhead(52.0)
        rig.settle()
        rig.model.apply(Event.PlaybackKept)
        rig.settle()
        assertEquals(listOf(freeze, thaw), rig.mpv.calls.filter { it == freeze || it == thaw })
    }

    @Test
    fun playNowWhilePausedLeavesThePauseAlone() = runTest {
        val rig = counting()
        rig.emit(MpvEvent.property("pause", MpvValue.Flag(true)))
        rig.model.playNext()
        rig.settle()
        assertTrue(rig.model.rollHeld)
        assertTrue(rig.mpv.calls.none { it == freeze || it == thaw })
    }

    @Test
    fun theNextEpisodesUpNextWaitsForItsOwnFileNotTheOldOnesEnd() = runTest {
        val rig = counting()
        rig.emit(MpvEvent.property("duration", MpvValue.Real(60.0)))
        rig.playhead(52.0)
        rig.settle()
        // Episode 8 is staged and its Up next (episode 9, from near the end) comes at once, while
        // mpv still has episode 7 at 52 s of 60: that end is not episode 8's.
        rig.ui(2u, PlayerUi.Starting(900_001u, "Stardust Wayfarer", "8", null, null, null))
        rig.ui(2u, PlayerUi.UpNext(NextEpisode("9", "The Last Lamplighter", null), true, null, 10u, 3u))
        assertFalse("no card over the held frame", rig.model.upNextShown)
        assertNull(rig.model.corner)

        // Episode 8's own file, near its own end: the card is there.
        rig.ops(1u, PlayerOp.Stop)
        rig.ops(2u, PlayerOp.Load("/media/8.mkv", emptyList()))
        rig.emit(MpvEvent.of(MpvNative.Event.START_FILE))
        rig.settle()
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        rig.emit(MpvEvent.property("duration", MpvValue.Real(60.0)))
        rig.playhead(10.0)
        assertFalse(rig.model.upNextShown)
        rig.playhead(58.0)
        assertTrue(rig.model.upNextShown)
    }

    /** The next episode's pictures after its first: two more frames. */
    private fun Rig.flows() {
        playhead(0.0)
        playhead(0.042)
        playhead(0.083)
    }

    @Test
    fun theCrossfadeWaitsForTheNextPicturesToMove() = runTest {
        val rig = counting()
        rig.playhead(52.0)
        rig.settle()
        rig.nextLoads()
        // The first frame is up, but a decoder still starting may hold it: no fade yet.
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        rig.playhead(0.0)
        assertTrue("held over a picture not yet moving", rig.model.rollHeld)
        rig.playhead(0.042)
        assertTrue(rig.model.rollHeld)
        rig.playhead(0.083)
        assertFalse("two frames on: the crossfade runs", rig.model.rollHeld)
        assertTrue(rig.model.heldForRoll)
    }

    @Test
    fun aNextEpisodeThatStaysStillLetsTheFrameGoAfterAWhile() = runTest {
        val rig = counting()
        rig.playhead(52.0)
        rig.settle()
        rig.nextLoads()
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        rig.playhead(0.0)
        advanceTimeBy(PlayerModel.FLOW_WAIT - 1)
        rig.settle()
        assertTrue(rig.model.rollHeld)
        advanceTimeBy(2)
        rig.settle()
        assertFalse(rig.model.rollHeld)
        assertTrue("still a crossfade", rig.model.heldForRoll)
    }

    @Test
    fun aNextEpisodeStartingPausedLetsTheFrameGoAtItsFirstFrame() = runTest {
        val rig = counting()
        rig.model.playNext()
        rig.settle()
        rig.nextLoads()
        advanceTimeBy(PlayerModel.THAW_QUIET + 1)
        rig.emit(MpvEvent.property("pause", MpvValue.Flag(true)))
        assertTrue(rig.model.paused)
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        assertFalse(rig.model.rollHeld)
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
        // The engine closes the player before it says the playback failed, as it always does
        // (the session shuts its link down first); the failure then comes up where it was.
        rig.ops(2u, PlayerOp.Close)
        assertTrue("the frame stays while the verdict is awaited", rig.model.rollHeld)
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
