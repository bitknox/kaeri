// The cast session on Windows: the mini and the controller drawn from the engine's view without
// amplifying it, and the title bar's button from the session and the TVs found.

using Kaeri.App;
using Kaeri.Engine.Ffi;
using Kaeri.Engine.Model;
using Xunit;

namespace Kaeri.App.Tests;

public class CastPainterTests
{
    DateTimeOffset now = new(2026, 11, 15, 20, 0, 0, TimeSpan.Zero);

    ulong rev;

    static FfiCastItem Item(double position = 100, double? duration = 1440, bool paused = false, bool waiting = false, bool loading = false) =>
        new(Id: 900_001, Title: "Made-up Show", Episode: "7", EpisodeTitle: "A Quiet Harbour", Image: null,
            Position: position, Duration: duration, Paused: paused, Waiting: waiting ? 0u : null, Loading: loading);

    /// <summary>A view as the engine sends it: a higher rev each time unless one is given.</summary>
    FfiCastSessionView View(FfiCastItem? item, FfiCastSessionState state = FfiCastSessionState.Playing, Msg? notice = null, ulong? sameRev = null, bool reconnecting = false) =>
        new(State: state, Button: state switch
            {
                FfiCastSessionState.Connecting => FfiCastButton.Connecting,
                FfiCastSessionState.Connected or FfiCastSessionState.Playing => FfiCastButton.Connected,
                _ => FfiCastButton.Hidden,
            },
            Rev: sameRev ?? ++rev, DeviceKey: "cast:living", DeviceName: "Living room", Item: item, Queue: [], Notice: notice,
            Note: null, Level: null, Muted: null, VolumeControl: FfiVolumeControl.Level, OwnReceiver: false, Reconnecting: reconnecting);

    CastPainter Painter() => new(() => now);

    [Fact]
    public void EchoesChangeOnlyWhatTheyChanged()
    {
        var painter = Painter();
        painter.Take(View(Item()));
        var playing = painter.Draw("Living room")!;
        Assert.Equal(CastLine.Playing, playing.Line);
        Assert.False(playing.Dim);
        Assert.Equal("Episode 7 · A Quiet Harbour", playing.EpisodeLine);
        Assert.Equal("1:40", playing.Elapsed);
        Assert.Equal("-22:20", playing.Remaining);
        Assert.Null(playing.Waiting);

        // Paused on the TV: the glyph and the line, nothing else.
        painter.Take(View(Item(paused: true)));
        var paused = painter.Draw("Living room")!;
        Assert.True(paused.Paused);
        Assert.Equal(CastLine.Paused, paused.Line);
        Assert.Equal("Paused on Living room", paused.Status);
        Assert.Equal(playing with { Line = CastLine.Paused, Status = paused.Status, Paused = true }, paused);

        // Playing again, then a status without the media's length: the times stay.
        painter.Take(View(Item()));
        painter.Take(View(Item(duration: null)));
        Assert.Equal(playing, painter.Draw("Living room"));

        // The TV waits for the stream: nothing dims, the playhead holds, and the line comes after 4 s.
        painter.Take(View(Item(waiting: true)));
        Assert.Equal(playing, painter.Draw("Living room"));
        now += TimeSpan.FromSeconds(5);
        var waiting = painter.Draw("Living room")!;
        Assert.Equal(playing with { Waiting = waiting.Waiting }, waiting);
        Assert.Equal("Waiting for Living room · 5 s", waiting.Waiting);
    }

    [Fact]
    public void OnlyLoadingDims()
    {
        var painter = Painter();
        painter.Take(View(Item(position: 0, duration: null, loading: true)));
        var starting = painter.Draw("Living room")!;
        Assert.True(starting.Dim);
        Assert.Equal(CastLine.Starting, starting.Line);
        Assert.Equal("Starting on Living room", starting.Status);
        // The episode line is the episode's from the start, never swapped for a starting line.
        Assert.Equal("Episode 7 · A Quiet Harbour", starting.EpisodeLine);
        painter.Take(View(Item(position: 0)));
        Assert.False(painter.Draw("Living room")!.Dim);
    }

