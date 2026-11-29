using Kaeri.App;
using Kaeri.Engine.Core;
using Kaeri.Engine.Model;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Kaeri.Windows.Pages;

/// <summary>
/// A party's episode that none of this device's sources found: the viewer is in the room with
/// nothing playing. Choose source lists what each source has for the episode, and the one picked
/// plays with the room; Not now stays in the room, and Leave party leaves it. A cast that
/// couldn't start on a TV opens the same list on its own, for the episode to play here.
/// </summary>
sealed class PartySourceDialog
{
    readonly Ctx ctx;
    readonly ContentDialog dialog;
    readonly uint id;
    readonly string episode;
    readonly StackPanel body = new() { Spacing = 12, Width = 440 };
    readonly ListView list = new() { SelectionMode = ListViewSelectionMode.Single, MaxHeight = 260 };
    readonly ProgressRing ring = new() { Width = 16, Height = 16, IsActive = true };
    readonly FontIcon mark = new() { Glyph = "\uEA39", FontSize = 16, Opacity = 0 };
    readonly TextBlock line = Ui.Text("", "HazeBodyStyle");
    /// <summary>What each source said when none listed a release, one line each.</summary>
    readonly StackPanel reasons = new() { Spacing = 4 };
    SourceCandidate[]? candidates;
    bool choosing, failed, openProviders;

    readonly NoSourceWhy why;
    readonly string reason;
    readonly bool alone;

    /// <summary>The episode's sources on their own, outside a party: the one picked plays here.</summary>
    public static PartySourceDialog ForEpisode(Ctx ctx, XamlRoot root, uint id, string episode) =>
        new(ctx, root, id, episode, NoSourceWhy.NotFound, "", alone: true);

    public PartySourceDialog(Ctx ctx, XamlRoot root, uint id, string episode, NoSourceWhy why, string reason, bool alone = false)
    {
        this.alone = alone;
        this.ctx = ctx;
        this.id = id;
        this.episode = episode;
        this.why = why;
        this.reason = reason;
        dialog = new ContentDialog
        {
            XamlRoot = root,
            Content = body,
            SecondaryButtonText = T.PartyLeave,
            CloseButtonText = T.PartyNotNow,
        };
        // The actions that fit the answer: nothing to choose before the episode is out, the
        // plugins to add when there are no sources, and the sources' list otherwise.
        switch (why)
        {
            case NoSourceWhy.NotAired:
                dialog.DefaultButton = ContentDialogButton.Close;
                break;
            case NoSourceWhy.NoSources:
                dialog.PrimaryButtonText = T.PartyOpenSources;
                openProviders = true;
                break;
            default:
                dialog.PrimaryButtonText = T.PlayerChooseSource;
                break;
        }
        if (why != NoSourceWhy.NotAired)
        {
            dialog.DefaultButton = ContentDialogButton.Primary;
            dialog.PrimaryButtonStyle = Ui.Res<Style>("AccentButtonStyle");
        }
        dialog.PrimaryButtonClick += OnPrimary;
        dialog.SecondaryButtonClick += (_, _) => ctx.Send(new Command.PartyLeave());
        list.SelectionChanged += (_, _) => dialog.IsPrimaryButtonEnabled = list.SelectedIndex >= 0;
        AutomationProperties.SetName(list, T.PartySourcesLabel);
        AutomationProperties.SetLiveSetting(line, AutomationLiveSetting.Polite);
        if (alone)
        {
            dialog.SecondaryButtonText = "";
            dialog.CloseButtonText = T.ActionCancel;
            Choose();
        }
        else
            First();
    }

    /// <summary>The dialog that is up, for a screenshot run to press Choose source in.</summary>
    public static PartySourceDialog? Showing { get; private set; }

