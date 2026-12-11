using Kaeri.App;
using Kaeri.Engine.Ffi;
using Kaeri.Engine.Model;
using System.Runtime.InteropServices;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kaeri.Windows;

/// <summary>
/// The room, the window's side: the engine's room events into the player's column, strip and
/// panels, and the player's presses back to the engine as room commands. The room lives in the
/// player; the Watch together place shows it when the player is closed.
/// </summary>
public sealed partial class MainWindow
{
    bool roomWired;
    RoomPanel? roomPanelShown;

    /// <summary>An invite looked into and not answered yet: Join sends it. Only its own glimpse or failure shows.</summary>
    internal string? RoomInvite
    {
        get => ctx.Known.RoomLooking;
        set => ctx.Known.LookInto(value);
    }

    void WireRoom()
    {
        if (roomWired)
            return;
        roomWired = true;
        Player.RoomSent += command => ctx.Send(new Command.Room(command));
        Player.RoomAnswered += (join, anyway) =>
        {
            if (join && RoomInvite is { } invite)
            {
                // Pressed again while the join is under way: Joining… already says so.
                if (ctx.Known.RoomJoinAsked)
                    return;
                ctx.Send(new Command.Room(new RoomCommand.Lobby(Invite: invite, Anyway: anyway)));
                ctx.Known.AskedJoin();
                ShowRoomNow();
            }
            else
            {
                RoomInvite = null;
                if (ctx.Known.Room is null)
                    Player.EndRoom();
            }
        };
        Player.RoomSourcePicked += pick =>
        {
            if (ctx.Known.Room?.RoomEpisode is { } ep)
                ctx.Send(new Command.PlaySource(ep.Id, ep.Episode, pick.ProviderId, pick.Id));
        };
        Player.RoomGo += Go;
    }

    /// <summary>Starts a room from the episode playing: the player becomes the room.</summary>
    internal void StartRoom(uint id, string episode) =>
        ctx.Send(new Command.Room(new RoomCommand.Lobby(Pick: new RoomEpisode(id, episode))));


    bool askedRoom;

    /// <summary>The bar above the pages while in a room with the player closed: what it watches, a way back and out.</summary>
    internal void UpdateRoomBar()
    {
        if (ctx.Known.Room is not { } room || Player.Showing || ContentFrame.Content is Pages.TogetherPage)
        {
            RoomBar.Visibility = Visibility.Collapsed;
            return;
        }
        var ep = room.RoomEpisode;
        RoomBarTitle.Text = ep?.Title ?? RoomWords.Title;
        RoomBarLine.Text = ep is null ? "" : T.RoomHeaderLine(RoomWords.N(ep.Episode), ctx.Known.RoomMembers.Count(m => m.State != MemberState.Left));
        RoomBar.Visibility = Visibility.Visible;
    }

    void OnRoomBarOpen(object sender, RoutedEventArgs e) => ctx.Send(new Command.Room(new RoomCommand.OpenPlayer()));

    async void OnRoomBarLeave(object sender, RoutedEventArgs e)
    {
        if (await Kaeri.Windows.Player.RoomPopups.AskLeave(Root.XamlRoot))
            ctx.Send(new Command.Room(new RoomCommand.Leave()));
    }

    /// <summary>Closing the window leaves the room: asked first, once per close.</summary>
    bool AskLeavingRoom()
    {
        if (ctx.Known.Room is null || askedRoom)
            return false;
        askedRoom = true;
        AskLeavingRoomNow();
        return true;
    }

    async void AskLeavingRoomNow()
    {
        bool leave;
        try
        {
            if (CloseDialogs())
                await Task.Delay(250);
            leave = await Kaeri.Windows.Player.RoomPopups.AskLeave(Root.XamlRoot);
        }
        catch (COMException)
        {
            leave = false;
        }
        if (!leave)
        {
            askedRoom = false;
            return;
        }
        ctx.Send(new Command.Room(new RoomCommand.Leave()));
        // Running downloads are still asked about, as a close outside a room would.
        if (!HoldForDownloads())
            CloseNow();
    }

