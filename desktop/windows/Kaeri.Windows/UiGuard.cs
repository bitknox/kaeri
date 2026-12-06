using Kaeri.App;
using Kaeri.Engine.Ffi;

namespace Kaeri.Windows;

/// <summary>
/// The window's <see cref="WindowQueue"/>: callbacks queued to its thread that can arrive after it
/// closed run through it. The Fixtures build probes: it runs them still, and logs what throws.
/// </summary>
static class UiGuard
{
#if KAERI_TESTING
    static readonly WindowQueue queue = new(Log, probe: true);
#else
    static readonly WindowQueue queue = new(Log);
#endif

    public static void Closed() => queue.Close();

    public static bool IsClosed => queue.IsClosed;

    public static void Run(string who, Action act) => queue.Run(who, act);

    static void Log(string what, Exception? error)
    {
        App.FixtureLog(what, error);
        try
        {
            KaeriFfiMethods.LogLine(error is null ? FfiLogLevel.Info : FfiLogLevel.Error, "windows", error is null ? what : $"{what}: {error}");
        }
        catch (Exception)
        {
            // The engine's log has closed.
        }
    }
}
