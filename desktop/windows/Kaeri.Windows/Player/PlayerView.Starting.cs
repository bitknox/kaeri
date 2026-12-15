using System.Diagnostics;
using System.Globalization;
using Kaeri.App;
using Kaeri.Engine.Core;
using Kaeri.Engine.Ffi;
using Kaeri.Engine.Model;
using Kaeri.Windows.Pages;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Shapes;
using global::Windows.Graphics.Imaging;
using global::Windows.Storage.Streams;

namespace Kaeri.Windows.Player;

/// <summary>
/// The starting screen (the starting-screen board). The engine says what a start is doing
/// (<see cref="Event.StartingStep"/>) and the <see cref="StartScreen"/> model decides what the
/// screen shows at each moment; this draws it: the step line and its detail crossfading in place,
/// the way out arriving by time in room kept for it, the 2 px line, Details, and a failure's
/// screen. Nothing in the column moves once a start is on screen: its top is set when the start
/// begins, and what comes later grows downward.
/// </summary>
public sealed partial class PlayerView
{
    StartScreen? start;
    (uint Id, string Episode, double? Resume)? staged;
    FadingText? stepText, detailText;
    DispatcherQueueTimer? startTick;
    readonly Dictionary<StartAction, Button> startButtons = [];
    string startOfflineKey = "", startFailingKey = "";
    string startRowsKey = "";
    readonly List<TextBlock> startRowTimes = [];
    string loaderMode = "";
    double loaderWidth;
    bool startFailedSaid;
    bool startingDemo, movingOn;
    /// <summary>The art and its ground: the art fades in once both are known.</summary>
    bool startArtLoaded, startGroundKnown;
    /// <summary>The column's height when the start began, Details closed: where its top goes.</summary>
    double startColumnHeight;
    /// <summary>
    /// When the next episode was asked for by Up next (Play now or the countdown) or the engine
    /// said it rolls on: the start that follows is a roll-on, whose screen waits 600 ms.
    /// </summary>
    long? rollOnAsked;
    /// <summary>When the roll-on's play was staged: its 600 ms count from here.</summary>
    long? rollOnFrom;
    /// <summary>The roll-on's wait and hold while its start is on screen; none for any other start.</summary>
    RollOnHold? rollOn;
    long rollOnBegan;
    /// <summary>The first frame came while the roll-on's screen still had its 0.6 s to stand.</summary>
    bool startLeaving;
    DispatcherQueueTimer? rollOnClock;
    Action? rollOnNext;

    /// <summary>Whether a start is on screen: its alert is the failure screen's to say.</summary>
    internal bool IsStarting => startingShown && start is not null;

    TimeSpan StartElapsed => StartClock.Since(startingFrom);

    // What the engine says.

    void HeardStart(Event e)
    {
        switch (e)
        {
            case Event.PlaybackStaged st:
                staged = (st.Id, st.Episode, st.Resume);
                // The episode started again, as it does in the other version when nothing played
                // yet: no switch of it is on its way.
                panel.Restarted();
                if (RollOnAsked)
                    rollOnFrom ??= Stopwatch.GetTimestamp();
                if (start is { } open && open.Id == st.Id && open.Episode == st.Episode)
                {
                    // The screen can open before the engine says where it resumes: the row then
                    // gets its Play from the beginning slot, and the kept room with it.
                    var had = open.Resumes;
                    open.ResumeAt = st.Resume;
                    if (open.Resumes != had)
                    {
                        BuildStartRows(open.Resumes);
                        RefreshStart();
                    }
                }
                break;
            case Event.StartingStep step when start is { } s && s.Id == step.Id && s.Episode == step.Episode:
                s.Step(step.Step, step.Line, StartElapsed);
                if (step.Step is StartStep.WaitingForConnection)
                    Say(T.PlayerStartOfflineDetail(s.Episode), assertive: false);
                RefreshStart();
                break;
            case Event.PlaybackEnded { Failure: { } failure, RollingOn: false } when start is { } s:
                s.Fail(failure);
                RefreshStart();
                break;
            case Event.PlaybackEnded { RollingOn: true }:
                // The engine rolls on by itself at the end: its next play is a roll-on.
                AskedRollOn();
                break;
        }
    }

    /// <summary>The next episode was asked for by Up next, or the engine rolls on to it.</summary>
    void AskedRollOn()
    {
        // Up next's PlayNext and the engine's word for it are the same roll-on: the first counts.
        if (RollOnAsked)
            return;
        rollOnAsked = Stopwatch.GetTimestamp();
        rollOnFrom = null;
        ArmRoll();
    }

    /// <summary>A play since asked for in another way (an episode picked, N, Cancel) is no roll-on.</summary>
    void ForgetRollOn()
    {
        rollOnAsked = rollOnFrom = null;
        rollPending = null;
        Interlocked.Exchange(ref rollArmedAt, 0);
    }

    /// <summary>A roll-on was asked for lately: its play is the next one staged.</summary>
    bool RollOnAsked => rollOnAsked is { } asked && Stopwatch.GetElapsedTime(asked) < TimeSpan.FromSeconds(10);

    // The screen opens.

