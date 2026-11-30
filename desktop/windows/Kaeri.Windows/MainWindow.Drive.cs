#if KAERI_TESTING
using System.IO.Pipes;
using System.Text;
using Kaeri.App;
using Kaeri.Engine.Ffi;
using Kaeri.Engine.Model;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;

namespace Kaeri.Windows;

/// <summary>
/// Testing build, <c>--room-live</c> only: the cross-device session's driver reaches the app here.
/// A named pipe, <c>kaeri-session-drive</c>, takes one line per connection, <c>verb [args]</c>,
/// and answers one line, <c>OK &lt;verb&gt; &lt;epoch ms&gt; [detail]</c> or
/// <c>FAIL &lt;verb&gt; &lt;reason&gt;</c>. The epoch is this machine's clock when the press was
/// made. desktop/windows/scripts/session-drive/ has the guest's side and the host's.
/// </summary>
static class SessionDrive
{
    public const string Pipe = "kaeri-session-drive";

    /// <summary>The name this device takes in rooms it starts or joins.</summary>
    public const string Name = "Windows";

    public static void Start(MainWindow window, FfiDirs dirs)
    {
        var ui = window.DispatcherQueue;
        KaeriFfiMethods.LogLine(FfiLogLevel.Info, "windows", $"session drive: listening on \\\\.\\pipe\\{Pipe}");
        var thread = new Thread(() => Serve(window, ui, dirs)) { IsBackground = true, Name = "session drive" };
        thread.Start();
    }

    static void Serve(MainWindow window, DispatcherQueue ui, FfiDirs dirs)
    {
        while (true)
        {
            try
            {
                using var pipe = new NamedPipeServerStream(Pipe, PipeDirection.InOut, 1, PipeTransmissionMode.Byte);
                pipe.WaitForConnection();
                var reader = new StreamReader(pipe, new UTF8Encoding(false), leaveOpen: true);
                var line = reader.ReadLine() ?? "";
                var done = new TaskCompletionSource<string>();
                if (!ui.TryEnqueue(async () =>
                {
                    try
                    {
                        done.SetResult(await window.Drive(line, dirs));
                    }
                    catch (Exception e)
                    {
                        done.SetResult($"FAIL {Verb(line)} {e.GetType().Name}: {e.Message}");
                    }
                }))
                    done.SetResult($"FAIL {Verb(line)} the window's thread is gone");
                var reply = done.Task.Wait(TimeSpan.FromSeconds(25)) ? done.Task.Result : $"FAIL {Verb(line)} no answer within 25 s";
                KaeriFfiMethods.LogLine(FfiLogLevel.Info, "windows", $"session drive: {line} -> {reply}");
                var bytes = new UTF8Encoding(false).GetBytes(reply + "\n");
                pipe.Write(bytes, 0, bytes.Length);
                pipe.Flush();
                pipe.WaitForPipeDrain();
            }
            catch (Exception e)
            {
                KaeriFfiMethods.LogLine(FfiLogLevel.Warn, "windows", $"session drive: {e.Message}");
                Thread.Sleep(200);
            }
        }
    }

    static string Verb(string line) => line.Split(' ', 2)[0];

    public static long Now() => DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
}

