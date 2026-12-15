using System.Diagnostics;
using Kaeri.App;
using Kaeri.Engine.Ffi;
using Kaeri.Engine.Model;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Media.Imaging;

namespace Kaeri.Windows.Player;

/// <summary>
/// A roll-on from the last frame (0.6.1 U1, <see cref="RollFrame"/>): at Up next's zero or on
/// Play now, solo or in a room, the last episode's frame is copied before the roll's stop or load
/// reaches mpv (which clears the picture) and held over the video until the next episode's first
/// frame, then crossfaded into it on standard. No starting screen shows meanwhile; a next episode
/// slow to come keeps the frame with the loading line along its top from 1 s; a roll that fails
/// or is stopped lets it go at once. A roll with no picture up keeps the quiet ground.
/// </summary>
public sealed partial class PlayerView
{
    /// <summary>When a roll-on was asked for with a picture up (stopwatch ticks), for the window's sink to copy the frame; 0 when none.</summary>
    long rollArmedAt;

    /// <summary>The roll-on under way holds the last frame: its starting screen stays away.</summary>
    RollFrame? rollFrame;

    /// <summary>The last frame is over the video.</summary>
    bool rollHeld;

    /// <summary>When the roll-on's next episode was loaded (stopwatch ticks, from the sink); 0 when not yet.</summary>
    long rollLoadedAt;

    /// <summary>A copy that came before the start did.</summary>
    (FfiSnapshot? Shot, long At)? rollPending;

    DispatcherQueueTimer? rollLineClock;
    Storyboard? rollLineBoard;
    double rollLineWidth;

    /// <summary>A roll-on was asked for: the window's sink copies the picture before the roll's stop or load.</summary>
    void ArmRoll()
    {
        if (Showing && pictureNow)
            Interlocked.Exchange(ref rollArmedAt, Stopwatch.GetTimestamp());
    }

    /// <summary>
    /// For the window's sink, on the engine's thread: true, once, when a roll-on asked for lately
    /// wants the picture copied now, before <paramref name="ops"/> reach mpv.
    /// </summary>
    internal bool TakeRollFrame(PlayerOp[] ops)
    {
        if (!ops.Any(op => op is PlayerOp.Stop or PlayerOp.Load))
            return false;
        var armed = Interlocked.Exchange(ref rollArmedAt, 0);
        // A room's Up next can count a while past the end of the file before it moves on.
        return armed != 0 && Stopwatch.GetElapsedTime(armed) < TimeSpan.FromSeconds(30);
    }

    /// <summary>The engine ends an episode and rolls on by itself (a room's move on, the end of the file): arm from the sink.</summary>
    internal void ArmRollFromEngine() => Interlocked.Exchange(ref rollArmedAt, Stopwatch.GetTimestamp());

    /// <summary>For the window's sink: the next episode's load is on its way to mpv.</summary>
    internal void RollLoaded(PlayerOp[] ops)
    {
        if (ops.Any(op => op is PlayerOp.Load))
            Interlocked.Exchange(ref rollLoadedAt, Stopwatch.GetTimestamp());
    }

    /// <summary>The roll-on's start opens: with a picture up it holds it, else false (the quiet ground, as before).</summary>
    bool BeginRollHold(bool rolling)
    {
        if (!RollFrame.Holds(rolling, Showing && pictureNow))
            return false;
        rollFrame = new RollFrame();
        // Asked for from the engine's own end with the picture still up: copy it on the load.
        if (Interlocked.Read(ref rollArmedAt) == 0 && !rollHeld)
            ArmRollFromEngine();
        if (rollPending is { } pending)
        {
            rollPending = null;
            if (Stopwatch.GetElapsedTime(pending.At) < TimeSpan.FromSeconds(10))
                TookRollFrame(pending.Shot);
        }
        RollLater(RollFrame.LineAt, ShowRollLine);
        return true;
    }

    /// <summary>The sink's copy of the last frame, or null when there was none to copy.</summary>
    internal void TookRollFrame(FfiSnapshot? shot)
    {
        // Copied before this view heard of the start (the sink runs ahead of the window's thread).
        if (rollFrame is null)
        {
            rollPending = (shot, Stopwatch.GetTimestamp());
            return;
        }
        if (rollHeld)
            return;
        if (shot is null || shot.Width == 0 || shot.Height == 0 || Bitmap(shot) is not { } bitmap)
        {
            // Nothing to hold: the quiet ground, as a roll with no picture has it.
            RollGround();
            return;
        }
        rollHeld = true;
        heldPending = null;
        HeldPicture.Source = bitmap;
        HeldPicture.Opacity = 1;
        HeldPicture.Visibility = Visibility.Visible;
    }

    static WriteableBitmap? Bitmap(FfiSnapshot shot)
    {
        var bitmap = new WriteableBitmap((int)shot.Width, (int)shot.Height);
        using (var stream = System.Runtime.InteropServices.WindowsRuntime.WindowsRuntimeBufferExtensions.AsStream(bitmap.PixelBuffer))
        {
            var row = (int)shot.Width * 4;
            if (shot.Stride == row)
                stream.Write(shot.Pixels, 0, Math.Min(shot.Pixels.Length, row * (int)shot.Height));
            else
                for (var y = 0; y < shot.Height; y++)
                    stream.Write(shot.Pixels, y * (int)shot.Stride, row);
        }
        bitmap.Invalidate();
        return bitmap;
    }