    void BeginStart(PlayerUi.Starting s)
    {
        // A roll-on's screen waits 600 ms on the ground: a warmed next episode goes straight to
        // its picture. Every other start shows its screen at once.
        var rolling = RollOnAsked;
        rollOnBegan = rollOnFrom ?? Stopwatch.GetTimestamp();
        rollOnAsked = rollOnFrom = null;
        rollOnClock?.Stop();
        startLeaving = false;
        // With a picture up it stays until the next episode's first frame, and no screen shows (U1).
        LetRollGo(fade: false);
        var holding = rolling && BeginRollHold(rolling);
        rollOn = rolling && !holding ? new RollOnHold() : null;
        Motion.Set(StartingContent, !rolling);
        var resume = staged is { } st && st.Id == s.Id && st.Episode == s.EpisodeValue ? st.Resume : null;
        // The switch shows the version in force for the session until a stream is found in one.
        start = new StartScreen(s.Id, s.EpisodeValue, resume) { DetailsOpen = DetailsRemembered(), Configured = StartScreen.InForce(ctx?.Known.Settings, ctx?.Known.ShowSheets.GetValueOrDefault(s.Id)) };
        startingEpisode = s.EpisodeValue;
        startingDemo = ctx is { } k && (k.Known.DemoPlay || k.Known.Entries.TryGetValue(s.Id, out var shown) && shown.IsDemo);
        if (ctx is not null)
            ctx.Known.DemoPlay = false;
        startFailedSaid = false;
        StartingShow.Text = s.Title;
        StartingEpisode.Text = Lines.EpisodeNamed(s.EpisodeValue, s.EpisodeTitle);
        StartingCredit.Visibility = startingDemo ? Visibility.Visible : Visibility.Collapsed;
        StartingLoader.Opacity = 1;
        stepText = new FadingText(new(StepRowA, StepA, StepDotA), new(StepRowB, StepB, StepDotB));
        detailText = new FadingText(new(DetailA, DetailA, null), new(DetailB, DetailB, null));
        loaderMode = "";
        BuildStartRows(start.Resumes);
        StartingRows.Children.Clear();
        startRowTimes.Clear();
        startRowsKey = "";
        Motion.Set(StartingDetails, false);
        // The art waits for its ground, then fades in over it.
        startArtLoaded = startGroundKnown = false;
        StartingArt.Source = null;
        StartingArt.Opacity = 0;
        StartingGround.Opacity = StartGround.Normal;
        var art = s.BannerUrl ?? s.CoverUrl;
        ctx?.Art.Bind(art, image =>
        {
            StartingArt.Source = image;
            startArtLoaded = true;
            RevealStartArt();
        });
        if (art is { Length: > 0 })
            ctx?.Art.Bytes(art, bytes => _ = MeasureGround(bytes));
        else
            startGroundKnown = true;
        ShowStarting(holding);
        var frame = start.Frame(TimeSpan.Zero);
        stepText.Reset(frame.Step);
        detailText.Reset(frame.Detail);
        ShowFrame(frame);
        if (rolling)
        {
            // Placed once it shows, when the column can be measured.
            startColumnHeight = 0;
            if (!holding)
                RollOnLater(RollOnHold.Wait, RefreshStart);
        }
        else
        {
            PlaceStartColumn(measure: true);
            Say(T.PlayerStartAnnounce(start.Episode, s.Title), assertive: false);
        }
        startTick ??= MakeStartTick();
        startTick.Start();
    }

    TimeSpan RollOnElapsed => Stopwatch.GetElapsedTime(rollOnBegan);

    /// <summary>Runs <paramref name="then"/> once the roll-on is <paramref name="at"/> old.</summary>
    void RollOnLater(TimeSpan at, Action then)
    {
        if (rollOnClock is null)
        {
            rollOnClock = DispatcherQueue.GetForCurrentThread().CreateTimer();
            rollOnClock.IsRepeating = false;
            rollOnClock.Tick += (_, _) => rollOnNext?.Invoke();
        }
        rollOnClock.Stop();
        rollOnNext = then;
        var wait = at - RollOnElapsed;
        rollOnClock.Interval = wait > TimeSpan.Zero ? wait : TimeSpan.FromMilliseconds(1);
        rollOnClock.Start();
    }

    /// <summary>The roll-on's wait is over, or its start failed: the screen fades in over the ground.</summary>
    void RevealStart(StartScreen s)
    {
        StartingContent.Opacity = 0;
        StartingContent.Visibility = Visibility.Visible;
        PlaceStartColumn(measure: true);
        Motion.FadeIn(StartingContent, Motion.FadeInTime);
        Say(T.PlayerStartAnnounce(s.Episode, StartingShow.Text), assertive: false);
    }

    /// <summary>
    /// The first frame came in under the starting screen. A roll-on's screen that showed stays
    /// its 0.6 s first; one that never showed leaves the ground for the picture at once.
    /// </summary>
    void FirstFrameUnderStart()
    {
        if (rollOn is { } hold)
        {
            var now = RollOnElapsed;
            var leaves = hold.LeavesAt(now);
            if (leaves > now)
            {
                startLeaving = true;
                RollOnLater(leaves, LeaveStart);
                return;
            }
        }
        LeaveStart();
    }

    /// <summary>The screen leaves on the fade-in token (200 ms, decelerating), as the Mac's curtain does.</summary>
    void LeaveStart()
    {
        if (!startingShown)
            return;
        startingShown = false;
        EndStart();
        Motion.Cover(Starting, false, () =>
        {
            if (!startingShown)
                Motion.Set(Starting, false);
        });
    }

    DispatcherQueueTimer MakeStartTick()
    {
        var timer = DispatcherQueue.GetForCurrentThread().CreateTimer();
        timer.Interval = TimeSpan.FromMilliseconds(100);
        timer.Tick += (_, _) => RefreshStart();
        return timer;
    }

    void ShowStarting(bool holding = false)
    {
        startingShown = true;
        startingFrom = StartClock.Now();
        if (holding)
        {
            // The last frame holds instead: nothing of the screen shows unless the roll fails.
            movingOn = startOverPicture = false;
            Motion.Set(Starting, false);
            return;
        }
        ShowPointer();
        if (movingOn || startOverPicture)
        {
            // Moving on to the next episode, or any start over a playing picture: the last frame
            // fades to the ground over 0.25 s (T5).
            movingOn = startOverPicture = false;
            // From where it stands, when the last start's screen is still fading away.
            if (Starting.Visibility == Visibility.Visible)
                Motion.FadeTo(Starting, 1, TimeSpan.FromMilliseconds(250));
            else
                Motion.FadeIn(Starting, TimeSpan.FromMilliseconds(250));
        }
        else
            Motion.Set(Starting, true);
    }