    [Fact]
    public void ThePlayheadRunsOnWhilePlayingAndHoldsWhilePaused()
    {
        var painter = Painter();
        painter.Take(View(Item()));
        now += TimeSpan.FromSeconds(3);
        Assert.Equal(103, painter.Playhead());
        // The same view again, as the watch may send for another change: the playhead keeps going.
        painter.Take(View(Item()));
        now += TimeSpan.FromSeconds(1);
        Assert.Equal(104, painter.Playhead());
        painter.Take(View(Item(position: 104, paused: true)));
        now += TimeSpan.FromSeconds(10);
        Assert.Equal(104, painter.Playhead());
    }

    [Fact]
    public void ASeekAndAPressHoldUntilANewerView()
    {
        var painter = Painter();
        painter.Take(View(Item()));
        painter.HoldSeek(600);
        painter.HoldPause(true);
        Assert.Equal(600, painter.Playhead());
        Assert.True(painter.Draw("Living room")!.Paused);
        Assert.Equal("10:00", painter.Draw("Living room")!.Elapsed);
        // An echo of the state before the seek, at the same rev: the seek and the press stay.
        painter.Take(View(Item(), sameRev: painter.Rev));
        Assert.Equal(600, painter.Playhead());
        Assert.True(painter.Paused);
        painter.Take(View(Item(position: 598, paused: true)));
        Assert.Equal(598, painter.Playhead());
        Assert.True(painter.Paused);
    }

    [Fact]
    public void ACastThatFailedSaysWhy()
    {
        var painter = Painter();
        painter.Take(View(Item()));
        painter.Take(View(Item(), FfiCastSessionState.Error, new Msg.NoticeCastRefused("Living room")));
        var failed = painter.Draw("Living room")!;
        Assert.Equal(CastLine.Failed, failed.Line);
        Assert.Equal("Couldn't start on Living room", failed.Status);
        Assert.False(string.IsNullOrEmpty(failed.Reason));
    }

    [Fact]
    public void NothingLoadedDrawsNothingUnlessJoiningAgain()
    {
        var painter = Painter();
        painter.Take(View(null, FfiCastSessionState.Connected));
        Assert.Null(painter.Draw("Living room"));
        painter.Take(View(null, FfiCastSessionState.Connecting));
        var joining = painter.Draw("Living room", rejoining: true)!;
        Assert.Equal(CastLine.Rejoining, joining.Line);
        Assert.Equal("Reconnecting to Living room", joining.Status);
        Assert.True(joining.Dim);
    }

    [Fact]
    public void TheButtonFollowsTheSessionAndTheTvsFound()
    {
        Assert.Equal(CastButtonState.Hidden, CastPainter.Button(View(null, FfiCastSessionState.Idle), tvsFound: false, rejoining: false, driving: false));
        Assert.Equal(CastButtonState.Available, CastPainter.Button(View(null, FfiCastSessionState.Idle), tvsFound: true, rejoining: false, driving: false));
        Assert.Equal(CastButtonState.Connecting, CastPainter.Button(View(null, FfiCastSessionState.Connecting), tvsFound: true, rejoining: false, driving: false));
        Assert.Equal(CastButtonState.Connecting, CastPainter.Button(View(null, FfiCastSessionState.Idle), tvsFound: false, rejoining: true, driving: false));
        Assert.Equal(CastButtonState.Connected, CastPainter.Button(View(null, FfiCastSessionState.Connected), tvsFound: true, rejoining: false, driving: false));
        Assert.Equal(CastButtonState.Connected, CastPainter.Button(View(Item()), tvsFound: true, rejoining: false, driving: false));
        Assert.Equal(CastButtonState.Connected, CastPainter.Button(View(null, FfiCastSessionState.Idle), tvsFound: true, rejoining: false, driving: true));
    }

