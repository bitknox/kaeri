namespace Kaeri.Windows;

/// <summary>
/// The command line. The user's own run takes none. The testing build adds the fixture scenes,
/// for screenshots and for trying a screen on the fake AniList without touching the profile:
/// <c>kaeri.exe --scene=watching --page=calendar</c>, or
/// <c>kaeri.exe --scene=playing --media=C:\clip.mp4 --play</c>.
/// </summary>
/// <param name="Scene">fresh, watching, sourceless, unsure (a source ahead cannot choose the finished title's match), playing, sourcesloading (playing, with six more sources that answer the Sources tab at set times), demo-only, demo-played, demo-and-store, demo-removed, subtitle-styled, crash-off, crash-saved, crash-held, missing-episode (title 900002's episode 6 aired 25 minutes ago and no source has it), sync-other-group, sync-other-group-offline, sync-other-group-refused (a Google Drive folder that holds another group, for Start over without the key) or sync-started-over (another device started sync over): the testing engine's scenes.</param>
/// <param name="Media">The file every episode streams in the playing and sourcesloading scenes.</param>
/// <param name="Page">The destination to open: home, downloads, providers, stores, search, seasonal, calendar, library or settings.</param>
/// <param name="Title">An AniList id whose title page opens over the page.</param>
/// <param name="Query">What the search page searches for.</param>
/// <param name="Play">Play the first title in Continue once it is there.</param>
/// <param name="Pane">The settings pane to open.</param>
/// <param name="Width">The window's width in effective pixels, or as wide as the work area holds.</param>
/// <param name="KeepControls">The player's controls stay up, for a screenshot.</param>
/// <param name="Downloads">Seed the fixture's downloads before the scene starts.</param>
/// <param name="AskClose">Close the window once it is up, to show what closing asks.</param>
/// <param name="Showcase">Testing build: invented providers, stores, downloads and seeding on screen.</param>
/// <param name="Join">Testing build: open the join-store dialog with an invite already pasted.</param>
/// <param name="Select">The row to select on Providers or Plugin stores, by id.</param>
/// <param name="Show">A player state to bring up for a screenshot: still, mini, preview or idle; with --welcome, the page: anilist or sources.</param>
/// <param name="Welcome">Show the first-launch pages, which a fixture run otherwise skips.</param>
/// <param name="Offline">Tell the engine there is no network, to show the offline states.</param>
/// <param name="Shortcuts">Open the keyboard shortcuts dialog once the window is up.</param>
/// <param name="UpdateFrom">Testing build: an installer to offer as a newer release, <c>&lt;url&gt;,&lt;sha256&gt;,&lt;size&gt;,&lt;version&gt;</c>, fetched and installed for real.</param>
/// <param name="Language">Testing build: the language to show this run, such as <c>qps-ploc</c> for the pseudo-locale; never saved.</param>
/// <param name="Hide">Testing build: titles to hide from Continue at start, <c>id,id</c>, so a short queue leaves room for Up next.</param>
/// <param name="UpNext">Testing build: show made-up suggestions under Continue, <c>signed-in</c>, <c>signed-out</c> or <c>fallback</c>, because the fixture catalogue has too few titles for the engine to suggest any.</param>
/// <param name="CrashProbe">Testing build: raise one made-up exception through the crash guard a few seconds after start, so a Fixtures run can check that nothing is kept with saving off.</param>
/// <param name="Work">Testing build: a reading series whose page opens over the page, such as <c>a:900301</c>.</param>
/// <param name="Read">Testing build: open the reader on a series, <c>work</c> or <c>work,chapter</c>, where it was left.</param>
/// <param name="Send">Testing build: a Send to e-reader dialog in a state for a screenshot: preparing, waiting, failed or ready.</param>
/// <param name="Feed">Testing build: the feed pane told as on or paused, never switched on.</param>
/// <param name="Still">Testing build: a still shot at that many seconds (<c>24</c>, <c>0.3</c>) on the engine's still clock. With <c>--show=starting-&lt;state&gt;</c> the made-up start is held at that moment, as a <c>-&lt;seconds&gt;</c> suffix holds it; with any other scene the scene's made-up waits (mock sources, a slow fake AniList) are held there from the start, as <c>KAERI_STILL_AT</c> holds them. Without it everything runs on the wall clock, as recordings need.</param>
/// <param name="RoomLive">Testing build: <c>--room-live</c>, for the cross-device session. Rooms use the release's public relays (<c>testing_room_public_relays</c>, called before the engine starts). Every episode of the watching scene streams <c>--media</c>. No fake room starts, and the session driver's pipe (<see cref="SessionDrive"/>) opens.</param>
/// <param name="Muted">Testing build: <c>--muted</c>, the player starts with mpv's own mute on (<c>mute=yes</c>) and its audio output running, so a session's apps play silently without anything touching the machine's volume.</param>
/// <param name="Home">Testing build: <c>--home=&lt;dir&gt;</c>, a fixture scene's root kept between runs instead of a new temporary one, so a relaunch finds the last run's store (the session's F5 check). A full path; never the profile's own folders (<see cref="Kaeri.App.AppDirs.ScratchRoot"/>).</param>
/// <param name="Opens">The link the app was opened with, a <c>kaeri://</c> link, a magnet link or a torrent file, as the installer's <c>kaeri.exe "%1"</c> hands it over.</param>
public sealed record Options(
    string? Scene, string? Media, string? Page, uint? Title, string? Query, bool Play,
    string? Pane, int? Width, int? Height, bool KeepControls, bool Downloads, bool AskClose,
    bool Showcase = false, bool Join = false, string? Select = null, string? Show = null,
    bool Welcome = false, bool Offline = false, bool Shortcuts = false, string? Opens = null, string? UpdateFrom = null, string? Language = null, string? Hide = null, string? UpNext = null, bool CrashProbe = false,
    string? Work = null, string? Read = null, string? Send = null, string? Feed = null, string? Still = null, bool RoomLive = false, bool Muted = false, string? Home = null)
{
    public bool Fixture => Scene is not null;

    /// <summary><c>--still</c>'s seconds, or none when it is missing or not a number of seconds.</summary>
    public static double? StillSeconds(string? still) =>
        double.TryParse(still, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var seconds)
        && double.IsFinite(seconds) && seconds >= 0 ? seconds : null;

    public static Options Parse(IEnumerable<string> args)
    {
        string? scene = null, media = null, page = null, query = null, pane = null, select = null, show = null, updateFrom = null, language = null, hide = null, upNext = null;
        string? work = null, read = null, send = null, feed = null, still = null, home = null;
        uint? title = null;
        int? width = null, height = null;
        bool play = false, keep = false, downloads = false, askClose = false, showcase = false, join = false;
        bool welcome = false, offline = false, shortcuts = false, crashProbe = false, roomLive = false, muted = false;
        var opens = Kaeri.App.Link.InArguments(args);
        foreach (var arg in args)
        {
            var (name, value) = arg.Split('=', 2) is [var n, var v] ? (n, v) : (arg, "");
            switch (name)
            {
                case "--scene": scene = value; break;
                case "--media": media = value; break;
                case "--page": page = value; break;
                case "--title": title = uint.TryParse(value, out var t) ? t : null; break;
                case "--query": query = value; break;
                case "--play": play = true; break;
                case "--pane": pane = value; break;
                case "--keep-controls": keep = true; break;
                case "--downloads": downloads = true; break;
                case "--close": askClose = true; break;
                case "--showcase": showcase = true; break;
                case "--join": join = true; break;
                case "--select": select = value; break;
                case "--show": show = value; break;
                case "--welcome": welcome = true; break;
                case "--offline": offline = true; break;
                case "--shortcuts": shortcuts = true; break;
                case "--update-from": updateFrom = value; break;
#if KAERI_TESTING
                case "--language": language = value; break;
                case "--hide": hide = value; break;
                case "--up-next": upNext = value; break;
                case "--crash-probe": crashProbe = true; break;
                case "--work": work = value; break;
                case "--read": read = value; break;
                case "--send": send = value; break;
                case "--feed": feed = value; break;
                case "--still": still = value; break;
                case "--room-live": roomLive = true; break;
                case "--muted": muted = true; break;
                case "--home": home = value; break;
                // A change AniList kept refusing until it stopped being sent, which the scene
                // reads from the environment, for the one-time notice's shots.
                case "--dropped": Environment.SetEnvironmentVariable("KAERI_FIXTURES_DROPPED", "1"); break;
                // Every fade and ease this many times slower, for a motion run shot a second apart.
                case "--motion-scale": Environment.SetEnvironmentVariable("KAERI_MOTION_SCALE", value); break;
                // A roll-on's next episode this many ms slow to load, for the held frame's loading line.
                case "--roll-delay": Environment.SetEnvironmentVariable("KAERI_ROLL_DELAY_MS", value); break;
#endif
                case "--size":
                    if (value.Split('x') is [var w, var h] && int.TryParse(w, out var wi) && int.TryParse(h, out var hi))
                        (width, height) = (wi, hi);
                    break;
            }
        }
        return new(scene, media, page, title, query, play, pane, width, height, keep, downloads, askClose, showcase, join, select, show, welcome, offline, shortcuts, opens, updateFrom, language, hide, upNext, crashProbe, work, read, send, feed, still, roomLive, muted, home);
    }
}