    /// <summary>The start about to show began over a picture already playing.</summary>
    bool startOverPicture;

    /// <summary>
    /// The app is closing. The window disposes the player next, so every clock that reaches it
    /// stops here and the view lets go of it: a tick already queued then finds no player, where
    /// a disposed one would throw inside the timer's callback and end the process.
    /// </summary>
    internal void Quiet()
    {
        LetRollGo(fade: false);
        EndStart();
        Starting.Visibility = Visibility.Collapsed;
        tick.Stop();
        idle.Stop();
        panelPace?.Stop();
        roomTick?.Stop();
        ClosePreview();
        player = null;
    }

    /// <summary>The start is over, by a first frame, a close or a new playback: the clock and the line stop.</summary>
    void EndStart()
    {
        startTick?.Stop();
        rollOnClock?.Stop();
        rollOn = null;
        startLeaving = false;
        loaderMode = "";
        StopLoader();
    }

    /// <summary>The ground by the art's luminance: 55%, or 80% over art that is bright. Set before the art shows.</summary>
    async Task MeasureGround(byte[] bytes)
    {
        try
        {
            using var stream = new InMemoryRandomAccessStream();
            await stream.WriteAsync(System.Runtime.InteropServices.WindowsRuntime.WindowsRuntimeBufferExtensions.AsBuffer(bytes));
            stream.Seek(0);
            var decoder = await BitmapDecoder.CreateAsync(stream);
            var transform = new BitmapTransform { ScaledWidth = 64, ScaledHeight = Math.Max(1, (uint)(64.0 * decoder.PixelHeight / Math.Max(1, decoder.PixelWidth))) };
            var data = await decoder.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore, transform, ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
            var luminance = StartGround.Luminance(data.DetachPixelData(), (int)transform.ScaledWidth, (int)transform.ScaledHeight);
            StartingGround.Opacity = StartGround.For(luminance);
        }
        catch (Exception)
        {
            // Art this cannot read keeps the usual ground.
        }
        startGroundKnown = true;
        RevealStartArt();
    }

    void RevealStartArt()
    {
        if (startArtLoaded && startGroundKnown && StartingArt.Opacity < 1)
            Motion.FadeTo(StartingArt, 1, Motion.FadeInTime);
    }

    // Where the column sits: its top set when the start begins, centred on the column as it is
    // then with the room of every button it can show, and kept while the start lasts.

    void PlaceStartColumn(bool measure)
    {
        var (width, height) = (Starting.ActualWidth, Starting.ActualHeight);
        if (width <= 0 || height <= 0)
            (width, height) = (ActualWidth, ActualHeight);
        if (width <= 0 || height <= 0)
            return;
        StartingColumn.Width = Math.Max(240, Math.Min(520, width - 48));
        if (measure || startColumnHeight <= 0)
        {
            var open = StartingDetails.Visibility == Visibility.Visible;
            StartingDetails.Visibility = Visibility.Collapsed;
            StartingColumn.Measure(new global::Windows.Foundation.Size(StartingColumn.Width, double.PositiveInfinity));
            startColumnHeight = StartingColumn.DesiredSize.Height;
            if (open)
                StartingDetails.Visibility = Visibility.Visible;
        }
        var top = Math.Max(48, (height - startColumnHeight) / 2);
        StartingColumn.Margin = new Thickness(0, top, 0, 24);
    }

    /// <summary>The column follows the window's size, from the height it had when the start began.</summary>
    void OnStartingSized(object sender, SizeChangedEventArgs e) => PlaceStartColumn(measure: startColumnHeight <= 0);

    // The clock and the frame.

    void RefreshStart()
    {
        if (start is not { } s || !startingShown)
            return;
        // A roll-on holding its last frame that fails lets it go at once, for the failure's screen.
        if (rollFrame is not null && s.Failed)
        {
            LetRollGo(fade: false);
            Motion.Set(Starting, true);
            RevealStart(s);
        }
        // A roll-on's screen shows once its wait is over, or at once for a failure.
        if (rollOn is { Shown: false } hold && hold.Due(RollOnElapsed, s.Failed))
            RevealStart(s);
        var at = StartElapsed;
        s.Tick(at);
        ShowFrame(s.Frame(at));
        if (s.SlowAnnouncement(at) is { } slow)
            Say(slow, assertive: false);
    }

    void ShowFrame(StartFrame frame)
    {
        if (stepText is null || detailText is null)
            return;
        var failed = frame.Failure is not null;
        var step = frame.Failure?.Title ?? frame.Step;
        var detail = frame.Failure?.Reason ?? frame.Detail;
        stepText.Set(step, dot: failed, two: false);
        detailText.Set(detail, dot: false, two: failed);
        AutomationProperties.SetName(StartingColumn, detail.Length == 0 ? step : T.PlayerStartStatus(step, detail));
        if (failed && !startFailedSaid)
        {
            startFailedSaid = true;
            Say(T.PlayerStartFailedAnnounce(step, detail), assertive: true);
            ShowPointer();
        }
        ShowLoader(failed ? "gone" : frame.Percent is { } ? "determinate" : "going", frame.Percent);
        ShowButtons(frame);
        ShowDetails(frame);
    }

    // The 2 px line: silk at 14% and a 32% stretch of amber that moves across and back, or, with
    // animation effects off, rests at the start and breathes: 2 s from 100% to 40%, 2 s back.

    Storyboard? loaderBoard;

    void OnLoaderSized(object sender, SizeChangedEventArgs e)
    {
        loaderWidth = e.NewSize.Width;
        var mode = loaderMode;
        loaderMode = "";
        ShowLoader(mode, lastPercent);
    }

    uint? lastPercent;

