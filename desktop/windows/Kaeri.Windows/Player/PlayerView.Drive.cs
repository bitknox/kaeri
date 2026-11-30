#if KAERI_TESTING
using Kaeri.App;
using Kaeri.Engine.Model;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Kaeri.Windows.Player;

/// <summary>
/// Testing build, <c>--room-live</c>: the session driver's presses (<see cref="SessionDrive"/>).
/// Each goes through the control a person would press (invoked through its automation peer, as
/// UI Automation does) or, where the player has no such control (a seek to a set second), through
/// the same path the player's own controls take.
/// </summary>
public sealed partial class PlayerView
{
    /// <summary>The player's position in seconds as mpv last said it, and whether it is paused.</summary>
    internal (double Position, double Duration, bool Paused) DriveState => (position, duration, paused);

    /// <summary>Play or pause, by the play button. Returns what was done.</summary>
    internal string DrivePlay(bool play, bool roomPlaying)
    {
        var playing = roomScene is not null ? roomPlaying : !paused;
        if (playing == play)
            return "already";
        Invoke(PlayPause);
        return "pressed";
    }

    /// <summary>A seek to <paramref name="seconds"/>, as the timeline's own seek sends it.</summary>
    internal bool DriveSeek(double seconds)
    {
        if (duration <= 0)
            return false;
        SeekTo(seconds);
        return true;
    }

    /// <summary>The room panel's Don't wait for me, when it shows.</summary>
    internal bool DriveDontWait() =>
        roomPanelLayer is not null && Find(roomPanelLayer, b => b.Content as string == RoomWords.DontWait) is { } button && Invoke(button);

    /// <summary>Chat from the room's column: typed and sent.</summary>
    internal bool DriveChat(string text) => roomColumn?.DriveSay(text) == true;

    /// <summary>Up next's Play now in the room, as the card's button and Enter send it.</summary>
    internal bool DriveNext() => RoomTakesNext(cancel: false);

    /// <summary>The room's column shown or hidden, as the room button does; whether it is open now, or null outside a room.</summary>
    internal bool? DriveColumn()
    {
        if (!InRoom)
            return null;
        ToggleRoomColumn();
        return ColumnShows;
    }

    /// <summary>A reaction, by its button under the video (laugh, gasp, clap, cry).</summary>
    internal bool DriveReact(string name) =>
        Enum.TryParse<Reaction>(name, true, out var reaction)
        && Find(Reactions, b => AutomationProperties.GetName(b) == Chat.Label(reaction)) is { } button && Invoke(button);

    /// <summary>The pointer over the seek line at a reaction's tick near <paramref name="at"/>: its label, or null.</summary>
    internal string? DriveTickHover(double at)
    {
        ShotTickHover(at);
        return TickLabel.Visibility == Visibility.Visible ? TickLabelText.Text : null;
    }

    /// <summary>The seek preview at <paramref name="seconds"/>, as the pointer over the timeline shows it.</summary>
    internal bool DrivePreview(double seconds)
    {
        if (duration <= 0)
            return false;
        ShowControls();
        PreviewAtFraction(Math.Clamp(seconds / duration, 0, 1));
        return PreviewBox.Visibility == Visibility.Visible;
    }

    /// <summary>The speed the viewer chose, and the speed menu's checked item.</summary>
    internal string DriveSpeed()
    {
        CheckSpeed();
        var checkedItem = speedItems.FirstOrDefault(i => i.Item.IsChecked).Item?.Text ?? "-";
        return FormattableString.Invariant($"speed={speed:0.###} checked={checkedItem.Replace(' ', '_')}");
    }

    /// <summary>A room command from the room's own surfaces (New invite in the invite popup, Leave after its question).</summary>
    internal void DriveRoom(RoomCommand command) => SendRoom(command);

    /// <summary>The player's room button: starts a room from the episode playing.</summary>
    internal void DriveRoomButton() => Invoke(RoomButton);

    static bool Invoke(Button button)
    {
        if (!button.IsEnabled || button.Visibility != Visibility.Visible)
            return false;
        if (FrameworkElementAutomationPeer.CreatePeerForElement(button) is ButtonAutomationPeer peer)
        {
            peer.Invoke();
            return true;
        }
        return false;
    }

    static Button? Find(DependencyObject at, Func<Button, bool> match)
    {
        if (at is Button b && match(b))
            return b;
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(at); i++)
            if (Find(VisualTreeHelper.GetChild(at, i), match) is { } found)
                return found;
        return null;
    }
}
#endif
