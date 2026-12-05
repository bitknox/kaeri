// A fixture run's root: new each run, or kept with --home for the session's F5 check (a relaunch
// must find the last run's store to say goodbye to its room), and never the user's own folders.
// Paths only: nothing is created, and the "user" folders are made up.

using Kaeri.App;
using Xunit;

namespace Kaeri.App.Tests;

public class AppDirsTests
{
    static readonly string[] User = [@"C:\Users\viewer\AppData\Roaming\kaeri", @"C:\Users\viewer\AppData\Local\kaeri"];

    [Fact]
    public void WithoutHomeEachRunGetsANewRoot()
    {
        var a = AppDirs.ScratchRoot("app", null, User);
        var b = AppDirs.ScratchRoot("app", "  ", User);
        Assert.NotEqual(a, b);
        Assert.StartsWith(Path.GetTempPath(), a);
        Assert.Contains("kaeri-app-", a);
    }

    [Fact]
    public void HomeIsKeptAsGiven()
    {
        Assert.Equal(@"C:\kaeri\keep-home", AppDirs.ScratchRoot("app", @"C:\kaeri\keep-home", User));
        Assert.Equal(@"C:\kaeri\keep-home", AppDirs.ScratchRoot("app", @"C:\kaeri\keep-home\", User));
    }

    [Fact]
    public void HomeIsNeverTheUsersOwnFolders()
    {
        Assert.Throws<ArgumentException>(() => AppDirs.ScratchRoot("app", @"C:\Users\viewer\AppData\Local\kaeri", User));
        Assert.Throws<ArgumentException>(() => AppDirs.ScratchRoot("app", @"c:\users\viewer\appdata\roaming\KAERI\", User));
        Assert.Throws<ArgumentException>(() => AppDirs.ScratchRoot("app", @"C:\Users\viewer\AppData\Local\kaeri\data", User));
        Assert.Throws<ArgumentException>(() => AppDirs.ScratchRoot("app", @"C:\Users\viewer\AppData", User));
        // A neighbour whose name only starts the same is fine.
        Assert.Equal(@"C:\Users\viewer\AppData\Local\kaeri-keep", AppDirs.ScratchRoot("app", @"C:\Users\viewer\AppData\Local\kaeri-keep", User));
    }

    [Fact]
    public void HomeNeedsAFullPath()
    {
        Assert.Throws<ArgumentException>(() => AppDirs.ScratchRoot("app", @"keep-home", User));
        Assert.Throws<ArgumentException>(() => AppDirs.ScratchRoot("app", @"\kaeri\keep-home", User));
    }
}