    public async Task ShowAsync()
    {
        Showing = this;
        ctx.Batch += Heard;
        var answer = ContentDialogResult.None;
        try
        {
            answer = await Dialogs.Show(dialog);
        }
        finally
        {
            ctx.Batch -= Heard;
            if (Showing == this)
                Showing = null;
        }
        // Only Open sources goes there: Not now, Escape and a party that ended stay where they are.
        if (openProviders && answer == ContentDialogResult.Primary)
            ctx.Go("providers");
    }

    /// <summary>Whether this is the dialog for <paramref name="episode"/> of <paramref name="title"/>.</summary>
    public bool Asks(uint title, string episode) => id == title && this.episode == episode;

    /// <summary>Closes it, or drops it if it is still waiting behind another dialog.</summary>
    public void Close() => Dialogs.Close(dialog);

    string What => ctx.Known.Entry(id) is { } entry ? T.EpisodeLabelOf(episode, entry.Title) : T.EpisodeLabel(episode);

    void First()
    {
        body.Children.Clear();
        var place = ctx.Known.Party is { } party ? T.PartyInRoomIdle(party.Room, party.Server) : T.PartyInRoomIdlePlain;
        switch (why)
        {
            case NoSourceWhy.NotAired:
                // The schedule's own words, already in the person's language, say when it airs.
                dialog.Title = T.PartyNosourceUnairedTitle(episode);
                body.Children.Add(Ui.Text(place, "BodyTextBlockStyle"));
                body.Children.Add(Ui.Haze(T.PartyNosourceUnairedWhen(reason)));
                break;
            case NoSourceWhy.NoSources:
                dialog.Title = T.PartyNosourceNoneTitle;
                body.Children.Add(Ui.Text(place, "BodyTextBlockStyle"));
                body.Children.Add(Ui.Haze(T.PartyNosourceNoneDetail(What)));
                break;
            default:
                dialog.Title = T.PartyNosourceMissingTitle;
                body.Children.Add(Ui.Text(place, "BodyTextBlockStyle"));
                body.Children.Add(Ui.Haze(T.PartyNosourceMissingDetail(reason.TrimEnd('.'), What)));
                break;
        }
    }

#if KAERI_TESTING
    public void RehearseChoose() => Choose();

    /// <summary>A screenshot's answer in which no source lists anything, each with its reason.</summary>
    public void RehearseMissed(MissedListing[] missed)
    {
        if (!choosing)
            Choose();
        rehearsed = true;
        Listed([], missed);
    }

    /// <summary>A screenshot's answer is on screen: the engine's own, however late, stays out.</summary>
    bool rehearsed;
#else
    const bool rehearsed = false;
#endif

    void OnPrimary(ContentDialog sender, ContentDialogButtonClickEventArgs args)
    {
        if (openProviders)
            return;
        if (!choosing || failed)
        {
            args.Cancel = true;
            Choose();
            return;
        }
        if (list.SelectedIndex < 0 || candidates is null)
        {
            args.Cancel = true;
            return;
        }
        var pick = candidates[list.SelectedIndex];
        // In the room already: this play plays with it.
        ctx.Send(new Command.PlaySource(id, episode, pick.ProviderId, pick.Id));
    }

    /// <summary>Step two: what each source lists for the episode, loading in place.</summary>
    void Choose()
    {
        dialog.Title = T.PartyChooseSourceFor(episode);
        dialog.PrimaryButtonText = alone ? T.ActionPlay : T.PartyPlayWith;
        dialog.IsPrimaryButtonEnabled = false;
        if (!choosing)
        {
            body.Children.Clear();
            // The ring while looking, the error mark in its place if that failed: the line stays put.
            var waiting = new Grid { ColumnSpacing = 8, MinHeight = 20 };
            waiting.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            waiting.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            waiting.Children.Add(ring);
            waiting.Children.Add(mark);
            Grid.SetColumn(line, 1);
            waiting.Children.Add(line);
            body.Children.Add(waiting);
            body.Children.Add(reasons);
            body.Children.Add(list);
        }
        choosing = true;
        failed = false;
        candidates = null;
        reasons.Children.Clear();
        list.Items.Clear();
        list.Opacity = 0;
        ring.IsActive = true;
        ring.Opacity = 1;
        mark.Opacity = 0;
        line.Foreground = Ui.Res<Brush>("TextFillColorSecondaryBrush");
        line.Text = T.PartyLookingSources;
        ctx.Send(new Command.LoadSources(id, episode));
    }

