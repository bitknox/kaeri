namespace Kaeri.App;

/// <summary>
/// Work queued to the window's thread, once the window has closed. An exception that leaves such
/// a callback is no managed error on Windows: WinUI ends the process (0xC000027B) and no handler
/// sees it. F103: closing the window while an invite was open did that. Before the close a
/// callback runs as it always did, nothing caught; after it, a callback doesn't run. A probe run
/// (the Fixtures build) still runs it, to log by name what it throws on a closed window.
/// </summary>
public sealed class WindowQueue(Action<string, Exception?> log, bool probe = false)
{
    volatile bool closed;
    readonly HashSet<string> said = [];

    public bool IsClosed => closed;

    /// <summary>The window is closing: callbacks still queued touch nothing.</summary>
    public void Close() => closed = true;

    /// <summary>Runs <paramref name="act"/> unless the window has closed; true when it ran.</summary>
    public bool Run(string who, Action act)
    {
        if (!closed)
        {
            act();
            return true;
        }
        if (probe)
        {
            try
            {
                act();
            }
            catch (Exception error)
            {
                log($"{who} threw after the window closed", error);
            }
            return false;
        }
        // Said once per kind, so a log shows what still arrives after the close.
        lock (said)
            if (said.Add(who))
                log($"{who} came after the window closed: skipped", null);
        return false;
    }
}