public sealed partial class MainWindow
{
    /// <summary>One driver line, on the window's thread: <see cref="SessionDrive"/>.</summary>
    internal async Task<string> Drive(string line, FfiDirs dirs)
    {
        var parts = line.Trim().Split(' ', 2, StringSplitOptions.RemoveEmptyEntries);
        var verb = parts.Length > 0 ? parts[0] : "";
        var arg = parts.Length > 1 ? parts[1].Trim() : "";
        string Ok(long at, string detail = "") => $"OK {verb} {at}{(detail.Length > 0 ? " " + detail : "")}";
        string Fail(string why) => $"FAIL {verb} {why}";
        var known = ctx.Known;
        switch (verb)
        {
            case "ping":
                return Ok(SessionDrive.Now(), State());
            case "state":
                return Ok(SessionDrive.Now(), State());
            case "start":
            {
                if (known.Room is not null)
                    return Fail("already in a room");
                // The room plays Hoshikuzu no Tabibito, episode 7, unless told otherwise: "start 900001 7".
                var (id, episode) = arg.Split(' ', StringSplitOptions.RemoveEmptyEntries) is [var i, var e] && uint.TryParse(i, out var n) ? (n, e) : (900001u, "7");
                if (!Player.Playing)
                {
                    ctx.Play(id, episode, fromStart: true);
                    if (!await Until(() => Player.Playing, 12))
                        return Fail($"the episode ({id} {episode}) didn't start playing within 12 s");
                }
                var at = SessionDrive.Now();
                // The player's room button, as a person starts one, with this device's name.
                ctx.Send(new Command.Room(new RoomCommand.Lobby(Name: SessionDrive.Name, Pick: new RoomEpisode(id, episode))));
                if (!await Until(() => ctx.Known.Room?.Link is not null, 12))
                    return Fail(ctx.Known.Room is null ? "no room within 12 s" : "the room has no invite yet after 12 s");
                return Ok(at, ctx.Known.Room!.Link!);
            }
            case "join":
            {
                if (arg.Length == 0)
                    return Fail("join needs the invite");
                if (known.Room is not null)
                    return Fail("already in a room");
                var at = SessionDrive.Now();
                // The link as the OS hands it over, then Join on what it shows.
                OpenLink(arg);
                if (!await Until(() => ctx.Known.RoomGlimpse is not null && ctx.Known.RoomLooking is not null || ctx.Known.RoomLookFailure is not null, 12))
                    return Fail("the invite showed nothing within 12 s");
                if (ctx.Known.RoomLookFailure is { } failed)
                    return Fail($"the invite's look failed: {failed.Reason}");
                var invite = ctx.Known.RoomLooking!;
                ctx.Send(new Command.Room(new RoomCommand.Lobby(Invite: invite, Name: SessionDrive.Name)));
                ctx.Known.AskedJoin();
                if (!await Until(() => ctx.Known.Room is not null, 8))
                    return Fail("Join pressed; not in the room within 8 s");
                return Ok(at, ctx.Known.Room!.RoomId);
            }
            case "play" or "pause":
            {
                if (!Player.Showing)
                    return Fail("the player is closed");
                var at = SessionDrive.Now();
                return Ok(at, Player.DrivePlay(verb == "play", known.Room?.Playing == true));
            }
            case "seek":
            {
                if (!double.TryParse(arg, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var secs))
                    return Fail("seek needs seconds");
                var at = SessionDrive.Now();
                return Player.DriveSeek(secs) ? Ok(at, $"to={secs:0.###}") : Fail("nothing playing to seek");
            }
            case "dont-wait":
            {
                var at = SessionDrive.Now();
                return Player.DriveDontWait() ? Ok(at) : Fail("no dont-wait button on screen");
            }
            case "chat":
            {
                if (arg.Length == 0)
                    return Fail("chat needs text");
                var at = SessionDrive.Now();
                return Player.DriveChat(arg) ? Ok(at) : Fail("the room's chat field can't send now (no column, or a wait)");
            }
            case "next":
            {
                var at = SessionDrive.Now();
                return Player.DriveNext() ? Ok(at) : Fail("not in a room on the player");
            }
            case "new-invite":
            {
                if (known.Room is not { } room)
                    return Fail("not in a room");
                var old = room.Link;
                var at = SessionDrive.Now();
                ctx.Send(new Command.Room(new RoomCommand.NewInvite()));
                if (!await Until(() => ctx.Known.Room?.Link is { } link && link != old, 18))
                    return Fail("no new invite within 18 s");
                return Ok(at, ctx.Known.Room!.Link!);
            }
            case "leave":
            {
                if (known.Room is null)
                    return Fail("not in a room");
                var at = SessionDrive.Now();
                // Leave, as its question's Leave answers it.
                ctx.Send(new Command.Room(new RoomCommand.Leave()));
                return await Until(() => ctx.Known.Room is null, 8) ? Ok(at) : Fail("still in the room after 8 s");
            }
            case "pos":
            {
                var at = SessionDrive.Now();
                var (pos, dur, paused) = Player.DriveState;
                var room = known.Room;
                var roomAt = room?.Position is { } p ? (room.Playing ? p + (at - room.PositionAtMs) / 1000.0 : p) : (double?)null;
                return Ok(at, FormattableString.Invariant($"pos={pos:0.000} dur={dur:0.0} paused={(paused ? 1 : 0)} room={(roomAt is { } r ? r.ToString("0.000", System.Globalization.CultureInfo.InvariantCulture) : "-")} playing={(room?.Playing == true ? 1 : 0)}"));
            }
            case "log":
                return Ok(SessionDrive.Now(), Path.Combine(dirs.Cache, "logs"));
            // upscaling off|natural|sharp: the setting, as the Settings page sets it (a VM with no
            // GPU draws the shader chain in software).
            case "upscaling" when arg is "off" or "natural" or "sharp":
                ctx.Send(new Command.SetSetting(Kaeri.Engine.Model.SettingKey.Upscaling, new Kaeri.Engine.Core.SettingValue.Str(arg)));
                return Ok(SessionDrive.Now(), $"upscaling={arg}");
            // column: the room's column on the player, shown or hidden as its button does, to
            // tell its cost in a software renderer (F27) from the video's.
            case "column":
                return Player.DriveColumn() is { } open ? Ok(SessionDrive.Now(), open ? "open" : "closed") : Fail("not in a room on the player");
            // react laugh|gasp|clap|cry: the reaction's button under the video.
            case "react":
                return Player.DriveReact(arg) ? Ok(SessionDrive.Now(), arg) : Fail("no such reaction button on screen");
            // tick <secs>: the pointer over the reaction tick near that second; answers its label.
            case "tick":
            {
                if (!double.TryParse(arg, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var secs))
                    return Fail("tick needs seconds");
                return Player.DriveTickHover(secs) is { } label ? Ok(SessionDrive.Now(), label) : Fail("no tick there");
            }
            // preview <secs>: the seek preview at that second, as the pointer over the timeline shows it.
            case "preview":
            {
                if (!double.TryParse(arg, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var secs))
                    return Fail("preview needs seconds");
                return Player.DrivePreview(secs) ? Ok(SessionDrive.Now(), FormattableString.Invariant($"at={secs:0.###}")) : Fail("no preview now");
            }
            // speed: the viewer's chosen speed and the speed menu's checked item.
            case "speed":
                return Ok(SessionDrive.Now(), Player.DriveSpeed());
            // look <invite>: the link opened as the OS hands it over, and the invite shown, without Join.
            case "look":
            {
                if (arg.Length == 0)
                    return Fail("look needs the invite");
                var at = SessionDrive.Now();
                OpenLink(arg);
                if (!await Until(() => ctx.Known.RoomGlimpse is not null && ctx.Known.RoomLooking is not null || ctx.Known.RoomLookFailure is not null, 15))
                    return Fail("the invite showed nothing within 15 s");
                return ctx.Known.RoomLookFailure is { } failed ? Fail($"the invite's look failed: {failed.Reason}") : Ok(at, $"members={ctx.Known.RoomGlimpse!.Members?.Length ?? 0} episode={(ctx.Known.RoomGlimpse.RoomEpisode is null ? "none" : "yes")}");
            }
            case "background":
            {
                if (AppWindow.Presenter is not OverlappedPresenter overlapped)
                    return Fail("no window to minimise");
                var secs = double.TryParse(arg, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var s) ? s : 0;
                var at = SessionDrive.Now();
                overlapped.Minimize();
                if (secs > 0)
                    _ = Task.Delay(TimeSpan.FromSeconds(secs)).ContinueWith(_ => DispatcherQueue.TryEnqueue(Forward));
                return Ok(at, secs > 0 ? FormattableString.Invariant($"minimised for {secs:0.#} s") : "minimised");
            }
            case "foreground":
            {
                var at = SessionDrive.Now();
                Forward();
                return Ok(at);
            }
            default:
                return Fail($"unknown verb '{verb}'");
        }

        string State()
        {
            var room = ctx.Known.Room;
            return $"player={(Player.Showing ? "open" : "closed")} playing={(Player.Playing ? 1 : 0)} room={room?.RoomId ?? "-"} link={room?.Link ?? "-"}";
        }
    }
}
#endif