    void Heard(IReadOnlyList<Event> batch)
    {
        foreach (var e in batch)
        {
            switch (e)
            {
                case Event.Sources s when choosing && !rehearsed && s.Id == id && s.Episode == episode:
                    Listed(s.Candidates, s.Missed);
                    break;
                // The listing ended before asking any source: why, as the alert beside it says.
                // Only this episode's: an alert about anything else leaves the wait going.
                case Event.SourcesFailed f when choosing && !rehearsed && candidates is null && !failed && f.Id == id && f.Episode == episode:
                    Failed(f.Why.Text());
                    break;
                case Event.PartyLeft when !alone:
                    Close();
                    return;
                case Event.PartyJoined or Event.PartyState when !choosing && !alone:
                    First();
                    break;
            }
        }
    }

    void Failed(string why)
    {
        failed = true;
        ring.IsActive = false;
        ring.Opacity = 0;
        mark.Glyph = "\uEA39";
        mark.Foreground = Ui.Res<Brush>("SystemFillColorCriticalBrush");
        mark.Opacity = 1;
        line.Foreground = Ui.Res<Brush>("SystemFillColorCriticalBrush");
        line.Text = why;
        dialog.PrimaryButtonText = T.ActionTryAgain;
        dialog.IsPrimaryButtonEnabled = true;
    }

    void Listed(SourceCandidate[] found, MissedListing[] missed)
    {
        candidates = found;
        ring.IsActive = false;
        ring.Opacity = 0;
        list.Items.Clear();
        // An answer, not a failure: the mark in the ring's place says so in the line's colour.
        mark.Glyph = "\uE946";
        mark.Foreground = Ui.Res<Brush>("TextFillColorSecondaryBrush");
        mark.Opacity = 1;
        reasons.Children.Clear();
        if (found.Length == 0 && missed.Length > 0)
        {
            // What each source said, by the name it goes by: one that failed or was held back
            // is not one without the episode, and Try again asks it anew. The line over them
            // claims only what the sources that answered said.
            line.Text = ReleasePicker.NoneLists(missed, episode);
            foreach (var m in missed)
                reasons.Children.Add(Ui.Text(ReleasePicker.Missed(m, episode), "BodyTextBlockStyle"));
            if (missed.Any(m => ReleasePicker.Unreached(m.Miss)))
            {
                failed = true;
                dialog.PrimaryButtonText = T.ActionTryAgain;
            }
            else
            {
                dialog.PrimaryButtonText = T.PartyOpenSources;
                openProviders = true;
            }
            dialog.IsPrimaryButtonEnabled = true;
            return;
        }
        if (found.Length == 0)
        {
            line.Text = T.PartyNoSourceLists(episode);
            dialog.PrimaryButtonText = T.PartyOpenSources;
            dialog.IsPrimaryButtonEnabled = true;
            openProviders = true;
            return;
        }
        line.Text = T.PartySourcesFound(found.Length);
        foreach (var c in found)
        {
            var row = new StackPanel { Padding = new Thickness(0, 4, 0, 4) };
            row.Children.Add(Ui.Text(c.Title, wrap: false));
            row.Children.Add(Ui.Text(ReleasePicker.Detail(c), "HazeCaptionStyle", wrap: false));
            list.Items.Add(new ListViewItem { Content = row });
        }
        // The only release is the one to play: picked already, so Play works at once.
        list.SelectedIndex = ReleasePicker.Preselected(found);
        dialog.IsPrimaryButtonEnabled = list.SelectedIndex >= 0;
        Motion.Show(list);
    }
}