    void ShowLoader(string mode, uint? percent)
    {
        if (loaderWidth <= 0)
        {
            loaderMode = mode;
            lastPercent = percent;
            return;
        }
        if (mode == "going" && !Motion.Enabled)
            mode = "resting";
        if (mode == "gone")
        {
            if (loaderMode != "gone")
            {
                Motion.FadeTo(StartingLoader, 0, Motion.Standard);
                _ = StopLoaderOnceGone();
            }
            loaderMode = "gone";
            return;
        }
        if (loaderMode == "gone")
            Motion.FadeTo(StartingLoader, 1, Motion.Standard);
        if (mode == "determinate")
        {
            var width = loaderWidth * Math.Clamp((percent ?? 0) / 100.0, 0, 1);
            if (loaderMode != "determinate")
            {
                StopLoader();
                LoaderStretch.Opacity = 1;
                LoaderShift.X = 0;
            }
            var from = LoaderStretch.Width is { } w and > 0 && !double.IsNaN(w) ? w : 0;
            Motion.Ease(LoaderStretch, from, width, value => LoaderStretch.Width = value);
        }
        else if (mode != loaderMode)
        {
            StopLoader();
            LoaderStretch.Width = loaderWidth * 0.32;
            loaderBoard = new Storyboard();
            if (mode == "resting")
            {
                // Reduced motion: no travel; the stretch breathes.
                LoaderShift.X = 0;
                loaderBoard.Children.Add(Loop(LoaderStretch, "Opacity", 1, 0.4, TimeSpan.FromSeconds(2), new SineEase { EasingMode = EasingMode.EaseInOut }));
            }
            else
            {
                LoaderStretch.Opacity = 1;
                loaderBoard.Children.Add(Loop(LoaderShift, "X", 0, loaderWidth * 0.68, TimeSpan.FromSeconds(1.4), new SineEase { EasingMode = EasingMode.EaseInOut }));
            }
            loaderBoard.Begin();
        }
        loaderMode = mode;
        lastPercent = percent;
    }

    /// <summary>The line's loop stops once its fade away is done, so nothing runs under a failure.</summary>
    async Task StopLoaderOnceGone()
    {
        await Task.Delay(Motion.Standard);
        if (loaderMode == "gone")
            StopLoader();
    }

    static DoubleAnimation Loop(DependencyObject target, string property, double from, double to, TimeSpan time, EasingFunctionBase ease)
    {
        var animation = new DoubleAnimation
        {
            From = from,
            To = to,
            Duration = time,
            AutoReverse = true,
            RepeatBehavior = RepeatBehavior.Forever,
            EasingFunction = ease,
            EnableDependentAnimation = true,
        };
        Storyboard.SetTarget(animation, target);
        Storyboard.SetTargetProperty(animation, property);
        return animation;
    }

    void StopLoader()
    {
        loaderBoard?.Stop();
        loaderBoard = null;
    }

    // The way out. The waiting row has a place for each button from the start, in its order, and
    // a button fades in at its place when it applies and away when it stops; the room under the
    // rows is as wide as the widest waiting row can get, so nothing below or beside moves.

    static readonly StartAction[] Waiting = [StartAction.Cancel, StartAction.FromBeginning, StartAction.ChooseSource, StartAction.Details, StartAction.Skip];

    /// <summary>The longest a Skip label runs before it is cut, and the name the kept room is measured with.</summary>
    const double SkipWidest = 180;
    static string SkipRoom => T.PlayerStartSkipSource(new string('m', 12));

    void BuildStartRows(bool resumes)
    {
        startButtons.Clear();
        StartingButtons.Children.Clear();
        StartingRoom.Children.Clear();
        foreach (var action in Waiting)
        {
            if (action == StartAction.FromBeginning && !resumes)
                continue;
            var (label, look) = action switch
            {
                StartAction.Cancel => (T.ActionCancel, StartLook.Quiet),
                StartAction.FromBeginning => (T.PlayerStartFromBeginning, StartLook.Tonal),
                StartAction.ChooseSource => (T.PlayerChooseSource, StartLook.Tonal),
                StartAction.Details => (T.PlayerStartDetails, StartLook.Quiet),
                _ => (SkipRoom, StartLook.Tonal),
            };
            var button = MakeStartButton(new StartButton(action, label, look), detailsOpen: false);
            Present(button, false, at: true);
            startButtons[action] = button;
            StartingButtons.Children.Add(button);
            var room = MakeStartButton(new StartButton(action, label, look), detailsOpen: false);
            room.IsTabStop = false;
            StartingRoom.Children.Add(room);
        }
        StartingOffline.Children.Clear();
        StartingFailing.Children.Clear();
        startOfflineKey = startFailingKey = "";
        ShowRow(StartingButtons);
    }

    /// <summary>A button on show or not: it keeps its place, and an absent one takes no clicks, focus or reading.</summary>
    static void Present(Button button, bool on, bool at = false)
    {
        var shown = button.IsHitTestVisible;
        if (shown == on && !at)
            return;
        button.IsHitTestVisible = on;
        button.IsTabStop = on;
        AutomationProperties.SetAccessibilityView(button, on ? AccessibilityView.Content : AccessibilityView.Raw);
        if (at)
            button.Opacity = on ? 1 : 0;
        else
            Motion.FadeTo(button, on ? 1 : 0, on ? Motion.FadeInTime : Motion.Standard);
    }

    /// <summary>The row on show: the others fade away where they are and stop taking clicks and focus.</summary>
    void ShowRow(WrapRow row)
    {
        foreach (var each in new[] { StartingButtons, StartingOffline, StartingFailing })
        {
            var on = each == row;
            if (each.IsHitTestVisible == on && Math.Abs(each.Opacity - (on ? 1 : 0)) < 0.01)
                continue;
            each.IsHitTestVisible = on;
            foreach (var child in each.Children.OfType<Control>())
                child.IsTabStop = on && (each != StartingButtons || child.IsHitTestVisible);
            AutomationProperties.SetAccessibilityView(each, on ? AccessibilityView.Content : AccessibilityView.Raw);
            Motion.FadeTo(each, on ? 1 : 0, Motion.Standard);
        }
    }