    [Fact]
    public void ACastLeftRunningIsNoLongerJoinedOnceTheEngineStopsNamingIt()
    {
        string? left = "cast:living";
        var remote = new TvRemote(() => now);
        remote.LeftRunning(() => left);
        remote.TakeSession(View(null, FfiCastSessionState.Idle));
        Assert.True(remote.Rejoining);
        // A cast sent without a session plays on the TV: the engine names no TV left running.
        left = null;
        remote.TakeSession(View(null, FfiCastSessionState.Idle));
        Assert.False(remote.Rejoining);
        Assert.False(remote.SessionLoaded);

        // A cast from Play on TV says so on its card, with no new view of the session.
        left = "cast:living";
        var playOnTv = new TvRemote(() => now);
        playOnTv.LeftRunning(() => left);
        Assert.True(playOnTv.Rejoining);
        left = null;
        playOnTv.TakeCast(TvWordsTests.Cast(FfiLinkPhase.Connected, TvWordsTests.Now(loading: true)));
        Assert.False(playOnTv.Rejoining);
    }

    [Fact]
    public void ChooseAnotherTvOpensTheChooserWithTheEpisodeFromWhereTheTvWas()
    {
        var remote = new TvRemote(() => now);
        remote.TakeSession(View(Item(position: 600, paused: true)));
        remote.TakeSession(View(Item(position: 600, paused: true), FfiCastSessionState.Error, new Msg.NoticeCastStoppedElsewhere("Living room")));
        remote.ChooseAnotherTv();
        Assert.Equal(TvSheet.Picker, remote.Sheet);
        Assert.Equal(900_001u, remote.Request?.Id);
        Assert.Equal("7", remote.Request?.Episode);
        Assert.Equal(600.0, remote.Request?.From);
    }

    [Fact]
    public void ChooseAnotherTvCarriesTheSecondTheLastTvWasAt()
    {
        var remote = new TvRemote(() => now);
        remote.TakeSession(View(Item(position: 600, paused: true)));
        remote.ChooseAnotherTv();
        var carried = TvRemote.Carried(remote.Request);
        Assert.NotNull(carried);
        Assert.Equal((900_001u, "7", 600.0), (carried.Id, carried.Episode, carried.Position));
        // What the player here plays goes over from its second, or its start.
        Assert.Equal(95.0, TvRemote.Carried(new TvPlay(900_001, "Made-up Show", "7", 95, FromPlayer: true))?.Position);
        Assert.Equal(0.0, TvRemote.Carried(new TvPlay(900_001, "Made-up Show", "7", null, FromPlayer: true))?.Position);
        // A plain Play on TV waits for the TV and plays from where history left it.
        Assert.Null(TvRemote.Carried(new TvPlay(900_001, "Made-up Show", "7")));
        Assert.Null(TvRemote.Carried(null));
    }

    [Fact]
    public void PlayHereMovesToTheTvsSecondOnceItsFileIsOpen()
    {
        var at = new StartAt(900_001, "7", 600);
        // Nothing before this play has started, nor before its length is known.
        Assert.Null(at.Opened(1440));
        Assert.False(at.Started(900_001, "8"));
        Assert.False(at.Started(900_002, "7"));
        Assert.True(at.Started(900_001, "7"));
        Assert.Null(at.Opened(0));
        Assert.Equal(600.0, at.Opened(1440));
        // Never past the end: a second the file is too short for lands just before it.
        var late = new StartAt(900_001, "7", 1438);
        late.Started(900_001, "7");
        Assert.Equal(1435.0, late.Opened(1440));
    }

    [Fact]
    public void PlayHereOverAnotherEpisodeWaitsOutThatFilesLength()
    {
        // The cast-ended notice's Play here, pressed while another episode plays here: the
        // starting screen comes before the engine stops that file, whose length mpv still says.
        var at = new StartAt(900_001, "7", 600);
        Assert.True(at.Started(900_001, "7", holdingFile: true));
        Assert.Null(at.Opened(1320));
        Assert.Null(at.Opened(1320));
        // mpv ends the old file: no length. The next length is the new file's.
        Assert.Null(at.Opened(null));
        Assert.Equal(600.0, at.Opened(1440));
    }

    [Fact]
    public void AReconnectHoldsTheClockAndRejoinsInPlace()
    {
        var painter = Painter();
        painter.Take(View(Item()));
        now += TimeSpan.FromSeconds(4);
        // The connection closes: the clock holds where it stood, the line says so, nothing dims as a start does.
        painter.Take(View(Item(), reconnecting: true));
        now += TimeSpan.FromSeconds(10);
        var reconnecting = painter.Draw("Living room")!;
        Assert.Equal(CastLine.Reconnecting, reconnecting.Line);
        Assert.Equal("Reconnecting to Living room", reconnecting.Status);
        Assert.False(reconnecting.Dim);
        Assert.Equal(104, reconnecting.Position);
        Assert.Null(reconnecting.Waiting);
        // Joined again: the TV's own playhead, playing on.
        painter.Take(View(Item(position: 115)));
        var back = painter.Draw("Living room")!;
        Assert.Equal(CastLine.Playing, back.Line);
        Assert.Equal(115, back.Position);
    }

