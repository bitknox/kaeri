namespace Kaeri.App;

/// <summary>
/// When the seek preview's second mpv seeks, and how: to the keyframe while the pointer moves,
/// then once, exactly, where it rests. Only the newest aim is kept, one seek is in flight at a
/// time, and nothing is sent before the preview has shown its first frame: a seek that early
/// is lost under the file's own opening (Apple's lesson). Pure, so it is tested without mpv.
/// </summary>
public sealed class PreviewSeeks
{
    /// <summary>How long the pointer stays put before the exact seek.</summary>
    public static readonly TimeSpan Rest = TimeSpan.FromMilliseconds(200);

    /// <summary>The least time between two seeks, so mpv finishes one before the next.</summary>
    public static readonly TimeSpan Gap = TimeSpan.FromMilliseconds(120);

    /// <summary>One seek to send: where, and whether exact or to the keyframe.</summary>
    public readonly record struct Seek(double Seconds, bool Exact);

    readonly object gate = new();
    double? aim;
    DateTime aimedAt, sentAt;
    double? keyframeAt, exactAt;
    bool picture, seeking;

    /// <summary>
    /// A new file opened at <paramref name="seconds"/> (its <c>start</c>, which lands on a
    /// keyframe): no picture yet, and the exact frame still to come.
    /// </summary>
    public void Opened(double seconds, DateTime now)
    {
        lock (gate)
        {
            picture = seeking = false;
            aim = seconds;
            aimedAt = now;
            keyframeAt = seconds;
            exactAt = null;
            sentAt = now;
        }
    }

    /// <summary>The pointer is over <paramref name="seconds"/> now.</summary>
    public void Aim(double seconds, DateTime now)
    {
        lock (gate)
        {
            if (aim != seconds)
                aimedAt = now;
            aim = seconds;
        }
    }

    /// <summary>What mpv said of the file: whether it has shown a frame, and whether a seek is under way.</summary>
    public void Said(bool hasPicture, bool isSeeking)
    {
        lock (gate)
        {
            picture = hasPicture;
            seeking = isSeeking;
        }
    }

    /// <summary>The seek to send now, if any.</summary>
    public Seek? Next(DateTime now)
    {
        lock (gate)
        {
            if (!picture || seeking || aim is not { } at || now - sentAt < Gap)
                return null;
            if (now - aimedAt >= Rest)
            {
                if (exactAt == at)
                    return null;
                exactAt = keyframeAt = at;
                sentAt = now;
                return new Seek(at, true);
            }
            if (keyframeAt == at)
                return null;
            keyframeAt = at;
            exactAt = null;
            sentAt = now;
            return new Seek(at, false);
        }
    }
}