    void ShowButtons(StartFrame frame)
    {
        if (frame.Failure is not null)
        {
            var key = string.Join(",", frame.Buttons.Select(b => b.Action));
            if (key != startFailingKey)
            {
                startFailingKey = key;
                StartingFailing.Children.Clear();
                foreach (var spec in frame.Buttons)
                    StartingFailing.Children.Add(MakeStartButton(spec, frame.DetailsOpen));
            }
            ShowRow(StartingFailing);
            if (FocusManager.GetFocusedElement(XamlRoot) is not Button { Parent: WrapRow { Name: nameof(StartingFailing) } }
                && StartingFailing.Children.FirstOrDefault() is Button primary)
                primary.Focus(FocusState.Programmatic);
            return;
        }
        if (frame.Phase == StartPhase.Waiting)
        {
            var key = string.Join(",", frame.Buttons.Select(b => b.Action));
            if (key != startOfflineKey)
            {
                startOfflineKey = key;
                StartingOffline.Children.Clear();
                foreach (var spec in frame.Buttons)
                    StartingOffline.Children.Add(MakeStartButton(spec, frame.DetailsOpen));
            }
            ShowRow(StartingOffline);
            return;
        }
        ShowRow(StartingButtons);
        foreach (var (action, button) in startButtons)
        {
            var spec = frame.Buttons.FirstOrDefault(b => b.Action == action);
            if (spec is not null)
                DressStartButton(button, spec, frame.DetailsOpen);
            var on = spec is { Shown: true };
            if (!on && button.IsHitTestVisible && button.FocusState != FocusState.Unfocused)
                FocusNextStartButton(action, frame, button.FocusState);
            Present(button, on);
        }
    }

    /// <summary>A button about to hide had focus: it moves on to the next one on show, or back to Cancel.</summary>
    void FocusNextStartButton(StartAction leaving, StartFrame frame, FocusState how)
    {
        var after = Array.IndexOf(Waiting, leaving);
        var next = Waiting.Skip(after + 1)
            .Where(a => frame.Buttons.Any(b => b.Action == a && b.Shown))
            .Select(a => startButtons.GetValueOrDefault(a))
            .FirstOrDefault(b => b is { IsHitTestVisible: true });
        (next ?? startButtons.GetValueOrDefault(StartAction.Cancel))?.Focus(how == FocusState.Keyboard ? FocusState.Keyboard : FocusState.Programmatic);
    }

    Button MakeStartButton(StartButton spec, bool detailsOpen)
    {
        var button = new Button { MinHeight = 34, Padding = new Thickness(14, 0, 14, 0), FontWeight = Microsoft.UI.Text.FontWeights.Bold };
        var action = spec.Action;
        button.Click += (_, _) => StartPressed(action);
        DressStartButton(button, spec, detailsOpen);
        return button;
    }

