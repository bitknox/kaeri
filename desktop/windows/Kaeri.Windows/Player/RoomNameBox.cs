using Kaeri.App;
using Kaeri.Engine.Model;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace Kaeri.Windows.Player;

/// <summary>
/// The name field, in Settings and in the room's dialog: a TextBox labelled Name with the
/// privacy line as its description, the device's kind as its placeholder, and "21 / 24" at its
/// end from 20 characters. What is typed or pasted is cleaned as the engine cleans it, so the
/// field never holds more than the engine keeps. Reaching the limit is said once.
/// </summary>
sealed class RoomNameBox : Grid
{
    readonly TextBlock count = new()
    {
        FontSize = 12,
        HorizontalAlignment = HorizontalAlignment.Right,
        VerticalAlignment = VerticalAlignment.Center,
        Margin = new Thickness(0, 0, 11, 0),
        IsHitTestVisible = false,
        Visibility = Visibility.Collapsed,
    };
    uint max = RoomNaming.Max;
    bool cleaning, toldFull;

    public TextBox Box { get; } = new() { Height = 32, VerticalAlignment = VerticalAlignment.Center };

    /// <summary>Enter in the field.</summary>
    public event Action? Entered;

    /// <summary>The text changed, after cleaning.</summary>
    public event Action? Changed;

    /// <param name="label">The field's name for a screen reader: Settings' says what it is, "Your name in rooms"; the room's dialog, titled so, says Name.</param>
    public RoomNameBox(double width, string? label = null)
    {
        Width = width;
        AutomationProperties.SetName(Box, label ?? RoomWords.NameField);
        AutomationProperties.SetFullDescription(Box, RoomWords.NameLine);
        // Narrator reads the help text after the label; the description alone it may skip.
        AutomationProperties.SetHelpText(Box, RoomWords.NameLine);
        Typography.SetNumeralAlignment(count, FontNumeralAlignment.Tabular);
        count.Foreground = (Brush)Application.Current.Resources["HazeBrush"];
        Children.Add(Box);
        Children.Add(count);
        Box.TextChanged += (_, _) => OnText();
        Box.KeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                Entered?.Invoke();
            }
        };
        // The end holds the count, so the template's clear button stays out.
        Box.Loaded += (_, _) =>
        {
            // Text given before the field was in the window: its count too.
            ShowCount();
            if (Kaeri.Windows.Pages.ChatField.Find(Box, "DeleteButton") is Button clear)
            {
                clear.Width = 0;
                clear.MinWidth = 0;
                clear.Opacity = 0;
                clear.IsTabStop = false;
                clear.IsHitTestVisible = false;
            }
        };
    }

    /// <summary>The field as the engine says the name is: the chosen name as text, the device's kind as the placeholder.</summary>
    public void Show(RoomNameView? name, bool keepTyping = false)
    {
        max = name?.Max ?? RoomNaming.Max;
        Box.PlaceholderText = name?.Device ?? "";
        if (!keepTyping)
        {
            var chosen = name?.Chosen ?? "";
            if (Box.Text != chosen)
            {
                Box.Text = chosen;
                Box.SelectionStart = chosen.Length;
            }
        }
        ShowCount();
    }

    public string Text => Box.Text;

    void OnText()
    {
        if (cleaning)
            return;
        var text = Box.Text;
        var clean = RoomNaming.Clean(text);
        if (clean != text)
        {
            // Keep the caret where it was, less what cleaning took out before it.
            var at = Math.Max(0, Box.SelectionStart - (text.Length - clean.Length));
            cleaning = true;
            Box.Text = clean;
            Box.SelectionStart = Math.Min(at, clean.Length);
            cleaning = false;
            // A paste cut to fit says so.
            if (RoomNaming.Cut(text, clean, max) is { } cut)
                Say(cut, "room-name-cut");
        }
        ShowCount();
        Changed?.Invoke();
    }

    void ShowCount()
    {
        var shown = RoomNaming.Count(Box.Text, max);
        count.Text = shown ?? "";
        count.Visibility = shown is null ? Visibility.Collapsed : Visibility.Visible;
        // Read as words, "24 of 24 characters", not "24 slash 24".
        var spoken = RoomNaming.CountSpoken(Box.Text, max);
        AutomationProperties.SetName(count, spoken ?? "");
        Box.Padding = new Thickness(10, 5, shown is null ? 10 : 22 + shown.Length * 7, 6);
        // Said once at the limit.
        var full = RoomNaming.Length(Box.Text) >= max;
        if (full && !toldFull && spoken is not null)
            Say(spoken, "room-name-count");
        toldFull = full;
    }

    void Say(string text, string id) =>
        FrameworkElementAutomationPeer.FromElement(Box)?.RaiseNotificationEvent(
            AutomationNotificationKind.Other, AutomationNotificationProcessing.ImportantMostRecent, text, id);
}