    [Fact]
    public void AnEndFromOutsideIsCastingStoppedWithTheEpisodeKept()
    {
        foreach (Msg why in new Msg[] { new Msg.NoticeCastLost("Living room"), new Msg.NoticeCastStoppedElsewhere("Living room"), new Msg.NoticeCastTakenOver("Living room") })
        {
            var painter = Painter();
            painter.Take(View(Item()));
            now += TimeSpan.FromSeconds(2);
            painter.Take(View(Item(), reconnecting: true));
            now += TimeSpan.FromSeconds(20);
            painter.Take(View(null, FfiCastSessionState.Error, why));
            var stopped = painter.Draw("Living room")!;
            Assert.Equal(CastLine.Stopped, stopped.Line);
            Assert.Equal("Casting stopped", stopped.Status);
            Assert.Equal(why.Text(), stopped.Reason);
            Assert.Equal("Made-up Show", stopped.Title);
            Assert.Equal(102, stopped.Position);
            Assert.Equal(1440, stopped.Duration);
        }
    }

    [Fact]
    public void ATvHeldWithNothingOnItDrawsOnlyForTheOpenController()
    {
        var painter = Painter();
        painter.Take(View(null, FfiCastSessionState.Connected));
        Assert.Null(painter.Draw("Living room"));
        var idle = painter.Draw("Living room", idle: true)!;
        Assert.Equal(CastLine.Idle, idle.Line);
        Assert.Equal("Connected to Living room", idle.Status);
        Assert.Null(idle.Id);
        Assert.Null(idle.Duration);
    }

    [Fact]
    public void TheFooterKeepsItsPlacesAndOnlyStopCastingTakesInputWhileReconnecting()
    {
        var playing = CastFooter.For(CastLine.Playing);
        Assert.Equal((CastAction.PlayHere, CastAction.StopCasting), (playing.First, playing.Second));
        Assert.False(playing.FirstAccent);
        Assert.Equal(new[] { CastAction.ChooseAnother, CastAction.StopCasting }, playing.More);

        var reconnecting = CastFooter.For(CastLine.Reconnecting);
        Assert.Equal((CastAction.PlayHere, CastAction.StopCasting), (reconnecting.First, reconnecting.Second));
        Assert.False(reconnecting.FirstLive);
        Assert.False(reconnecting.MoreLive);

        var stopped = CastFooter.For(CastLine.Stopped);
        Assert.Equal((CastAction.PlayHere, CastAction.ChooseAnother), (stopped.First, stopped.Second));
        Assert.True(stopped.FirstAccent);
        Assert.Equal(new[] { CastAction.ChooseAnother }, stopped.More);

        var idle = CastFooter.For(CastLine.Idle);
        Assert.Equal((CastAction.ChooseAnother, CastAction.Disconnect), (idle.First, idle.Second));
        Assert.DoesNotContain(CastAction.StopCasting, idle.More);
        Assert.Equal("Disconnect", CastFooter.Words(CastAction.Disconnect));
    }

    [Fact]
    public void TheButtonSaysReconnectingWhileTheTvComesBack()
    {
        var painter = Painter();
        painter.Take(View(Item(), reconnecting: true));
        var state = CastPainter.Button(painter.View, tvsFound: true, rejoining: false, driving: false);
        Assert.Equal(CastButtonState.Connected, state);
        Assert.Equal("Reconnecting to Living room", CastPainter.ButtonName(state, "Living room", painter.Reconnecting));
        painter.Take(View(Item()));
        Assert.Equal("Connected to Living room", CastPainter.ButtonName(state, "Living room", painter.Reconnecting));
        Assert.Equal("Connecting to Living room", CastPainter.ButtonName(CastButtonState.Connecting, "Living room", true));
    }
}