    void DressStartButton(Button button, StartButton spec, bool detailsOpen)
    {
        var look = $"{spec.Look}{detailsOpen}{spec.Label}";
        if (button.Tag as string == look)
            return;
        button.Tag = look;
        AutomationProperties.SetName(button, spec.Label);
        if (spec.Action == StartAction.Details)
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
            row.Children.Add(new TextBlock { Text = spec.Label });
            row.Children.Add(new FontIcon { Glyph = detailsOpen ? "" : "", FontSize = 10, VerticalAlignment = VerticalAlignment.Center });
            button.Content = row;
        }
        else if (spec.Action == StartAction.Skip)
            button.Content = new TextBlock { Text = spec.Label, MaxWidth = SkipWidest, TextTrimming = TextTrimming.CharacterEllipsis };
        else
            button.Content = spec.Label;
        switch (spec.Look)
        {
            case StartLook.Primary:
                button.Style = Ui.Res<Style>("AccentButtonStyle");
                button.ClearValue(Control.BackgroundProperty);
                button.ClearValue(Control.BorderThicknessProperty);
                break;
            case StartLook.Quiet:
                button.ClearValue(FrameworkElement.StyleProperty);
                button.Background = new SolidColorBrush(global::Windows.UI.Color.FromArgb(0, 0, 0, 0));
                button.BorderThickness = new Thickness(0);
                break;
            default:
                button.ClearValue(FrameworkElement.StyleProperty);
                button.ClearValue(Control.BackgroundProperty);
                button.ClearValue(Control.BorderThicknessProperty);
                break;
        }
    }

    void StartPressed(StartAction action)
    {
        if (start is not { } s)
            return;
        switch (action)
        {
            case StartAction.Cancel or StartAction.Close:
                Close();
                break;
            case StartAction.FromBeginning:
                Send(new PlayerCommand.PlayFromBeginning());
                s.BeginFromStart();
                RefreshStart();
                break;
            case StartAction.Skip:
                Send(new PlayerCommand.SkipSource());
                break;
            case StartAction.ChooseSource or StartAction.ChooseAnother:
                if (ctx is { } c && XamlRoot is { } root)
                    _ = new SourceListDialog(c, root, s.Id, s.Episode).ShowAsync();
                break;
            case StartAction.Details:
                s.DetailsOpen = !s.DetailsOpen;
                RememberDetails(s.DetailsOpen);
                RefreshStart();
                break;
            case StartAction.ShowDownloads:
                Close();
                ctx?.Go("downloads");
                break;
            case StartAction.TryAgain:
                ctx?.Play(s.Id, s.Episode);
                break;
            case StartAction.FixMatch:
                if (ctx is { } m && XamlRoot is { } r)
                    _ = MatchPickerDialog.Open(m, s.Id, StartingShow.Text, r, false);
                break;
            case StartAction.AddStore:
                Close();
                ctx?.Go("stores");
                break;
        }
    }

    // Details: what each source said, and the audio and subtitles this start will use. It opens
    // under the row, which stays where it is.

    void ShowDetails(StartFrame frame)
    {
        var open = frame.DetailsOpen && frame.Buttons.Any(b => b.Action == StartAction.Details);
        if (open && StartingDetails.Visibility != Visibility.Visible)
            Motion.FadeIn(StartingDetails, Motion.Standard);
        else if (!open && StartingDetails.Visibility == Visibility.Visible)
            Motion.HideStandard(StartingDetails);
        var structure = string.Join("|", frame.Rows.Select(r => $"{r.Mark}/{r.Name}/{r.Note}/{r.Skip}"));
        if (structure != startRowsKey)
        {
            // What was there before: a row or a row's Skip that is new fades in, the rest stays.
            var before = startRowsKey.Split('|', StringSplitOptions.RemoveEmptyEntries)
                .Select(r => r.Split('/'))
                .Where(p => p.Length >= 4)
                .ToDictionary(p => p[1], p => p[3].Length > 0);
            startRowsKey = structure;
            StartingRows.Children.Clear();
            startRowTimes.Clear();
            foreach (var row in frame.Rows)
            {
                var (made, skip) = MakeRow(row);
                StartingRows.Children.Add(made);
                if (!before.ContainsKey(row.Name))
                    Motion.FadeIn(made);
                else if (skip is not null && !before[row.Name])
                    Motion.FadeIn(skip);
            }
        }
        else
            for (var i = 0; i < frame.Rows.Count && i < startRowTimes.Count; i++)
                if (startRowTimes[i].Text != frame.Rows[i].Time)
                    startRowTimes[i].Text = frame.Rows[i].Time;
        var known = frame.Translation is not null;
        StartingLanguage.Visibility = known ? Visibility.Visible : Visibility.Collapsed;
        if (frame.Translation is { } translation)
        {
            StartingSub.IsChecked = translation == Kaeri.Engine.Core.Translation.Sub;
            StartingDub.IsChecked = translation == Kaeri.Engine.Core.Translation.Dub;
        }
    }

    (UIElement Row, Button? Skip) MakeRow(StartRow row)
    {
        var grid = new Grid { MinHeight = 28, ColumnSpacing = 10 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var silk = Ui.Res<SolidColorBrush>("SilkBrush").Color;
        var amber = Ui.Res<SolidColorBrush>("AmberBrush").Color;
        var dot = row.Mark switch
        {
            StartMark.Now => Ui.Dot(amber),
            StartMark.Empty => Ui.Dot(Ui.Vermilion),
            StartMark.Rest => Ui.Dot(silk, ring: true),
            _ => Ui.Dot(silk),
        };
        dot.Width = dot.Height = 8;
        dot.Opacity = row.Mark == StartMark.Done ? 0.6 : 1;
        dot.VerticalAlignment = VerticalAlignment.Center;
        grid.Children.Add(dot);
        var text = new TextBlock { VerticalAlignment = VerticalAlignment.Center, TextWrapping = TextWrapping.NoWrap, TextTrimming = TextTrimming.CharacterEllipsis };
        text.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = row.Name, Foreground = Ui.Res<SolidColorBrush>("SilkBrush") });
        if (row.Note.Length > 0)
            text.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = $" · {row.Note}", Foreground = Ui.Res<Brush>("TextFillColorSecondaryBrush") });
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);
        var time = new TextBlock
        {
            Text = row.Time,
            VerticalAlignment = VerticalAlignment.Center,
            Foreground = Ui.Res<Brush>("TextFillColorSecondaryBrush"),
        };
        Microsoft.UI.Xaml.Documents.Typography.SetNumeralAlignment(time, FontNumeralAlignment.Tabular);
        Grid.SetColumn(time, 2);
        grid.Children.Add(time);
        startRowTimes.Add(time);
        Button? skip = null;
        if (row.Skip is { } label)
        {
            skip = new Button
            {
                Content = new TextBlock { Text = label, MaxWidth = SkipWidest, TextTrimming = TextTrimming.CharacterEllipsis },
                MinHeight = 24,
                Padding = new Thickness(8, 0, 8, 0),
            };
            AutomationProperties.SetName(skip, label);
            skip.Click += (_, _) => StartPressed(StartAction.Skip);
            Grid.SetColumn(skip, 3);
            grid.Children.Add(skip);
        }
        return (grid, skip);
    }

    void OnStartingSub(object sender, RoutedEventArgs e) => ChooseStartTranslation(Kaeri.Engine.Core.Translation.Sub);
    void OnStartingDub(object sender, RoutedEventArgs e) => ChooseStartTranslation(Kaeri.Engine.Core.Translation.Dub);

    void ChooseStartTranslation(Kaeri.Engine.Core.Translation translation)
    {
        StartingSub.IsChecked = translation == Kaeri.Engine.Core.Translation.Sub;
        StartingDub.IsChecked = translation == Kaeri.Engine.Core.Translation.Dub;
        // Before a stream has been handed to the player, a choice queued for it would only apply
        // once the old translation's stream opened, or be lost if it failed: the search starts
        // again at once in the new translation, behind the same screen (as the Mac's startWith).
        // So too while it is still searching or once it failed: the switch is the way out when
        // one version has no source.
        if (start is { } s && ctx is { } c && (findingFor is not null || s.Failed || !s.StreamFound))
        {
            still.Input();
            // Sub or dub for this play only (and the episodes it rolls on to): Settings and every
            // other title keep theirs.
            c.Send(new Command.Play(findingFor ?? s.Id, s.Episode, false, translation));
            return;
        }
        Send(new PlayerCommand.Choose(new PlayerChoice.Translation(translation)));
    }

    // What a screen reader hears: the start, the slow moment, the offline wait and a failure.
    // The lines that fade are read as one element, not announced at each step.

    void Say(string text, bool assertive)
    {
        AutomationProperties.SetLiveSetting(StartingAnnouncer, assertive ? AutomationLiveSetting.Assertive : AutomationLiveSetting.Polite);
        StartingAnnouncer.Text = text;
        Announce(StartingAnnouncer);
    }

    // Details stays as the viewer left it, on this device.

    static bool? detailsKept;

    string DetailsFile => System.IO.Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "kaeri", "data", "windows-start-details");

    bool DetailsRemembered()
    {
        // A fixture run keeps nothing on the profile.
        if (ctx?.Options.Fixture == true)
            return detailsKept ?? false;
        return detailsKept ??= SmallFiles.Read(DetailsFile) == "open";
    }

    void RememberDetails(bool open)
    {
        detailsKept = open;
        if (ctx?.Options.Fixture != true)
            SmallFiles.Write(DetailsFile, open ? "open" : "closed");
    }

    /// <summary>One of the two halves of a line: what fades, its text, and the failure's dot.</summary>
    sealed record FadingPage(UIElement Root, TextBlock Text, Ellipse? Dot);

    /// <summary>
    /// Text that changes in place: the new text fades in over the old, where the old one is, on
    /// the standard token, whether or not animation effects are on. A line whose words stay and
    /// whose numbers move changes in place. A change waits out 0.6 s after the one before; the
    /// caller asks again on its next tick, so the newest wins.
    /// </summary>
    sealed class FadingText(FadingPage first, FadingPage second)
    {
        FadingPage on = first, off = second;
        string text = "", key = "";
        long swapped;

        static string Key(string value, bool dot, bool two) =>
            $"{dot}{two}{new string(value.Where(c => !char.IsDigit(c)).ToArray())}";

        /// <summary>The text there from the start, with no fade.</summary>
        public void Reset(string value)
        {
            Dress(on, value, false, false);
            on.Root.Opacity = value.Length > 0 ? 1 : 0;
            Dress(off, "", false, false);
            off.Root.Opacity = 0;
            text = value;
            key = Key(value, false, false);
            swapped = 0;
        }

        static void Dress(FadingPage page, string value, bool dot, bool two)
        {
            page.Text.Text = value;
            page.Text.TextWrapping = two ? TextWrapping.WrapWholeWords : TextWrapping.NoWrap;
            page.Text.MaxLines = two ? 2 : 1;
            if (page.Dot is { } d)
            {
                d.Visibility = dot ? Visibility.Visible : Visibility.Collapsed;
                d.Fill = new SolidColorBrush(Ui.Vermilion);
            }
        }

        public void Set(string value, bool dot, bool two)
        {
            if (value == text)
                return;
            var next = Key(value, dot, two);
            if (text.Length == 0)
            {
                // Arriving: it fades in where it will stay.
                Dress(on, value, dot, two);
                Motion.FadeTo(on.Root, value.Length > 0 ? 1 : 0, Motion.FadeInTime);
            }
            else if (value.Length == 0)
                Motion.FadeTo(on.Root, 0, Motion.Standard);
            else if (next == key)
                Dress(on, value, dot, two);
            else
            {
                if (swapped != 0 && Stopwatch.GetElapsedTime(swapped) < StartScreen.Hold)
                    return;
                Dress(off, value, dot, two);
                Motion.Crossfade(on.Root, off.Root);
                (on, off) = (off, on);
                swapped = Stopwatch.GetTimestamp();
            }
            text = value;
            key = next;
        }
    }

