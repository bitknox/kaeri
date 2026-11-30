using Kaeri.App;
using Kaeri.Engine.Ffi;
using Kaeri.Engine.Model;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml.Controls;

namespace Kaeri.Windows.Player;

/// <summary>
/// The frame under the pointer on the timeline, from a second mpv that is never heard: video
/// only, paused, no audio or subtitles, opened on the first hover of a file and kept for the
/// next ones, closed with the file. While the pointer moves it seeks to keyframes; once it rests,
/// once, exactly, so a file with few keyframes still shows the frame asked for. Only the newest
/// aim is kept, and none is sent before the first frame (<see cref="PreviewSeeks"/>), as Apple's
/// and Android's previews do.
/// </summary>
sealed class SeekPreview : IDisposable
{
    /// <summary>The preview's own playback number: the engine knows no such playback and drops its reports.</summary>
    const ulong Playback = 0x7FFF_0000_0001;

    /// <summary>Hears only whether the file has a picture yet and whether a seek is under way.</summary>
    sealed class Watch(PreviewSeeks seeks) : FfiPlayerSink
    {
        public void Event(FfiPlayerEvent e)
        {
            if (e is FfiPlayerEvent.State { StateValue: var s })
                seeks.Said(s.HasPicture, s.Seeking);
        }
    }

    readonly FfiEngine engine;
    readonly SwapChainPanel panel;
    readonly DispatcherQueueTimer pump;
    readonly SwapchainAsk ask;
    FfiPlayer? player;
    PreviewSource? source;
    readonly SwapchainFit fit = new();
    double openedScale;
    readonly PreviewSeeks seeks = new();
    bool opened;

    readonly string? cacheDir;

    public SeekPreview(FfiEngine engine, SwapChainPanel panel, DispatcherQueue queue, string? cacheDir)
    {
        this.engine = engine;
        this.cacheDir = cacheDir;
        this.panel = panel;
        ask = new SwapchainAsk(queue);
        pump = queue.CreateTimer();
        pump.Interval = TimeSpan.FromMilliseconds(80);
        pump.Tick += (_, _) => Pump();
    }

    /// <summary>Whether a player is up for previews at all.</summary>
    public bool Alive => player is not null;

    /// <summary>Show the frame at <paramref name="seconds"/> of <paramref name="from"/>.</summary>
    public void Show(double seconds, PreviewSource from, double scale)
    {
        // Its buffers are sized for the scale it opened at, so another display's scale opens it again.
        if (player is null || source != from || Math.Abs(scale - openedScale) > 0.001)
            Open(from, seconds, scale);
        seeks.Aim(seconds, DateTime.UtcNow);
        if (!pump.IsRunning)
            pump.Start();
    }

    void Open(PreviewSource from, double seconds, double scale)
    {
        Close();
        try
        {
            // As Android's preview: software decoding the fast way, and almost no buffer, since it
            // only ever wants the frame under the pointer. hr-seek=no makes a time-pos set land on
            // the keyframe while the pointer moves; the exact seek asks for exact by itself. With mpv's defaults a stream's
            // preview held about 900 MB beside the player's own. The shaders come from the
            // player's cache, so they are not compiled again for each file.
            player = new FfiPlayer(new FfiPlayerOptions(
                Video: new FfiVideo.Composition((uint)(160 * scale), (uint)(90 * scale)),
                Hwdec: "no",
                CacheDir: cacheDir,
                AudioOutput: "null",
                LogLevel: "error",
                Extra:
                [
                    new MpvOption("aid", "no"), new MpvOption("sid", "no"), new MpvOption("hr-seek", "no"),
                    new MpvOption("osd-level", "0"), new MpvOption("keep-open", "yes"), new MpvOption("pause", "yes"),
                    new MpvOption("vd-lavc-threads", "2"), new MpvOption("vd-lavc-fast", "yes"),
                    new MpvOption("vd-lavc-skiploopfilter", "all"), new MpvOption("demuxer-readahead-secs", "0"),
                    new MpvOption("demuxer-max-bytes", "4MiB"), new MpvOption("demuxer-max-back-bytes", "0"),
                ]), engine, new Watch(seeks));
            player.CompositionSize((uint)(160 * scale), (uint)(90 * scale));
            player.Display((uint)(160 * scale), (uint)(90 * scale), scale, null, SoftwareRenderer.On);
            source = from;
            openedScale = scale;
            MpvOption[] options = [.. from.Options, new MpvOption("start", seconds.ToString(System.Globalization.CultureInfo.InvariantCulture))];
            player.Apply(Playback, [new PlayerOp.Open(false, null, null), new PlayerOp.Load(from.Url, options)]);
            // The file opens on the keyframe at `start`: the exact frame follows once it shows.
            seeks.Opened(seconds, DateTime.UtcNow);
            opened = true;
        }
        catch (Exception e)
        {
            KaeriFfiMethods.LogLine(FfiLogLevel.Warn, "windows", $"the seek preview did not open: {e.Message}");
            Close();
        }
    }

    void Pump()
    {
        if (player is null)
        {
            pump.Stop();
            return;
        }
        Bind();
        if (opened && seeks.Next(DateTime.UtcNow) is { } seek)
        {
            try
            {
                player.Apply(Playback, [seek.Exact
                    ? new PlayerOp.Seek(seek.Seconds, true)
                    : new PlayerOp.Set("time-pos", new MpvValue.Double(seek.Seconds))]);
            }
            catch (Exception)
            {
                // Closed under it: the next hover opens again.
            }
        }
    }

    /// <summary>
    /// Hand mpv's swapchain to the panel once it has made one, asked off the UI thread. Its
    /// buffers are in physical pixels, so it gets the inverse of the panel's scale, as the
    /// player's does (<see cref="Dxgi.Fit"/>).
    /// </summary>
    void Bind()
    {
        if (player is not { } asked)
            return;
        ask.Ask(asked, swapchain =>
        {
            if (player != asked)
                return;
            try
            {
                Dxgi.Fit(panel, swapchain, fit);
            }
            catch (Exception e)
            {
                KaeriFfiMethods.LogLine(FfiLogLevel.Warn, "windows", $"binding the preview's swapchain failed: {e.Message}");
            }
        });
    }

    /// <summary>Done with this file, or with previews: that mpv shuts down.</summary>
    public void Close()
    {
        pump.Stop();
        opened = false;
        fit.Reset();
        source = null;
        if (player is { } old)
        {
            player = null;
            try
            {
                old.Shutdown();
                old.Dispose();
            }
            catch (Exception)
            {
                // Already gone.
            }
        }
    }

    public void Dispose() => Close();
}
