using System.Globalization;
using Kaeri.Engine.Model;

namespace Kaeri.App;

/// <summary>
/// Your name in rooms (0.6.0): one name per device, set in Settings or from the room, that the
/// people in a room see. Until it is set, others see the device's kind ("Windows PC"). The engine
/// cleans, saves and sends it; this is what the views read from it.
/// </summary>
public static class RoomNaming
{
    /// <summary>The field shows its count from this many characters.</summary>
    public const int CountFrom = 20;

    /// <summary>The longest name, until the engine says.</summary>
    public const uint Max = 24;

    /// <summary>What Settings shows: the chosen name, or the device's kind dimmed.</summary>
    public static (string Text, bool Dim) Shown(RoomNameView? name) =>
        name?.Chosen is { Length: > 0 } chosen ? (chosen, false) : (name?.Device ?? "", true);

    /// <summary>The name others see now.</summary>
    public static string Seen(RoomNameView? name) => Shown(name).Text;

    /// <summary>Characters as a person counts them.</summary>
    public static int Length(string text) => new StringInfo(text).LengthInTextElements;

    /// <summary>"21 / 24" from <see cref="CountFrom"/> characters on, else nothing.</summary>
    public static string? Count(string text, uint max)
    {
        var n = Length(text);
        return n >= CountFrom ? RoomWords.NameCount(n, max) : null;
    }

    /// <summary>The count as a screen reader says it, "24 of 24 characters", whenever <see cref="Count"/> shows.</summary>
    public static string? CountSpoken(string text, uint max)
    {
        var n = Length(text);
        return n >= CountFrom ? RoomWords.NameCountSpoken(n, max) : null;
    }

    /// <summary>A paste cut to fit: what is said, "Shortened to 24 characters.", or null when cleaning cut nothing for length.</summary>
    public static string? Cut(string typed, string clean, uint max) =>
        Length(typed) > max && Length(clean) >= max ? RoomWords.NameCut(max) : null;

    /// <summary>The field's text as the engine cleans it, for the field to clamp as people type or paste.</summary>
    public static string Clean(string text) => Kaeri.Engine.Ffi.KaeriFfiMethods.RoomNameClean(text);

    /// <summary>A face's initial: the first character, upper-cased where the script has case.</summary>
    public static string Initial(string name) => Kaeri.Engine.Ffi.KaeriFfiMethods.RoomNameInitial(name);

    /// <summary>Under the field while it is empty: what others see instead.</summary>
    public static string? EmptyLine(string text, RoomNameView? name) =>
        text.Trim().Length == 0 && name is not null ? RoomWords.NameEmpty(name.Device) : null;

    /// <summary>The invite screen's line under Join the room.</summary>
    public static string InvitedAs(RoomNameView? name) => RoomWords.InvitedAs(Seen(name));

    /// <summary>Whether this device has a name of its own in the room it is in.</summary>
    public static bool Chosen(RoomView room) => room.NameChosen;

    /// <summary>The room's local line, "Others in the room see you as …", while no name is chosen.</summary>
    public static string? Hint(RoomView? room, string me) =>
        room is not null && !Chosen(room) && me.Length > 0 ? RoomWords.SeenAs(me) : null;

    /// <summary>Save: the field's text, which the engine trims. Empty clears the name.</summary>
    public static Command Save(string text) => new Command.Room(new RoomCommand.Rename(text));

    /// <summary>Asks the engine for the name, when Settings or an invite opens.</summary>
    public static Command Load() => new Command.Room(new RoomCommand.LoadName());
}
