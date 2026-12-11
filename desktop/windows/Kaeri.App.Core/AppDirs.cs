using Kaeri.Engine.Ffi;

namespace Kaeri.App;

/// <summary>
/// Where the engine keeps its files. The user's own run uses the profile's folders, as Windows
/// apps do: the config roams with the profile, the database and the cache stay on this machine.
/// A fixture run keeps everything under a temporary root, never the profile.
/// </summary>
public static class AppDirs
{
    public static FfiDirs User()
    {
#if KAERI_TESTING
        // A copy of a profile, for trying a testing build on real sources and the real network
        // while the installed app keeps the profile itself.
        if (Environment.GetEnvironmentVariable("KAERI_PROFILE_ROOT") is { Length: > 0 } copy)
            return Under(copy);
#endif
        var roaming = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
        var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        return new FfiDirs(
            Config: Path.Combine(roaming, "kaeri"),
            Data: Path.Combine(local, "kaeri", "data"),
            Cache: Path.Combine(local, "kaeri", "cache"));
    }

    /// <summary>The engine's folders under <paramref name="root"/>.</summary>
    public static FfiDirs Under(string root) =>
        new(Config: Path.Combine(root, "config"), Data: Path.Combine(root, "data"), Cache: Path.Combine(root, "cache"));

    /// <summary>A new root in the temporary folder for a run that is not the user's own.</summary>
    public static string NewScratchRoot(string what) =>
        Path.Combine(Path.GetTempPath(), $"kaeri-{what}-{Guid.NewGuid():N}");

    /// <summary>
    /// A fixture run's root: <paramref name="kept"/> when given (testing builds' <c>--home</c>, so a
    /// relaunch finds the last run's store, as the session's F5 check needs: a fresh root has no
    /// room to say goodbye to), else a new scratch root. A kept root must be a full path, and never
    /// one of <paramref name="userRoots"/> (the profile's own <c>kaeri</c> folders), inside one, or
    /// holding one.
    /// </summary>
    public static string ScratchRoot(string what, string? kept, params string[] userRoots)
    {
        if (string.IsNullOrWhiteSpace(kept))
            return NewScratchRoot(what);
        if (!Path.IsPathFullyQualified(kept))
            throw new ArgumentException($"--home needs a full path, not {kept}");
        var root = Path.TrimEndingDirectorySeparator(Path.GetFullPath(kept));
        foreach (var user in userRoots)
        {
            var own = Path.TrimEndingDirectorySeparator(Path.GetFullPath(user));
            if (root.Equals(own, StringComparison.OrdinalIgnoreCase)
                || root.StartsWith(own + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)
                || own.StartsWith(root + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase))
                throw new ArgumentException($"--home {kept} is, is inside or holds the user's own folder {user}");
        }
        return root;
    }

    /// <summary>The profile's own <c>kaeri</c> folders, which a fixture run never uses.</summary>
    public static string[] UserRoots() =>
    [
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "kaeri"),
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "kaeri"),
    ];
}