    /// <summary>
    /// A player report while the roll-on holds its frame: true when it is the next episode's first
    /// frame, which the held one now crossfades into.
    /// </summary>
    bool RollFirstFrame(bool picture)
    {
        if (rollFrame is not { } roll)
            return false;
        // A load before this roll-on began is the last episode's.
        var loaded = Interlocked.Read(ref rollLoadedAt);
        if (loaded >= rollOnBegan)
            roll.Loaded(RollOnElapsed - Stopwatch.GetElapsedTime(loaded));
        if (!roll.NextFrame(picture, RollOnElapsed))
            return false;
        LetRollGo(fade: true);
        return true;
    }

    /// <summary>
    /// The roll-on's frame goes: crossfaded into the next episode's first frame on standard (a
    /// fade, so it stays with animation effects off), or at once for a failure or a stop.
    /// </summary>
    void LetRollGo(bool fade)
    {
        if (rollFrame is null && !rollHeld)
            return;
        rollFrame = null;
        Interlocked.Exchange(ref rollArmedAt, 0);
        rollLineClock?.Stop();
        HideRollLine();
        if (!rollHeld)
            return;
        rollHeld = false;
        if (!fade)
        {
            DropHeldPicture();
            return;
        }
        Motion.CrossfadeAway(HeldPicture, () =>
        {
            if (!rollHeld && !panel.Holding)
                DropHeldPicture();
        });
    }

    void DropHeldPicture()
    {
        HeldPicture.Visibility = Visibility.Collapsed;
        HeldPicture.Source = null;
        HeldPicture.Opacity = 1;
    }

    /// <summary>No frame to hold after all: the start goes on as a roll with no picture does, on the quiet ground.</summary>
    void RollGround()
    {
        LetRollGo(fade: false);
        rollOn = new RollOnHold();
        Motion.FadeIn(Starting, TimeSpan.FromMilliseconds(250));
        RollOnLater(RollOnHold.Wait, RefreshStart);
    }

    /// <summary>Runs <paramref name="then"/> once the roll-on is <paramref name="at"/> old, on a clock of its own.</summary>
    void RollLater(TimeSpan at, Action then)
    {
        if (rollLineClock is null)
        {
            rollLineClock = DispatcherQueue.GetForCurrentThread().CreateTimer();
            rollLineClock.IsRepeating = false;
        }
        rollLineClock.Stop();
        rollLineClock.Tick += Fire;
        var wait = at - RollOnElapsed;
        rollLineClock.Interval = wait > TimeSpan.Zero ? wait : TimeSpan.FromMilliseconds(1);
        rollLineClock.Start();

        void Fire(DispatcherQueueTimer timer, object args)
        {
            timer.Tick -= Fire;
            UiGuard.Run("the roll-on", then);
        }
    }

    /// <summary>A second in and the next episode not here yet: the line along the held frame's top, or the ground when none was held.</summary>
    void ShowRollLine()
    {
        if (rollFrame is null)
            return;
        if (!rollHeld)
        {
            RollGround();
            return;
        }
        if (!RollFrame.LineShows(RollOnElapsed))
            return;
        RollLine.Opacity = 0;
        RollLine.Visibility = Visibility.Visible;
        Motion.FadeTo(RollLine, 1, Motion.Standard);
        RunRollLine();
    }

    void OnRollLineSized(object sender, SizeChangedEventArgs e)
    {
        rollLineWidth = e.NewSize.Width;
        if (RollLine.Visibility == Visibility.Visible)
            RunRollLine();
    }

    /// <summary>The starting screen's line: a 32% stretch of amber across and back, or, with animation effects off, resting and breathing.</summary>
    void RunRollLine()
    {
        rollLineBoard?.Stop();
        if (rollLineWidth <= 0)
            return;
        RollStretch.Width = rollLineWidth * 0.32;
        rollLineBoard = new Storyboard();
        if (Motion.Enabled)
        {
            RollStretch.Opacity = 1;
            rollLineBoard.Children.Add(Loop(RollShift, "X", 0, rollLineWidth * 0.68, TimeSpan.FromSeconds(1.4), new SineEase { EasingMode = EasingMode.EaseInOut }));
        }
        else
        {
            RollShift.X = 0;
            rollLineBoard.Children.Add(Loop(RollStretch, "Opacity", 1, 0.4, TimeSpan.FromSeconds(2), new SineEase { EasingMode = EasingMode.EaseInOut }));
        }
        rollLineBoard.Begin();
    }

    void HideRollLine()
    {
        rollLineBoard?.Stop();
        rollLineBoard = null;
        RollLine.Visibility = Visibility.Collapsed;
    }

#if KAERI_TESTING
    bool rollDemoDone;

    /// <summary>
    /// A Fixtures run's roll-on: 14 s before the end, so Up next is up and counts to zero by itself,
    /// or with <paramref name="playNow"/> Play now is pressed 4 s later.
    /// </summary>
    async Task RollDemo(bool playNow)
    {
        for (var i = 0; i < 50 && duration <= 0; i++)
            await Task.Delay(100);
        if (duration <= 20)
            return;
        SeekTo(duration - 14);
        HideChrome();
        if (!playNow)
            return;
        await Task.Delay(4000);
        for (var i = 0; i < 30 && upNext is null; i++)
            await Task.Delay(100);
        PlayNext(auto: false);
    }

    /// <summary>A room recording's: Ada's player near the end of the episode, as the room's own seek.</summary>
    internal void ShotNearEnd(double before)
    {
        if (duration > before + 5)
            SeekTo(duration - before);
        HideChrome();
    }
#endif
}