    /// <summary>An invite link: what the room watches and who is there, with Join, in the place (or over the player).</summary>
    void OpenRoomInvite(string text)
    {
        if (KaeriFfiMethods.ParseRoomTarget(text) is not { } target)
        {
            ShowToast(InfoBarSeverity.Warning, T.RoomLookNotAnInvite);
            return;
        }
        if (target.Old is not null)
        {
            ShowToast(InfoBarSeverity.Warning, T.RoomErrorOldInvite);
            return;
        }
        RoomInvite = target.Link;
        ctx.Send(new Command.Room(new RoomCommand.PeekInvite(target.Link)));
        // The invite says the name the room will see.
        ctx.Send(RoomNaming.Load());
        if (!Player.Showing)
            Go("together");
    }
    void RoomHeard(IReadOnlyList<Event> batch)
    {
        WireRoom();
        var touched = false;
        var joined = false;
        foreach (var e in batch)
        {
            switch (e)
            {
                // Known ends the look when the room changes; the same room said again keeps it.
                case Event.RoomJoined:
                    joined = true;
                    // The room's name line and editor read the name; the engine says it when asked.
                    if (ctx.Known.RoomName is null)
                        ctx.Send(RoomNaming.Load());
                    touched = true;
                    break;
                case Event.RoomLeft left:
                    roomPanelShown = null;
                    Player.EndRoom();
                    // Said over the video while the player shows, where the window's toasts can't be seen.
                    if (left.Why is not RoomLeftWhy.Left and not RoomLeftWhy.Moved)
                    {
                        if (Player.Showing)
                        {
                            // A join over the player that failed: its look-in goes with it, or the
                            // column would offer Join for the same invite at the next room event.
                            RoomInvite = null;
                            Player.Say(RoomWords.Left(left.Why));
                        }
                        else
                            ShowToast(InfoBarSeverity.Warning, RoomWords.Left(left.Why));
                    }
                    break;
                // The look waited on found nothing; the room this device is in, if any, carries on.
                // The place shows it by its link; over the video, or elsewhere, it is said here.
                case Event.RoomLookFailed failed when failed.Invite is not null && failed.Invite == RoomInvite
                    && ctx.Known.RoomLookFailure is { } look:
                    if (Player.Showing)
                    {
                        RoomInvite = null;
                        if (ctx.Known.Room is null)
                            Player.EndRoom();
                        Player.Say(RoomWords.Look(look));
                    }
                    else if (ContentFrame.Content is not Pages.TogetherPage)
                        ShowToast(InfoBarSeverity.Warning, RoomWords.Look(look));
                    break;
                // The room's episode opens here from its start, never this device's resume point.
                case Event.RoomStarted started:
                    ctx.Send(Rooms.Open(started));
                    break;
                case Event.RoomState or Event.RoomMembers or Event.RoomChat or Event.RoomGlimpse or Event.RoomNoSource
                    or Event.RoomMoveOffer or Event.RoomMoveOfferGone or Event.RoomName:
                    touched = true;
                    break;
            }
        }
        UpdateRoomBar();
        if (touched)
            ShowRoomNow(morph: joined);
    }

    /// <summary>The room as the engine last said it, into the player, when the player is up.</summary>
    internal void ShowRoomNow(bool morph = false)
    {
#if KAERI_TESTING
        if (holdRoom)
            return;
#endif
        var now = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
        var known = ctx.Known;
        RoomScene? scene = known.Room is { } view ? new RoomScene(view, known.RoomMembers, now, Offer: known.RoomMoveOffer, Name: known.RoomName)
            : known.RoomGlimpse is { } glimpse && RoomInvite is { } invite ? Rooms.Invited(glimpse, now, KaeriFfiMethods.ParseRoomTarget(invite), known.RoomName)
            : null;
        if (scene is null || !Player.Showing)
        {
            if (scene is null)
                Player.EndRoom();
            return;
        }
        Player.ShowRoom(scene, known.Room is null ? null : known.RoomChat, morph && Motion.Enabled);
        var kind = Rooms.PanelFor(scene);
        var ep = scene.View.RoomEpisode;
        // The episode's name from the room, else from this device's own list.
        var name = ep?.Name ?? (ep is null ? null : known.Episodes.GetValueOrDefault(ep.Id)?.FirstOrDefault(r => r.Number == ep.Episode)?.Title);
        var panel = kind == RoomPanelKind.None ? null : new RoomPanel(kind, ep?.Title ?? "", scene.Episode, name,
            SourceCount: known.Providers.Count(p => !p.IsDemo),
            Pressed: (scene.View.Waiting ?? []).Length > 0 || scene.View.StartsAtMs is not null);
        if (panel == roomPanelShown)
            return;
        roomPanelShown = panel;
        Player.ShowRoomPanel(panel);
    }
}