#if KAERI_TESTING
    /// <summary>
    /// <c>--show=starting-&lt;state&gt;[-details][-beginning][-&lt;seconds&gt;][-reduced]</c>: the engine's made-up start in that
    /// state (the names of <see cref="StartingFixture"/>, kebab-cased), played on the wall clock, or,
    /// with a number of seconds (or <c>--still=&lt;seconds&gt;</c>), held still at that moment for a
    /// screenshot: see <see cref="StartStill"/>. With <c>-details</c>, Details opens 5 s in, as the
    /// viewer opens it; with <c>-beginning</c>, Play from the beginning is pressed 4 s in, from the
    /// keyboard, so focus moves on.
    /// </summary>
    internal async Task StartDemo(string what)
    {
        try
        {
            await StartDemoRun(what);
        }
        catch (Exception e)
        {
            KaeriFfiMethods.LogLine(FfiLogLevel.Error, "windows", $"the starting demo failed: {e}");
        }
    }

    async Task StartDemoRun(string what)
    {
        KaeriFfiMethods.LogLine(FfiLogLevel.Info, "windows", $"starting demo {what}");
        var rest = what["starting-".Length..];
        if (rest.EndsWith("-reduced", StringComparison.Ordinal))
        {
            Motion.Override = false;
            rest = rest[..^"-reduced".Length];
        }
        double? freeze = null;
        var cut = rest.LastIndexOf('-');
        if (cut > 0 && double.TryParse(rest[(cut + 1)..], NumberStyles.Float, CultureInfo.InvariantCulture, out var seconds))
        {
            freeze = seconds;
            rest = rest[..cut];
        }
        else if (Options.StillSeconds(ctx?.Options.Still) is { } still)
            freeze = still;
        var beginning = rest.EndsWith("-beginning", StringComparison.Ordinal);
        if (beginning)
            rest = rest[..^"-beginning".Length];
        var details = rest.EndsWith("-details", StringComparison.Ordinal);
        if (details)
            rest = rest[..^"-details".Length];
        StartingFixture? state = rest switch
        {
            "title-lookup" => StartingFixture.TitleLookup,
            "sources-loading" => StartingFixture.SourcesLoading,
            "asking-first" => StartingFixture.AskingFirst,
            "asking-pinned" => StartingFixture.AskingPinned,
            "source-missed" => StartingFixture.SourceMissed,
            "source-failed" => StartingFixture.SourceFailed,
            "sources-resting" => StartingFixture.SourcesResting,
            "slow" => StartingFixture.Slow,
            "finding-peers" => StartingFixture.FindingPeers,
            "peers-known" => StartingFixture.PeersKnown,
            "found" => StartingFixture.Found,
            "fetching-subtitles" => StartingFixture.FetchingSubtitles,
            "another-stream" => StartingFixture.AnotherStream,
            "buffering-torrent" => StartingFixture.BufferingTorrent,
            "buffering-direct" => StartingFixture.BufferingDirect,
            "offline" => StartingFixture.Offline,
            "offline-timed-out" => StartingFixture.OfflineTimedOut,
            "failed-no-episode" => StartingFixture.FailedNoEpisode,
            "failed-no-match" => StartingFixture.FailedNoMatch,
            "failed-unreached" => StartingFixture.FailedUnreached,
            "failed-no-sources" => StartingFixture.FailedNoSources,
            "failed-not-aired" => StartingFixture.FailedNotAired,
            _ => null,
        };
        if (state is not { } fixture)
            return;
        startingHeld = true;
        var events = KaeriFfiMethods.StartingFixture(fixture);
        if (freeze is { } at)
        {
            StartStill(events, at, details);
            return;
        }
        OpenStartDemo();
        if (details)
            _ = OpenDetailsLater();
        if (beginning)
            _ = FromBeginningLater();
        var began = Stopwatch.GetTimestamp();
        foreach (var item in events.OrderBy(e => e.AtMs))
        {
            var wait = TimeSpan.FromMilliseconds(item.AtMs) - Stopwatch.GetElapsedTime(began);
            if (wait > TimeSpan.Zero)
                await Task.Delay(wait);
            Heard([item.Event]);
        }
    }

    /// <summary>
    /// The player opens for the start as the engine's PlayerUi.Starting makes it, with the art of
    /// the scene's first title.
    /// </summary>
    void OpenStartDemo()
    {
        var art = ctx?.Known.Entries.Values.FirstOrDefault();
        Heard([new Event.PlayerUi(1, new PlayerUi.Starting(900_001, "The Lamp Road", "7", "The Lamp Seller", art?.CoverUrl, art?.BannerUrl))]);
    }

    /// <summary>
    /// A still shot of the made-up start at <paramref name="at"/> seconds, on the engine's still
    /// clock, which the screen's seconds read (<see cref="StartClock"/>): the clock is turned on at
    /// the start's nought, held at each event's moment as the event is said, then held at the shot's
    /// moment, so the screen says what it says that long in at once and the same on every run. Only
    /// motion runs on the wall clock: the shot is ready once it settles, about 1.5 s on, when the
    /// log says so.
    /// </summary>
    void StartStill(IEnumerable<FixtureEvent> events, double at, bool details)
    {
        // Turned on by this hold, at nought. A scene held by KAERI_STILL_AT already runs on it: the
        // hold sends that clock on to its moment first, and the start counts from there.
        KaeriFfiMethods.TestingStillClockHold(KaeriFfiMethods.TestingStillClockNowMs() ?? 0);
        var nought = KaeriFfiMethods.TestingStillClockNowMs() ?? 0;
        var moment = (ulong)Math.Round(at * 1000);
        OpenStartDemo();
        foreach (var item in events.OrderBy(e => e.AtMs))
        {
            if (item.AtMs > moment)
                break;
            StepStill(nought, item.AtMs);
            Heard([item.Event]);
        }
        StepStill(nought, moment);
        if (details && start is { } s)
            s.DetailsOpen = true;
        RefreshStart();
        var shown = StartElapsed;
        _ = SettledLater(at, shown);
    }

    /// <summary>
    /// The still clock stepped on to <paramref name="ms"/> into the start, through each moment on
    /// the way where a step line waiting out the last one's hold takes its place, as the wall
    /// clock would pass it: the screen ticks at each.
    /// </summary>
    void StepStill(ulong nought, ulong ms)
    {
        for (var i = 0; i < 64 && start?.ReleaseAt is { } release; i++)
        {
            var due = (ulong)Math.Max(0, Math.Ceiling(release.TotalMilliseconds));
            if (due >= ms)
                break;
            HoldStill(nought + due);
            RefreshStart();
        }
        HoldStill(nought + ms);
        RefreshStart();
    }

    /// <summary>
    /// The still clock held at <paramref name="ms"/>. It reaches the hold at once with nothing of
    /// the scene's own waiting on it, else within a few of its 25 ms rests per wait: this waits for
    /// that, at most a second.
    /// </summary>
    static void HoldStill(ulong ms)
    {
        KaeriFfiMethods.TestingStillClockHold(ms);
        var until = Stopwatch.GetTimestamp() + Stopwatch.Frequency;
        while ((KaeriFfiMethods.TestingStillClockNowMs() ?? ms) < ms && Stopwatch.GetTimestamp() < until)
            Thread.Sleep(5);
    }

    async Task SettledLater(double at, TimeSpan shown)
    {
        // The crossfades (0.6 s apart at most) and the arrivals' fade-ins have run by then.
        await Task.Delay(TimeSpan.FromSeconds(1.5));
        KaeriFfiMethods.LogLine(FfiLogLevel.Info, "windows",
            $"still start at {at.ToString(CultureInfo.InvariantCulture)} s: settled, the screen reads {shown.TotalSeconds.ToString("0.0", CultureInfo.InvariantCulture)} s");
    }

    async Task FromBeginningLater()
    {
        await Task.Delay(TimeSpan.FromSeconds(4));
        if (startButtons.TryGetValue(StartAction.FromBeginning, out var button) && button.IsHitTestVisible)
            button.Focus(FocusState.Keyboard);
        StartPressed(StartAction.FromBeginning);
    }

    async Task OpenDetailsLater()
    {
        await Task.Delay(TimeSpan.FromSeconds(5));
        if (start is { DetailsOpen: false })
            StartPressed(StartAction.Details);
    }
#endif
}
