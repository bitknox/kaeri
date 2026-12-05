using Kaeri.App;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;

namespace Kaeri.Windows;

/// <summary>Your name in rooms, the window's side: the dialog asked from the room or an invite, and Save.</summary>
static class RoomNameUi
{
    /// <summary>
    /// The name dialog over <paramref name="root"/>; Save sends the field's text. <paramref name="lit"/>
    /// lights what opened it while the dialog is open.
    /// </summary>
    public static async Task Ask(Ctx ctx, XamlRoot root, Action<bool>? lit = null, string? typed = null)
    {
        lit?.Invoke(true);
        string? text;
        try
        {
            text = await Kaeri.Windows.Player.RoomPopups.EditName(root, ctx.Known.RoomName, typed);
        }
        finally
        {
            lit?.Invoke(false);
        }
        if (text is not null)
            Save(ctx, text);
    }

    /// <summary>"Others see you as Windows PC · Change", the name in the text colour and Change a link.</summary>
    public static void FillInvitedAs(TextBlock at, string seen, Action change)
    {
        at.Inlines.Clear();
        var sentence = RoomWords.InvitedAs("\u0001");
        var cut = sentence.IndexOf('\u0001');
        if (cut > 0)
            at.Inlines.Add(new Run { Text = sentence[..cut] });
        at.Inlines.Add(new Run { Text = seen, FontWeight = FontWeights.SemiBold, Foreground = (Brush)Application.Current.Resources["SilkBrush"] });
        if (cut >= 0 && cut + 1 < sentence.Length)
            at.Inlines.Add(new Run { Text = sentence[(cut + 1)..] });
        at.Inlines.Add(new Run { Text = " · " });
        var link = new Hyperlink { UnderlineStyle = UnderlineStyle.None, Foreground = (Brush)Application.Current.Resources["AccentTextFillColorPrimaryBrush"] };
        link.Inlines.Add(new Run { Text = RoomWords.InvitedAsChange, FontWeight = FontWeights.SemiBold });
        link.Click += (_, _) => change();
        AutomationProperties.SetName(link, RoomWords.ChangeName);
        at.Inlines.Add(link);
    }

    /// <summary>Saves the name for every room: the engine cleans and trims it; empty clears it.</summary>
    public static void Save(Ctx ctx, string text)
    {
        var known = ctx.Known.RoomName;
        var clean = RoomNaming.Clean(text).Trim();
        if (known is not null && clean == (known.Chosen ?? ""))
            return;
        if (RoomNaming.Save(text) is { } command)
        {
            ctx.Send(command);
            return;
        }
        // Stand-in until the engine's Rename: this device's name changes here only.
        if (known is not null)
        {
            ctx.Known.TakeRoomName(known with { Chosen = clean.Length == 0 ? null : clean });
            ctx.Window.ShowRoomNow();
        }
    }
}