#if KAERI_TESTING
/// <summary>
/// --show=room-*: the room's board frames over the fixture episode, from the engine's fake room
/// and its scenes (<see cref="FfiRoomScene"/>). The player, the column, the strip and the popups
/// are the app's own; menus and dialogs open over Watching.
/// </summary>
public sealed partial class MainWindow
{
    FfiFakeRoom? fakeRoom;

    /// <summary>A shot's: the room joined but not shown yet, for the morph to start on the second.</summary>
    bool holdRoom;

    /// <summary>The board's frame names, by the engine's scenes.</summary>
    static FfiRoomScene SceneFor(string state) => state switch
    {
        "room-before" => FfiRoomScene.BeforePlay,
        "room-before-wait" => FfiRoomScene.BeforePlayWait,
        "room-before-cap" => FfiRoomScene.BeforePlayCap,
        "room-before-count" => FfiRoomScene.Starting,
        "room-invited" or "room-name-invited" or "room-name-invited-edit" or "room-name-invited-noname" => FfiRoomScene.Invited,
        "room-invited-over" => FfiRoomScene.InvitedFull,
        "room-paused" => FfiRoomScene.Paused,
        "room-wait" or "room-full-wait" => FfiRoomScene.WaitLoading,
        "room-cap" or "room-full-cap" => FfiRoomScene.WaitCap,
        "room-carried" => FfiRoomScene.CarriedOn,
        "room-self-wait" => FfiRoomScene.YouLoading,
        "room-buffering" => FfiRoomScene.Buffering,
        "room-buffering-six" => FfiRoomScene.BufferingSix,
        "room-choosing" => FfiRoomScene.Choosing,
        "room-nosource" => FfiRoomScene.NoSource,
        "room-closed" => FfiRoomScene.PlayerClosed,
        "room-reconnecting" => FfiRoomScene.Reconnecting,
        "room-behind" => FfiRoomScene.Behind,
        "room-other" => FfiRoomScene.OtherEpisode,
        "room-left" => FfiRoomScene.Left,
        "room-own-choosing" => FfiRoomScene.YouChoosing,
        "room-own-nosource" => FfiRoomScene.YouNoSource,
        "room-self-behind" => FfiRoomScene.YouBehind,
        "room-self-reconnecting" => FfiRoomScene.YouReconnecting,
        "room-six" => FfiRoomScene.Six,
        "room-relay-trouble" or "room-details-trouble" => FfiRoomScene.RelayTrouble,
        "room-upnext" => FfiRoomScene.UpNext,
        "room-upnext-waiting" => FfiRoomScene.UpNextWaiting,
        "room-skip" => FfiRoomScene.SkippedOpening,
        // room-name-chat: a first room with chat in it, the local line under its first line.
        "room-chat" or "room-chat-hidden" or "room-chat-tail" or "room-name-chat" => FfiRoomScene.Chat,
        "room-invite-new" or "room-look-fail" => FfiRoomScene.Watching,
        "room-move-offer" => FfiRoomScene.MoveOffer,
        "room-move-after" => FfiRoomScene.MovedAway,
        "room-unreachable" => FfiRoomScene.Unreachable,
        _ => FfiRoomScene.Watching,
    };

    /// <summary>Waits until the process has run this long, so a run's shots land on a moment.</summary>
    static async Task AtUptime(double seconds)
    {
        var started = System.Diagnostics.Process.GetCurrentProcess().StartTime;
        var wait = started.AddSeconds(seconds) - DateTime.Now;
        if (wait > TimeSpan.Zero)
            await Task.Delay(wait);
    }

