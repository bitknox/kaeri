// The seek preview's seeks (F36): keyframes while the pointer moves, one exact seek where it
// rests, the newest aim only, and none before the preview's first frame.

using Kaeri.App;
using Xunit;

namespace Kaeri.App.Tests;

public class PreviewSeeksTests
{
    static readonly DateTime T0 = new(2026, 1, 1, 0, 0, 0, DateTimeKind.Utc);
    static DateTime At(int ms) => T0.AddMilliseconds(ms);

    [Fact]
    public void NothingIsSentBeforeTheFirstFrame()
    {
        var seeks = new PreviewSeeks();
        seeks.Opened(5, At(0));
        seeks.Aim(9, At(10));
        Assert.Null(seeks.Next(At(400)));
        seeks.Said(hasPicture: true, isSeeking: false);
        Assert.Equal(new PreviewSeeks.Seek(9, true), seeks.Next(At(410)));
    }

    [Fact]
    public void TheOpeningKeyframeIsFollowedByTheExactFrameOnceItShows()
    {
        // F36: the file opens at its `start`, on the keyframe before 0:05 (or after it); the
        // pointer has not moved, so once a frame shows the preview seeks there exactly.
        var seeks = new PreviewSeeks();
        seeks.Opened(5, At(0));
        seeks.Said(hasPicture: true, isSeeking: false);
        Assert.Null(seeks.Next(At(150)));
        Assert.Equal(new PreviewSeeks.Seek(5, true), seeks.Next(At(250)));
        Assert.Null(seeks.Next(At(600)));
    }

    [Fact]
    public void MovingSeeksToKeyframesAndRestingSeeksExactlyOnce()
    {
        var seeks = new PreviewSeeks();
        seeks.Opened(10, At(0));
        seeks.Said(hasPicture: true, isSeeking: false);
        seeks.Aim(20, At(100));
        Assert.Equal(new PreviewSeeks.Seek(20, false), seeks.Next(At(130)));
        // Within the gap nothing more goes, and the newest aim replaces the ones before it.
        seeks.Aim(30, At(140));
        seeks.Aim(40, At(160));
        Assert.Null(seeks.Next(At(200)));
        Assert.Equal(new PreviewSeeks.Seek(40, false), seeks.Next(At(260)));
        // Resting on 40: one exact seek, then nothing.
        Assert.Equal(new PreviewSeeks.Seek(40, true), seeks.Next(At(400)));
        Assert.Null(seeks.Next(At(900)));
    }

    [Fact]
    public void ASeekUnderWayHoldsTheNext()
    {
        var seeks = new PreviewSeeks();
        seeks.Opened(10, At(0));
        seeks.Said(hasPicture: true, isSeeking: true);
        seeks.Aim(50, At(10));
        Assert.Null(seeks.Next(At(500)));
        seeks.Said(hasPicture: true, isSeeking: false);
        Assert.Equal(new PreviewSeeks.Seek(50, true), seeks.Next(At(510)));
    }
}
