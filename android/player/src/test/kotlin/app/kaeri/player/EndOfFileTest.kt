// mpv keeps the file open at its end (keep-open=yes, keep-open-pause=no): its last frame stays on
// the surface, with no black, and a roll holds that frame itself (U1). The engine hears the end
// exactly as it did when mpv unloaded the file: one Ended(EOF), and nothing for the file's later
// replacement, so everything it does at an end (the watched mark, the last episode closing to the
// title, Auto-play off waiting on the card, the room's end) is unchanged.

package app.kaeri.player

import android.graphics.Bitmap
import app.kaeri.engine.model.Ending
import app.kaeri.engine.model.Event
import app.kaeri.engine.model.NextEpisode
import app.kaeri.engine.model.PlayerCommand
import app.kaeri.engine.model.PlayerEnd
import app.kaeri.engine.model.PlayerOp
import app.kaeri.engine.model.PlayerReport
import app.kaeri.engine.model.PlayerUi
import kotlin.coroutines.EmptyCoroutineContext
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class EndOfFileTest {
    private val nearEnd = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888)
    private val last = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888)

    private fun Rig.ends() = reports.count { (_, r) -> r is PlayerReport.Ended }
    private fun Rig.eofs() = reports.count { (_, r) -> r == PlayerReport.Ended(PlayerEnd.EOF) }
    private fun Rig.pauseCalls() = mpv.calls.count { it is MpvCall.Set && it.property == "pause" }

    /** Past the wait at the end for mpv's last frames to show, so the hold's copy is taken. */
    private fun TestScope.afterTheSettleOf(rig: Rig) {
        testScheduler.advanceTimeBy(PlayerModel.END_SETTLE_MAX + PlayerModel.END_COPY_GAP + 1)
        rig.settle()
    }

    private fun eof(reached: Boolean) = MpvEvent.property("eof-reached", MpvValue.Flag(reached))

    /** Episode 7, 60 s long, playing up to its end. */
    private fun TestScope.toTheEnd(): Rig {
        val rig = Rig(this)
        rig.model.compareOn = EmptyCoroutineContext
        rig.opened()
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        rig.emit(MpvEvent.property("duration", MpvValue.Real(60.0)))
        rig.model.snapshot = { nearEnd }
        rig.playhead(59.6)
        rig.settle()
        rig.model.snapshot = { last }
        rig.playhead(60.0)
        rig.emit(eof(true))
        return rig
    }

    @Test
    fun mpvStaysOnTheLastFrameAtTheEnd() {
        val options = MpvSetup.playerOptions(RuntimeEnvironment.getApplication(), "no").toMap()
        assertEquals("yes", options["keep-open"])
        assertEquals("the end does not pause, so no pause echo reaches a room", "no", options["keep-open-pause"])
        assertTrue("eof-reached" in observedProperties)
        assertFalse("the engine reads mpv's end as Ended, not the property", "eof-reached" in reportedProperties)
    }

    @Test
    fun theEndIsSaidOnceAsMpvsEndOfFileSaidIt() = runTest {
        val rig = toTheEnd()
        assertEquals(PlayerReport.Ended(PlayerEnd.EOF), rig.reports.last().second)
        assertEquals(1, rig.ends())
        assertTrue("the last frame is still up", rig.model.hasPicture)
        // mpv may say it again; the end is still one.
        rig.emit(eof(true))
        assertEquals(1, rig.ends())
        // The next file replaces it: mpv's end of the kept file says nothing more, as before.
        rig.ops(1u, PlayerOp.Stop)
        rig.emit(MpvEvent.endFile("stop"))
        assertEquals(1, rig.ends())
        assertEquals("the end paused nothing", 0, rig.pauseCalls())
    }

    @Test
    fun aRollAtTheEndHoldsTheTrueLastFrame() = runTest {
        val rig = toTheEnd()
        rig.model.apply(Event.PlaybackEnded(false, Ending.Complete("8"), true))
        afterTheSettleOf(rig)
        assertTrue(rig.model.rollHeld)
        assertEquals("the frame on screen at the end, not the copy from before it", last, rig.model.heldPicture?.bitmap)
        assertEquals("mpv is already still: nothing to pause", 0, rig.pauseCalls())
    }

    @Test
    fun theRoomsRollAtTheEndHoldsTheTrueLastFrameToo() = runTest {
        val rig = toTheEnd()
        rig.model.inRoom = true
        rig.model.apply(Event.PlaybackStaged(900_001u, "Stardust Wayfarer", "8", null, 1.0))
        afterTheSettleOf(rig)
        assertTrue(rig.model.rollHeld)
        assertEquals(last, rig.model.heldPicture?.bitmap)
    }

    @Test
    fun theNextEpisodeStartingAtTheEndKeepsTheLastFrameUp() = runTest {
        // The engine says the next episode is starting a moment before it says the roll: in that
        // moment the starting screen showed over the last frame (one frame with animations off).
        val rig = toTheEnd()
        rig.ui(1u, PlayerUi.Starting(900_001u, "Stardust Wayfarer", "8", null, null, null))
        afterTheSettleOf(rig)
        assertTrue(rig.model.rollHeld)
        assertFalse("no starting screen over the last frame", rig.model.startingUp)
        assertEquals(last, rig.model.heldPicture?.bitmap)
        rig.model.apply(Event.PlaybackEnded(false, Ending.Complete("8"), true))
        rig.settle()
        assertTrue(rig.model.rollHeld)
        assertFalse(rig.model.startingUp)
    }

    /** A picture of its own colour: two of them match only when [shade] is the same. */
    private fun picture(shade: Int) = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888).apply { eraseColor(0xFF000000.toInt() or shade) }

    private fun TestScope.startingNext(rig: Rig) {
        rig.ui(1u, PlayerUi.Starting(900_001u, "Stardust Wayfarer", "8", null, null, null))
        rig.settle()
    }

    @Test
    fun theCopyAtTheEndWaitsForTheSurfaceToSettle() = runTest {
        // mpv says its end with its last frames still on their way to the surface: a copy at once
        // took a frame 1-3 back, which stepped back under the hold (42-125 ms on the emulator).
        val rig = toTheEnd()
        val settled = picture(0x3366)
        val shown = mutableListOf(picture(0x11), picture(0x22), picture(0x33))
        var copies = 0
        rig.model.snapshot = { copies += 1; shown.removeFirstOrNull() ?: settled }
        startingNext(rig)
        assertTrue(rig.model.rollHeld)
        assertEquals("not held until two copies match: the surface shows mpv's last frame meanwhile", null, rig.model.heldPicture)
        afterTheSettleOf(rig)
        assertEquals(settled, rig.model.heldPicture?.bitmap)
        assertTrue("three on their way, then the last one twice: $copies", copies >= 5)
    }

    @Test
    fun aStillPictureAtTheEndIsHeldAtItsSecondCopy() = runTest {
        val rig = toTheEnd()
        var copies = 0
        rig.model.snapshot = { copies += 1; picture(0x4455) }
        startingNext(rig)
        testScheduler.advanceTimeBy(PlayerModel.END_COPY_GAP + 1)
        rig.settle()
        assertEquals(2, copies)
        assertTrue(rig.model.heldPicture?.bitmap?.sameAs(picture(0x4455)) == true)
    }

    /** When the hold at the end takes its second copy, for a file of [fps] (null: none said). */
    private fun TestScope.secondCopyAt(fps: Double?): Long {
        val rig = toTheEnd()
        fps?.let { rig.emit(MpvEvent.property("container-fps", MpvValue.Real(it))) }
        var copies = 0
        rig.model.snapshot = { copies += 1; picture(0x4455) }
        startingNext(rig)
        val from = testScheduler.currentTime
        while (copies < 2 && testScheduler.currentTime - from < PlayerModel.END_SETTLE_MAX) {
            testScheduler.advanceTimeBy(1)
            rig.settle()
        }
        return testScheduler.currentTime - from
    }

    @Test
    fun copiesAtTheEndAreAFrameAndAHalfApart() = runTest {
        // Two copies within one frame's time can both catch a frame that is about to be replaced:
        // at 24 fps a frame is up about 42 ms, so copies 40 ms apart once held one frame back.
        assertTrue("24 fps: about 62 ms apart", secondCopyAt(24.0) in 61L..64L)
        assertTrue("60 fps: about 25 ms apart", secondCopyAt(60.0) in 24L..27L)
    }

    @Test
    fun copiesAtTheEndOfAFileWithNoFrameRateAreAFrameAndAHalfOf24Apart() = runTest {
        val at = secondCopyAt(null)
        assertTrue("no frame rate: as at 24 fps, $at ms", at in 61L..64L)
    }

    @Test
    fun aPictureThatNeverSettlesIsHeldAsItsNewestCopyAtTheCap() = runTest {
        val rig = toTheEnd()
        val made = mutableListOf<Bitmap>()
        rig.model.snapshot = { picture(made.size + 1).also { made += it } }
        startingNext(rig)
        testScheduler.advanceTimeBy(PlayerModel.END_SETTLE_MAX - 1)
        rig.settle()
        assertEquals("still copying before the cap", null, rig.model.heldPicture)
        afterTheSettleOf(rig)
        val copies = made.size
        assertTrue("about one copy a frame up to the cap, not more: $copies", copies <= (PlayerModel.END_SETTLE_MAX / PlayerModel.END_COPY_GAP + 2).toInt())
        assertEquals("the newest copy stands", made.last(), rig.model.heldPicture?.bitmap)
        testScheduler.advanceTimeBy(PlayerModel.END_SETTLE_MAX)
        rig.settle()
        assertEquals("and copying stopped", copies, made.size)
    }

    @Test
    fun aStartingBeforeTheEndShowsTheStartingScreenAsEver() = runTest {
        // An episode chosen while one plays on: not a roll, so the starting screen comes as before.
        val rig = Rig(this)
        rig.opened()
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        rig.playhead(30.0)
        rig.ui(1u, PlayerUi.Starting(900_001u, "Stardust Wayfarer", "8", null, null, null))
        assertFalse(rig.model.rollHeld)
    }

    @Test
    fun aSeekBackFromTheEndPlaysOnAsEver() = runTest {
        val rig = toTheEnd()
        rig.emit(eof(false))
        rig.playhead(40.0)
        assertFalse(rig.model.paused)
        // The viewer's pause is heard, by the model and the engine.
        val said = rig.reports.size
        rig.emit(MpvEvent.property("pause", MpvValue.Flag(true)))
        assertTrue(rig.model.paused)
        assertTrue(rig.reports.size > said)
        rig.emit(MpvEvent.property("pause", MpvValue.Flag(false)))
        // Played to the end again: that end is said too.
        rig.playhead(60.0)
        rig.emit(eof(true))
        assertEquals(2, rig.eofs())
    }

    @Test
    fun closingAtTheEndFreesTheFile() = runTest {
        val rig = toTheEnd()
        val sent = rig.sent.size
        rig.ops(1u, PlayerOp.Close)
        assertFalse(rig.model.isPresented)
        assertTrue(rig.mpv.ended)
        assertEquals(sent, rig.sent.size)
    }

    @Test
    fun aQuitAtTheEndIsStillSaid() = runTest {
        val rig = toTheEnd()
        rig.emit(MpvEvent.endFile("quit"))
        assertEquals(PlayerReport.Ended(PlayerEnd.QUIT), rig.reports.last().second)
    }

    @Test
    fun aStopBeforeTheEndStillSaysItStopped() = runTest {
        // Cast hand-off, or the next file replacing one still playing.
        val rig = Rig(this)
        rig.opened()
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        rig.playhead(30.0)
        rig.ops(1u, PlayerOp.Stop)
        rig.emit(MpvEvent.endFile("stop"))
        assertEquals(PlayerReport.Ended(PlayerEnd.STOP), rig.reports.last().second)
    }

    @Test
    fun aNewFilesEndIsItsOwn() = runTest {
        val rig = toTheEnd()
        rig.ops(1u, PlayerOp.Stop)
        rig.emit(MpvEvent.endFile("stop"))
        rig.ops(2u, PlayerOp.Load("/media/8.mkv", emptyList()))
        rig.emit(MpvEvent.of(MpvNative.Event.START_FILE))
        rig.emit(MpvEvent.of(MpvNative.Event.FILE_LOADED))
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        // Replaced before its end: that stop is said.
        rig.ops(2u, PlayerOp.Stop)
        rig.emit(MpvEvent.endFile("stop"))
        assertEquals(PlayerReport.Ended(PlayerEnd.STOP), rig.reports.last().second)
    }

    @Test
    fun autoPlayOffLeavesTheCardUpAtTheEnd() = runTest {
        val rig = Rig(this)
        rig.opened()
        rig.emit(MpvEvent.of(MpvNative.Event.PLAYBACK_RESTART))
        rig.emit(MpvEvent.property("duration", MpvValue.Real(60.0)))
        rig.ui(1u, PlayerUi.UpNext(NextEpisode("8", "A Town Without Night", null), false, 42.0, 10u, 3u))
        rig.playhead(60.0)
        rig.emit(eof(true))
        assertTrue(rig.model.upNextShown)
        assertFalse(PlayerCommand.PlayNext in rig.controls)
        assertTrue(rig.model.isPresented)
    }
}