    /// <summary>--show=room-*: the fixture episode playing, then the engine's fake room in the frame's state.</summary>
    async void RehearseRoom(string state)
    {
        // A -rm suffix is the same frame with Reduce Motion on.
        if (state.EndsWith("-rm", StringComparison.Ordinal))
        {
            Motion.Override = false;
            state = state[..^3];
        }
        WireRoom();
        // Settings' frames are the page's own (--page=settings --pane=playback).
        if (state.StartsWith("room-settings", StringComparison.Ordinal))
            return;
        if (state.StartsWith("room-place", StringComparison.Ordinal))
        {
            await RehearsePlace(state);
            return;
        }
        // room-chat-hidden: Settings' Hide chat on, as the room opens.
        if (state == "room-chat-hidden")
            ChatSetting.Set(true);
        await Task.Delay(1500);
        ctx.Play(900001, "9", fromStart: true);
        for (var i = 0; i < 100 && !Player.Playing; i++)
            await Task.Delay(200);
        await Task.Delay(600);
        // The morph is staged held back, then shown at 14 s, so the frames land on it.
        holdRoom = state == "room-morph";
        var scene = SceneFor(state);
        var fake = fakeRoom = ctx.Session.Engine.StartFakeRoom();
        // Your name in rooms: this device joins with no name of its own, as a first room does.
        if (state.StartsWith("room-name", StringComparison.Ordinal))
            fake.Unnamed(true);
        // room-name-invited-noname-real: a link made with no name, opened as a real one is
        // (OpenRoomInvite: the look into that same link, and the name), the room watching.
        if (state == "room-name-invited-noname-real")
        {
            await Task.Run(() =>
            {
                fake.AddMember("Mika");
                fake.AddMember("Ren");
                fake.MemberStarts("Mika", "9", true);
            });
            OpenRoomInvite(fake.Invite(""));
            return;
        }
        if (scene is FfiRoomScene.Invited or FfiRoomScene.InvitedFull)
        {
            RoomInvite = fake.Invite(state == "room-name-invited-noname" ? "" : "Mika");
            // As OpenRoomInvite does: the invite's line needs the name.
            ctx.Send(RoomNaming.Load());
        }
        // The fake blocks while it stages: off the window's thread.
        var staged = await Task.Run(() => fake.Stage(state == "room-wait-story" ? FfiRoomScene.Watching : scene));
        if (!staged)
            System.Diagnostics.Debug.WriteLine("room fixture: the device never got into the room");
        await Task.Delay(800);
        if (state is "room-morph" or "room-wait-story")
            await AtUptime(14);
        if (holdRoom)
        {
            holdRoom = false;
            ShowRoomNow(morph: true);
        }
        switch (state)
        {
            case "room-full-wait" or "room-full-cap":
                Fullscreen(true);
                await Task.Delay(900);
                Player.ShotHideControls();
                break;
            case "room-to-full":
                await AtUptime(14);
                Fullscreen(true);
                await AtUptime(18);
                Fullscreen(false);
                break;
            case "room-invite":
                Player.ShotRoomInvite(false);
                break;
            // Your name in rooms: the dialog from your own row (filled, empty, 24 characters), its menu,
            // after Save, and Change on an invite.
            case "room-name-dialog" or "room-name-invited-edit":
                Player.ShotRoomRename("Ada");
                break;
            case "room-name-empty":
                Player.ShotRoomRename("");
                break;
            case "room-name-long":
                Player.ShotRoomRename("Ada of the Long Leg Club");
                break;
            case "room-name-menu":
                Player.ShotRoomOwnMenu();
                break;
            case "room-name-saved":
                await Task.Delay(2000);
                RoomNameUi.Save(ctx, "Ada");
                break;
            // Someone else renames: their row and face crossfade, and the chat says "Ren is now Ada".
            // F119 and U1: Mika and Ren already at their Up next point and Ada's player 20 s from the
            // end, so the room counts for everyone over the last frame and moves on to the next
            // episode in the same player. The fake settles on the clock while it runs.
            case "room-upnext-end":
                await Task.Run(() =>
                {
                    fake.MemberReachesUpNext("Mika");
                    fake.MemberReachesUpNext("Ren");
                });
                Player.ShotNearEnd(20);
                _ = Task.Run(async () =>
                {
                    while (fakeRoom == fake)
                    {
                        fake.Tick();
                        await Task.Delay(250);
                    }
                });
                break;
            case "room-name-others":
                await Task.Delay(2000);
                await Task.Run(() => fake.MemberRenames("Ren", "Ada"));
                break;
            case "room-invite-new":
                // The flyout open, then New invite at 95 s: the 90 s frame has the old link, 105 s the new.
                Player.ShotRoomInvite(false);
                await AtUptime(95);
                ctx.Send(new Command.Room(new RoomCommand.NewInvite()));
                break;
            case "room-chat-tail":
                // The field focused with 15 characters left at 85 s: the count shows, the clear button doesn't.
                await AtUptime(85);
                Player.ShotRoomChatType(string.Concat(Enumerable.Repeat("so close to the end now ", 21))[..485]);
                break;
            case "room-look-fail":
                // In the room, an invite opened at 97 s whose relays never answer: said over the video for 4 s,
                // and the room carries on.
                await AtUptime(97);
                fake.Unreachable(true);
                OpenRoomInvite(fake.Invite("Ren"));
                break;
            case "room-move-start":
                Player.ShotRoomInvite(true);
                break;
            case "room-move-pick":
                Player.ShotRoomMove();
                break;
            case "room-details" or "room-details-trouble":
                Player.ShotRoomDetails(false);
                break;
            case "room-details-edit":
                Player.ShotRoomDetails(true);
                break;
            case "room-leave":
                Player.ShotRoomLeave();
                break;
            case "room-close":
                Player.ShotRoomClose();
                break;
            case "room-own-choosing" or "room-own-nosource" or "room-before" or "room-before-wait" or "room-before-cap"
                or "room-before-count" or "room-invited" or "room-invited-over" or "room-self-wait":
                Player.ShotHideControls();
                break;
            case "room-wait-story":
                await Task.Run(() => RoomWaitStory(fake));
                break;
        }
    }


