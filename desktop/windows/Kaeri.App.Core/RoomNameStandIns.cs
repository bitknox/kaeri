using System.Globalization;
using System.Text;
using Kaeri.Engine.Model;

namespace Kaeri.App;

// Stand-ins shaped like K:/agents/notes/room-name/api.md until fix/train-060-room-name-engine
// lands. At the swap this file goes: RoomNameView, Event.RoomName, RoomCommand.Rename/LoadName,
// RoomView.NameChosen, KaeriFfiMethods.RoomNameClean/RoomNameInitial and the T.RoomName* strings
// take its place (see RoomNaming and RoomWords' "Your name in rooms" block).

/// <summary>Stand-in for the engine's <c>RoomNameView</c>.</summary>
public sealed record RoomNameView(string? Chosen, string Device, uint Max);

/// <summary>Stand-in for the engine's free functions and commands.</summary>
public static class RoomNameStand
{
    /// <summary>Stand-in for <c>room_name_clean</c>: no control or direction characters, single spaces, no leading space, 24 graphemes.</summary>
    public static string Clean(string name)
    {
        var text = new StringBuilder(name.Length);
        var space = false;
        foreach (var c in name)
        {
            if (char.IsWhiteSpace(c) && c is not ('\u2028' or '\u2029'))
            {
                space = true;
                continue;
            }
            if (char.IsControl(c) || c is '\u2028' or '\u2029' or '\u200E' or '\u200F' or (>= '\u202A' and <= '\u202E') or (>= '\u2066' and <= '\u2069'))
                continue;
            if (space && text.Length > 0)
                text.Append(' ');
            space = false;
            text.Append(c);
        }
        if (space && text.Length > 0)
            text.Append(' ');
        return Clamp(text.ToString(), 24);
    }

    /// <summary>Stand-in for <c>room_name_initial</c>.</summary>
    public static string Initial(string name)
    {
        var trimmed = name.Trim();
        return trimmed.Length == 0 ? "" : StringInfo.GetNextTextElement(trimmed).ToUpper(CultureInfo.CurrentCulture);
    }

    static string Clamp(string text, int max)
    {
        var info = new StringInfo(text);
        return info.LengthInTextElements <= max ? text : info.SubstringByTextElements(0, max);
    }

    /// <summary>Stand-in for the start-up Event.RoomName: no name chosen yet, this device's kind.</summary>
    public static RoomNameView Seed => new(null, T.RoomMemberKindWindows, 24);

    /// <summary>Stand-in for <c>Command.Room(RoomCommand.Rename(name))</c>: nothing to send yet.</summary>
    public static Command? Rename(string name) => null;

    /// <summary>Stand-in for <c>Command.Room(RoomCommand.LoadName())</c>.</summary>
    public static Command? LoadName() => null;

    // Stand-ins for the catalogue's ui-room strings (api.md), English only.
    public static string Title => "Your name in rooms";
    public static string Line => "Everyone in the room sees this name, and your invite links carry it.";
    public static string Empty(string device) => $"Left empty, others see {device}.";
    public static string Count(long count, long max) => $"{count} / {max}";
    public static string ChangeEllipsis => "Change your name…";
    public static string Save => "Save";
    public static string Field => "Name";
    public static string OwnHint => "Change your name";
    public static string InvitedAs(string name) => $"Others see you as {name}";
    public static string InvitedAsChange => "Change";
    public static string Invited => "You're invited";
    public static string SeenAs(string name) => $"Others in the room see you as {name}.";
    public static string SetName => "Set a name";
}
