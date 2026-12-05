using Kaeri.App;
using Xunit;

namespace Kaeri.App.Tests;

/// <summary>F103: a callback queued to the window's thread must not run once the window has closed.</summary>
public class WindowQueueTests
{
    [Fact]
    public void AfterTheCloseNothingQueuedRunsAndEachKindIsSaidOnce()
    {
        var logged = new List<(string What, Exception? Error)>();
        var queue = new WindowQueue((what, error) => logged.Add((what, error)));
        var runs = 0;

        Assert.True(queue.Run("the seek", () => runs++));
        queue.Close();
        Assert.False(queue.Run("the seek", () => runs++));
        Assert.False(queue.Run("the seek", () => runs++));
        Assert.False(queue.Run("the player's state", () => throw new InvalidOperationException("the view is gone")));

        Assert.Equal(1, runs);
        Assert.True(queue.IsClosed);
        Assert.Equal(["the seek", "the player's state"], logged.Select(l => l.What.Split(" came")[0]));
        Assert.All(logged, l => Assert.Null(l.Error));
    }

    /// <summary>
    /// F103's path: Shutdown stops the player, mpv says its host closed, and that event, queued to
    /// the window's thread, hid the player into the closed window: SetTitleBar threw this from a
    /// dispatcher callback, which ends the process.
    /// </summary>
    [Fact]
    public void ThePlayersHostClosedAfterTheWindowClosedReachesNoView()
    {
        var queue = new WindowQueue((_, _) => { });
        var hid = false;
        queue.Close();

        var ran = queue.Run("the player's event", () =>
        {
            hid = true;
            throw new System.Runtime.InteropServices.COMException(
                "The WinUI Desktop Window object has already been closed.", unchecked((int)0x800710DD));
        });

        Assert.False(ran);
        Assert.False(hid);
    }

    /// <summary>The drop is keyed on the window's close, not the player's: mpv closing mid-session still hides the player.</summary>
    [Fact]
    public void APlayerClosedWhileTheWindowStaysOpenStillHides()
    {
        var queue = new WindowQueue((_, _) => { });
        var hid = false;

        Assert.True(queue.Run("the player's event", () => hid = true));
        Assert.True(hid);
        Assert.False(queue.IsClosed);
    }

    [Fact]
    public void BeforeTheCloseNothingIsSwallowed()
    {
        var queue = new WindowQueue((_, _) => { });

        Assert.Throws<InvalidOperationException>(() => queue.Run("the seek", () => throw new InvalidOperationException()));
    }

    [Fact]
    public void AProbeRunSaysWhatThrowsAfterTheCloseByName()
    {
        var logged = new List<(string What, Exception? Error)>();
        var queue = new WindowQueue((what, error) => logged.Add((what, error)), probe: true);
        queue.Close();

        Assert.False(queue.Run("the player's state", () => throw new InvalidOperationException("the view is gone")));

        var (what, error) = Assert.Single(logged);
        Assert.StartsWith("the player's state threw", what);
        Assert.IsType<InvalidOperationException>(error);
    }
}