    /// <summary>
    /// The place's frames (--page=together): <c>room-place</c> with a recent room,
    /// <c>room-place-room</c> in a room with the player closed (Keep the room), and
    /// <c>room-place-fail</c> a pasted link none of whose relays answer, and <c>room-place-look-fail</c>
    /// an invite opened from outside the app whose look finds nothing.
    /// </summary>
    async Task RehearsePlace(string state)
    {
        await Task.Delay(1500);
        var fake = fakeRoom = ctx.Session.Engine.StartFakeRoom();
        switch (state)
        {
            case "room-place-fail":
                var link = fake.Invite("Mika");
                RoomInvite = link;
                (ContentFrame.Content as Pages.TogetherPage)?.ShotFill(link);
                await Task.Run(() => fake.Stage(FfiRoomScene.Unreachable));
                break;
            case "room-place-look-fail":
                // An invite opened from outside the app at 80 s, whose relays never answer: the place
                // keeps its link in the field, with why and Try again.
                await AtUptime(80);
                fake.Unreachable(true);
                OpenRoomInvite(fake.Invite("Mika"));
                break;
            case "room-place-typing":
                // Typed a key at a time: the field keeps the focus through every redraw.
                // At 70 s, so the slow guest's window is up first.
                await AtUptime(70);
                if (ContentFrame.Content is Pages.TogetherPage typing)
                    await typing.ShotType("https://kaeri.app/room#v=3&k=typed");
                break;
            case "room-place-reopen":
                // Keep the room, then Open the player at 80 s: the episode opens from its start and
                // the room moves it to its place, never this device's resume point.
                await Task.Run(() => fake.Stage(FfiRoomScene.Watching));
                await Task.Delay(1500);
                ctx.Send(new Command.Room(new RoomCommand.ClosePlayer()));
                Player.Close();
                Go("together");
                await AtUptime(80);
                ctx.Send(new Command.Room(new RoomCommand.OpenPlayer()));
                break;
            case "room-place-room":
                await Task.Run(() => fake.Stage(FfiRoomScene.Watching));
                await Task.Delay(1500);
                ctx.Send(new Command.Room(new RoomCommand.ClosePlayer()));
                Player.Close();
                Go("together");
                break;
            default:
                await Task.Run(() => fake.Stage(FfiRoomScene.Watching));
                await Task.Delay(1500);
                ctx.Send(new Command.Room(new RoomCommand.Leave()));
                Player.Close();
                await Task.Delay(500);
                Go("together");
                ctx.Send(new Command.Room(new RoomCommand.LoadRecent()));
                break;
        }
    }
    /// <summary>The board's wait story at 1×: Ren loads at 1 s, the cap at 20 s, Mika carries on at 23 s, Ren lands at 27 s.</summary>
    static async Task RoomWaitStory(FfiFakeRoom fake)
    {
        await Task.Delay(1000);
        fake.MemberSeeks("Mika", 35);
        fake.MemberLoads("Ren", 0);
        await Task.Delay(22_000);
        fake.MemberCarriesOn("Mika");
        await Task.Delay(4_000);
        fake.MemberReady("Ren");
    }
}
#endif
