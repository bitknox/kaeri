using Kaeri.App;
using Kaeri.Engine.Core;
using Kaeri.Engine.Ffi;
using Kaeri.Engine.Model;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml.Navigation;
using K = Kaeri.Engine.Model.SettingKey;

namespace Kaeri.Windows.Pages;

/// <summary>
/// Settings, styled as Windows 11 Settings: the panes as a list with icons, the pane's rows as
/// setting cards grouped under their headings. Rows follow the engine's settings view: a switch
/// for a setting that is on or off, a drop-down of the catalog's values for a stepped one, a box
/// for a typed one. Tracker tokens live in Credential Manager, so token storage is not a row, and
/// the theme is dark only in this version.
/// </summary>
public sealed partial class SettingsPage : Page
{
    /// <summary>A pane: its name (what navigation asks for), its icon, and its groups by id, each with its settings.</summary>
    sealed record Pane(string Name, string Glyph, (string Group, K[] Keys)[] Groups)
    {
        /// <summary>The pane's name as the list shows it.</summary>
        public string Title => Name switch
        {
            "general" => T.SettingsGroupGeneral,
            "playback" => T.SettingsGroupPlayback,
            "reading" => T.SettingsGroupReading,
            "downloads" => T.NavDownloads,
            "notifications" => T.SettingsGroupNotifications,
            "sources" => T.SourcesTitle,
            "accounts" => T.NavAccounts,
            "devices" => T.DevicesTitle,
            "profiles" => T.ProfilesTitle,
            "integrations" => T.SettingsGroupIntegrations,
            "advanced" => T.SettingsGroupAdvanced,
            _ => T.AboutTitle,
        };
    }

    static readonly Pane[] PaneList =
    [
        // As the Mac's: how titles read and which show, the app's language, and the titles hidden.
        new("general", "",
        [
            ("titles", [K.Titles, K.AdultTitles]),
            // Laid out by LanguageCard: the app's own language, kept by this app.
            ("language", []),
        ]),
        new("playback", "",
        [
            ("watching", [K.Trailers, K.HoverCards, K.Translation, K.Quality, K.Subtitles, K.CommitThreshold]),
            ("player", [K.AutoNext, K.UpNextCountdown, K.PreloadMetered, K.SkipOpening, K.SkipRecap, K.SkipFiller, K.MarkChapters, K.SkipButton, K.FindSkipTimes, K.AskWasOpening, K.ShareSkipTimes, K.Fullscreen]),
            ("picture", [K.Upscaling, K.NightMode, K.SpoilerProtection, K.Motion]),
            // Laid out by SubtitleSettings: the preview and its ten rows.
            ("subtitles", [K.SubtitleSize]),
        ]),
        // Laid out by ShowReading (SettingsPage.Reading.cs); listed only while Kaeri reads here.
        new("reading", "\uE736", []),
        new("downloads", "",
        [
            ("files", [K.DownloadDir, K.DownloadQuality, K.MergeSubtitles, K.DownloadHook]),
            ("ahead", [K.KeepNextEpisodes]),
            ("reading", [K.NewChapters, K.DeleteAfterReading, K.ShowVolumes]),
        ]),
        new("notifications", "", [("new-episodes", [K.EpisodeNotifications]), ("new-chapters", [K.ChapterNotifications])]),
        new("sources", "",
        [
            // Laid out by ShowTorrents: the switch, the optional proxy and its check.
            ("torrents", [K.Torrents]),
            ("seeding", [K.KeepSeeding, K.SeedRatio, K.SeedHours, K.UploadLimit]),
        ]),
        new("accounts", "", []),
        new("devices", "\uE772", []),
        new("profiles", "\uE716", []),
        new("integrations", "",
        [
            ("discord", [K.Presence, K.PresenceTitle, K.PresenceRich]),
            ("discussions", [K.EpisodeDiscussions, K.CommentImages]),
            ("updates", [K.UpdateCheck]),
        ]),
        new("advanced", "", [("mpv", [K.MpvOptions])]),
        new("about", "", []),
    ];

    /// <summary>A group's heading, from its id.</summary>
    static string GroupHeading(string group) => group switch
    {
        "titles" => T.SettingsGroupTitles,
        "language" => T.SettingsLanguage,
        "watching" => T.SettingsGroupWatching,
        "player" => T.SettingsGroupPlayer,
        "picture" => T.SettingsGroupPicture,
        "subtitles" => T.SettingsGroupSubtitles,
        "files" => T.SettingsGroupFiles,
        "ahead" => T.SettingsGroupAhead,
        "new-episodes" => T.SettingsNewEpisodes,
        "reading" => T.SettingsGroupReading,
        "new-chapters" => T.SettingsChapterNotifications,
        "torrents" => T.TorrentsTitle,
        "seeding" => T.DownloadsSeedingTitle,
        "discord" => T.SettingsDiscord,
        "discussions" => T.DiscussionSettingsGroup,
        "updates" => T.UpdatesTitle,
        _ => T.SettingsGroupMpv,
    };

    /// <summary>A setting's row title, from the catalogue.</summary>
    static string Title(K key) => key switch
    {
        K.Theme => T.SettingsTheme,
        K.Motion => T.SettingsMotion,
        K.Titles => T.SettingsTitleLanguage,
        K.Trailers => T.SettingsLabelTrailers,
        K.HoverCards => T.SettingsLabelHoverCards,
        K.Translation => T.SettingsAudio,
        K.Quality => T.SettingsQuality,
        K.Subtitles => T.PlayerSubtitles,
        K.CommitThreshold => T.SettingsCountsWatched,
        K.AutoNext => T.SettingsAutoPlay,
        K.SkipOpening => T.SettingsSkipOpening,
        K.SkipFiller => T.SettingsSkipFiller,
        K.SkipRecap => T.SettingsSkipRecap,
        K.FindSkipTimes => T.SettingsFindSkips,
        K.AskWasOpening => T.SettingsAskWasOpening,
        K.ShareSkipTimes => T.SettingsShareSkips,
        K.MarkChapters => T.SettingsMarkOpening,
        K.SkipButton => T.SettingsSkipButton,
        K.Fullscreen => T.SettingsStartFullscreen,
        K.Upscaling => T.PlayerUpscaling,
        K.PlayerUi => T.SettingsPlayerInterface,
        K.NightMode => T.PlayerNightMode,
        K.DownloadDir => T.DownloadsFolder,
        K.MergeSubtitles => T.SettingsMergeSubtitles,
        K.KeepSeeding => T.SettingsKeepSeeding,
        K.DownloadHook => T.SettingsAfterDownload,
        K.Presence => T.SettingsDiscordPresence,
        K.PresenceTitle => T.SettingsPresenceTitle,
        K.PresenceRich => T.SettingsPresenceRich,
        K.Torrents => T.SettingsTorrentSource,
        K.SeedRatio => T.SettingsSeedAfter,
        K.SeedHours => T.SettingsSeedFor,
        K.UploadLimit => T.SettingsUploadLimit,
        K.TokenStorage => T.SettingsTokenStorage,
        K.UpdateCheck => T.SettingsCheckUpdates,
        K.UpdateBeta => T.UpdatesBeta,
        K.SourceOrder => T.SettingsSourceOrder,
        K.UpNextCountdown => T.SettingsUpNextCountdown,
        K.PreloadMetered => T.SettingsPreloadMetered,
        K.SpoilerProtection => T.SettingsSpoiler,
        K.ShowFollowing => T.SettingsAnilistFollowing,
        K.DownloadQuality => T.DownloadsQuality,
        K.KeepNextEpisodes => T.SettingsKeepNext,
        K.DownloadsOnCellular => T.SettingsDownloadsCellular,
        K.TorrentsOnCellular => T.SettingsTorrentsCellular,
        K.ChapterDownloadsOnCellular => T.SettingsChapterDownloadsCellular,
        K.KeepChaptersReady => T.SettingsKeepChaptersReady,
        K.DeleteAfterReading => T.SettingsDeleteAfterReading,
        K.ShowVolumes => T.SettingsShowVolumes,
        K.OpdsFeed => T.SettingsOpdsFeed,
        K.OpdsPassword => T.SettingsOpdsPassword,
        K.OpdsPort => T.SettingsOpdsPort,
        K.SeriesChoicesFollow => T.SettingsSeriesChoicesFollow,
        K.LookFollows => T.SettingsLookFollows,
        K.NewChapters => T.SettingsNewChaptersDownload,
        K.WebtoonMode => T.SettingsReaderWebtoons,
        K.SendProgressAfter => T.SettingsSendProgressAfter,
        K.WhenTrackersDisagree => T.SettingsWhenTrackersDisagree,
        K.CountsAsRead => T.SettingsCountsRead,
        K.ChapterNotifications => T.SettingsChapterNotifications,
        K.DownloadsFinished => T.SettingsDownloadsFinished,
        K.OpenAt => T.SettingsOpenAt,
        K.AdultTitles => T.SettingsAdult,
        K.EpisodeNotifications => T.SettingsEpisodeNotifications,
        K.EpisodeDiscussions => T.SettingsEpisodeDiscussions,
        K.CommentImages => T.SettingsCommentImages,
        K.CastTvs => T.SettingsLabelCastTvs,
        K.TorrentsWhileCasting => T.SettingsLabelTorrentsWhileCasting,
        K.UdpTrackersWithProxy => T.TorrentsProxyUdpTrackers,
        _ => T.SettingsMpvOptions,
    };

    readonly Ctx ctx = Ctx.Current;
    Pane pane = PaneList[0];
    bool quiet, narrow, picking;
    /// <summary>The Last check card while it shows, kept up to date in place: the guard's word and how long ago.</summary>
    SettingsCard? guardCard;
    /// <summary>Protect with while it shows, and until when it says a proxy was saved.</summary>
    SettingsCard? protectCard;
    StackPanel? savedMark;
    DateTimeOffset? savedUntil;
    readonly Microsoft.UI.Dispatching.DispatcherQueueTimer savedClock;
    readonly Microsoft.UI.Dispatching.DispatcherQueueTimer guardClock;

    public SettingsPage()
    {
        InitializeComponent();
        foreach (var p in PaneList)
        {
            var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12, Height = 36 };
            line.Children.Add(new FontIcon { Glyph = p.Glyph, FontSize = 16, VerticalAlignment = VerticalAlignment.Center });
            line.Children.Add(new TextBlock { Text = p.Title, VerticalAlignment = VerticalAlignment.Center });
            var item = new ListViewItem { Content = line, Tag = p };
            AutomationProperties.SetName(item, p.Title);
            Panes.Items.Add(item);
        }
        State.Placeholders = () =>
        {
            var plates = new StackPanel { Spacing = 4 };
            plates.Children.Add(States.Plate(120, 14, 3));
            for (var i = 0; i < 5; i++)
                plates.Children.Add(new Border { Height = 48, CornerRadius = new CornerRadius(4), Background = Ui.Res<Microsoft.UI.Xaml.Media.Brush>("RaisedBrush") });
            return plates;
        };
        State.ActivityText = T.SettingsLoading;
        // "2 min ago" moves on while the Proxy check card is on screen.
        guardClock = Timers.Weak(this, TimeSpan.FromSeconds(30), true, static page => page.ShowProxyCheck());
        savedClock = Timers.Weak(this, TimeSpan.FromSeconds(8), false, static page => page.ShowSaved());
        // The frame keeps the page for the next visit: its cards are built once, which is most of
        // what opening Settings costs, and the pane and the scroll stay where they were.
        NavigationCacheMode = NavigationCacheMode.Enabled;
        // A redraw held back while a box was typed in is made once the box is left.
        Cards.LostFocus += (_, _) => DispatcherQueue.TryEnqueue(() =>
        {
            if (held && !Ui.TypingIn(Cards))
                Show();
        });
    }

    /// <summary>The pane last open, so Settings opens there again while the app runs.</summary>
    static string? lastPane;

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        // Heard from each visit's start, before the page is loaded, until the frame moves on.
        ctx.Tv.Changed += TvChanged;
        Sync.SyncDialogs.Changed += SyncChanged;
        ctx.Known.ConflictsChanged += ShowConflicts;
        HearReading();
        ctx.Hear(this, Heard, () =>
        {
            ctx.Known.ConflictsChanged -= ShowConflicts;
            LeaveReading();
            ctx.Tv.Changed -= TvChanged;
            Sync.SyncDialogs.Changed -= SyncChanged;
            guardClock.Stop();
            savedClock.Stop();
        });
        var was = Panes.SelectedIndex;
        ShowPane(e.Parameter as string ?? lastPane ?? ctx.Options.Pane ?? "general");
        // The same pane again: what changed while away reaches its cards in place.
        if (was >= 0 && Panes.SelectedIndex == was)
            Show();
        ReadyPanes();
    }

    /// <summary>Opens a pane on this page, as navigation does and as the window asks while Settings is already open.</summary>
    internal void ShowPane(string name)
    {
        // Hidden titles moved from a Library pane into General, as the Mac has them.
        if (name == "library")
            name = "general";
        var at = Array.FindIndex(PaneList, p => p.Name == name);
        Panes.SelectedIndex = at < 0 ? 0 : at;
        if (narrow && picking)
        {
            picking = false;
            Layout();
        }
    }

    void Heard(IReadOnlyList<Event> batch)
    {
        if (privateToggle is { } toggle && batch.Any(e => e is Event.Private))
            toggle.IsOn = ctx.Known.Private.On;
        if (batch.Any(e => e is Event.HiddenTitles) && pane.Name == "general")
            FillHidden();
        if (batch.Any(e => e is Event.Settings || e is Event.Profiles && pane.Name == "profiles"
            || pane.Name == "devices" && (e is Event.SyncStatus || e is Event.Cards cards && cards.V1.Any(c => notesWaiting.Remove(c.Id)))))
            Show();
        else if (batch.Any(e => e is Event.RoomRelays or Event.RoomName))
            Refresh();
        else if (batch.Any(e => e is Event.TorrentProxy))
            ShowProxyCheck();
    }

    void OnPaneChanged(object sender, SelectionChangedEventArgs e)
    {
        if ((Panes.SelectedItem as ListViewItem)?.Tag is Pane p)
        {
            if (p.Name != "reading")
                feedOpen = false;
            pane = p;
            lastPane = p.Name;
            Show();
        }
    }

    /// <summary>Narrow, a click on a pane opens it in the panes' place.</summary>
    void OnPaneClicked(object sender, ItemClickEventArgs e)
    {
        if (!narrow)
            return;
        picking = false;
        Layout();
    }

    void OnCrumb(BreadcrumbBar sender, BreadcrumbBarItemClickedEventArgs e)
    {
        if (e.Index == 0)
        {
            picking = true;
            Layout();
        }
    }

    void OnColumnsSizeChanged(object sender, SizeChangedEventArgs e)
    {
        var now = e.NewSize.Width < 760;
        if (now == narrow)
            return;
        narrow = now;
        picking = false;
        Layout();
    }

    void Layout()
    {
        PaneColumn.Width = narrow ? (picking ? new GridLength(1, GridUnitType.Star) : new GridLength(0)) : new GridLength(200);
        Panes.Visibility = !narrow || picking ? Visibility.Visible : Visibility.Collapsed;
        CardScroll.Visibility = !narrow || !picking ? Visibility.Visible : Visibility.Collapsed;
        Grid.SetColumn(Panes, 0);
        Crumbs.Visibility = narrow ? Visibility.Visible : Visibility.Collapsed;
        Crumbs.ItemsSource = picking ? new[] { T.SettingsTitle } : new[] { T.SettingsTitle, pane.Title };
    }

    static T Res<T>(string key) => (T)Application.Current.Resources[key];

    /// <summary>The pane the cards were last made for, and what decided which cards it has.</summary>
    string? shownPane, shapeDrawn;
    /// <summary>A redraw waits for the box being typed in to be left.</summary>
    bool held;
    /// <summary>Each card's way to take the engine's latest value in place.</summary>
    readonly List<Action> refresh = [];

    /// <summary>
    /// The pane as the engine last said. The cards are made once for a pane; after that a change
    /// sets each control's value, line and enabled state in place, so a switch finishes its slide,
    /// the card under the pointer keeps its hover and a box keeps what is typed in it. The cards
    /// are made again only when which cards the pane has changed, and not while a box in it is
    /// being typed in; the scroll offset and the focus stay where they were.
    /// </summary>
    void Show()
    {
        var same = shownPane == pane.Name;
        var shape = Shape();
        if (same && shape == shapeDrawn)
        {
            held = false;
            Refresh();
            return;
        }
        if (same && Ui.TypingIn(Cards))
        {
            held = true;
            Refresh();
            return;
        }
        held = false;
        // A group started over elsewhere changes the cloud card and the Recovery key rows in place.
        if (same && pane.Name == "devices" && StartedOverInPlace())
        {
            shapeDrawn = shape;
            Refresh();
            return;
        }
        if (!same)
        {
            if (shownPane is { } left && Keeps(left) && shapeDrawn is not null)
                kept[left] = Save(shapeDrawn);
            if (kept.Remove(pane.Name, out var again) && again.Shape == shape)
            {
                guardClock.Stop();
                Load(again, cards: true);
                shownPane = pane.Name;
                shapeDrawn = shape;
                State.Done();
                Refresh();
                if (hiddenGroup is not null)
                    FillHidden();
                CardScroll.ChangeView(null, 0, null, disableAnimation: true);
                return;
            }
        }
        var offset = CardScroll.VerticalOffset;
        var focus = same ? Ui.MarkFocus(Cards) : null;
        Build();
        shownPane = pane.Name;
        shapeDrawn = shape;
        if (!same)
        {
            // Another pane starts at its top.
            CardScroll.ChangeView(null, 0, null, disableAnimation: true);
            return;
        }
        CardScroll.UpdateLayout();
        CardScroll.ChangeView(null, offset, null, disableAnimation: true);
        Ui.RestoreFocus(Cards, focus);
    }

    void Refresh()
    {
        var was = quiet;
        quiet = true;
        foreach (var set in refresh)
            set();
        quiet = was;
    }

    /// <summary>What decides which cards the pane has, and for Accounts and Devices what they say.</summary>
    string Shape() => pane.Name switch
    {
        // Its cards keep themselves current, so the pane changes shape only when the engine first
        // gives Show people you follow.
        "accounts" => $"accounts|{ctx.Known.Setting(K.ShowFollowing) is not null}",
        "devices" => DevicesKey(),
        "profiles" => Drawn.Fingerprint(ctx.Known.Profiles),
        "reading" => ReadingShape(),
        // The crash reports redraw alone (ShowCrashes), so About's top and its update panel stay.
        "about" => Drawn.Fingerprint(ctx.Known.Setting(K.UpdateBeta) is null),
        _ => SettingsShape(),
    };

    /// <summary>A settings pane's rows: which of its keys the engine has, and what adds or takes away a card.</summary>
    string SettingsShape()
    {
        if (ctx.Known.Settings is not { } settings)
            return "";
        var parts = new List<object?>();
        foreach (var (group, keys) in pane.Groups)
            parts.Add((group, keys.Where(k => ctx.Known.Setting(k) is not null).ToArray()));
        parts.Add(settings.PresenceAvailable);
        parts.Add(SettingsCatalog.IsOn(ctx.Known.Setting(K.Torrents)));
        parts.Add(settings.Torrent.Proxy is null);
        parts.Add(ctx.Known.Setting(K.TorrentsWhileCasting) is null);
        parts.Add(ctx.Known.Setting(K.UdpTrackersWithProxy) is null);
        parts.Add(ctx.Tv.Available && ctx.Known.Setting(K.CastTvs) is not null);
        parts.Add(settings.SubtitleStyle is null);
        parts.Add((ctx.Known.Medium.Choosable, ctx.Known.Medium.Answer));
        return Drawn.Fingerprint(parts);
    }

    /// <summary>
    /// The settings panes built once and kept, so going back to one shows it at once with its
    /// values brought up to date in place. Accounts, Devices, Profiles, About and Sources draw
    /// from live state of their own each time and are built on each visit.
    /// </summary>
    static bool Keeps(string name) => name is "general" or "playback" or "downloads" or "notifications" or "integrations" or "advanced";

    readonly Dictionary<string, Built> kept = [];
    /// <summary>While a pane is built ahead, off the screen.</summary>
    bool readying;

    /// <summary>A pane's cards and what the page holds of them.</summary>
    sealed record Built(
        string Shape,
        UIElement[] Children,
        Action[] Refresh,
        SettingsCard? Guard,
        SettingsCard? Protect,
        StackPanel? SavedMark,
        StackPanel? TvGroup,
        string? TvsDrawn,
        SettingsCard? Conflicts,
        StackPanel? HiddenGroup,
        TextBlock? HiddenNone,
        KeyValuePair<uint, FrameworkElement>[] HiddenRows);

    Built Save(string shape) => new(shape, [.. Cards.Children], [.. refresh], guardCard, protectCard, savedMark, tvGroup, tvsDrawn,
        conflictsCard, hiddenGroup, hiddenNone, [.. hiddenRows]);

    void Load(Built b, bool cards)
    {
        if (cards)
        {
            Cards.Children.Clear();
            foreach (var child in b.Children)
                Cards.Children.Add(child);
        }
        refresh.Clear();
        refresh.AddRange(b.Refresh);
        (guardCard, protectCard, savedMark, tvGroup, tvsDrawn, conflictsCard) = (b.Guard, b.Protect, b.SavedMark, b.TvGroup, b.TvsDrawn, b.Conflicts);
        (hiddenGroup, hiddenNone) = (b.HiddenGroup, b.HiddenNone);
        hiddenRows.Clear();
        foreach (var (id, row) in b.HiddenRows)
            hiddenRows[id] = row;
    }

    /// <summary>
    /// Once Settings is up, the other panes are built one at a time while the app is idle, into a
    /// panel off the screen, so the first visit to each is as quick as a later one.
    /// </summary>
    void ReadyPanes()
    {
        if (narrow || ctx.Known.Settings is null)
            return;
        var next = PaneList.FirstOrDefault(p => Keeps(p.Name) && p.Name != shownPane && !kept.ContainsKey(p.Name));
        if (next is null)
            return;
        DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, async () =>
        {
            await Task.Delay(120);
            if (Frame?.Content != this || narrow || kept.ContainsKey(next.Name) || next.Name == shownPane || Ui.TypingIn(Cards))
                return;
            var onScreen = Save(shapeDrawn ?? "");
            var (showing, panel) = (pane, Cards);
            var wasQuiet = quiet;
            readying = true;
            try
            {
                pane = next;
                Cards = new StackPanel { Spacing = 4 };
                refresh.Clear();
                Build();
                var made = Save(Shape());
                // The cards wait outside any panel, to be put back into the page's own.
                Cards.Children.Clear();
                kept[next.Name] = made;
            }
            finally
            {
                readying = false;
                (pane, Cards) = (showing, panel);
                Load(onScreen, cards: false);
                quiet = wasQuiet;
                State.Done();
                if (guardCard is not null)
                {
                    ShowProxyCheck();
                    guardClock.Start();
                }
            }
            ReadyPanes();
        });
    }

    void Build()
    {
        quiet = true;
        refresh.Clear();
        Cards.Children.Clear();
        guardCard = null;
        protectCard = null;
        tvGroup = null;
        conflictsCard = null;
        hiddenGroup = null;
        guardClock.Stop();
        if (narrow)
            Layout();
        switch (pane.Name)
        {
            case "accounts":
                ShowAccounts();
                break;
            case "devices":
                ShowDevices();
                break;
            case "profiles":
                ShowProfiles();
                break;
            case "about":
                ShowAbout();
                break;
            case "reading":
                ShowReading();
                break;
            default:
                if (ctx.Known.Settings is null)
                {
                    State.Wait();
                    break;
                }
                tvGroup = null;
                // What Kaeri is for on this PC, first in General where the edition lets it change.
                if (pane.Name == "general" && ctx.Known.Medium.Choosable)
                    Cards.Children.Add(KaeriIsForCard());
                foreach (var (group, keys) in pane.Groups)
                {
                    // Episode groups while watching, chapter groups while reading.
                    if (!GroupShown(group))
                        continue;
                    // Play on TV's setting, between Discord and Updates; the paired TVs are on Devices.
                    if (pane.Name == "integrations" && group == "updates" && ctx.Tv.Available && ctx.Known.Setting(K.CastTvs) is { } castTvs)
                    {
                        Cards.Children.Add(Heading(T.TvPlayOn));
                        Cards.Children.Add(castCard = Card(castTvs));
                    }
                    // Only where the engine was built with a presence to publish.
                    if (keys.Contains(K.Presence) && ctx.Known.Settings is { PresenceAvailable: false })
                        continue;
                    if (group == "torrents")
                    {
                        ShowTorrents();
                        continue;
                    }
                    if (group == "language")
                    {
                        Cards.Children.Add(Heading(GroupHeading(group)));
                        Cards.Children.Add(LanguageCard());
                        continue;
                    }
                    if (group == "subtitles")
                    {
                        if (ctx.Known.Settings?.SubtitleStyle is { } style)
                        {
                            Cards.Children.Add(Heading(T.SettingsGroupSubtitles));
                            SubtitleRows(style);
                        }
                        continue;
                    }
                    // Seeding only says anything once torrents are on.
                    if (group == "seeding" && !SettingsCatalog.IsOn(ctx.Known.Setting(K.Torrents)))
                        continue;
                    var rows = keys.Select(k => ctx.Known.Setting(k)).OfType<SettingRow>().ToList();
                    if (rows.Count == 0)
                        continue;
                    Cards.Children.Add(Heading(GroupHeading(group)));
                    if (group == "seeding")
                        Cards.Children.Add(Note(T.SettingsSeedingOpenOnly));
                    foreach (var row in rows)
                    {
                        var made = Card(row);
                        if (row.Key == K.FindSkipTimes)
                            findCard = made;
                        Cards.Children.Add(made);
                    }
                    // The engine answers with a toast of how many skip times it forgot.
                    if (pane.Name == "playback" && group == "player")
                    {
                        var clear = new Button { Content = T.PlayerSkipClear };
                        // Asks first, as the Mac does: what Kaeri found is gone with it.
                        clear.Click += async (_, _) =>
                        {
                            if (await Ui.Confirm(XamlRoot, T.SettingsClearSkips, T.SettingsClearSkipsConfirm, T.PlayerSkipClear))
                                ctx.Send(new Command.ClearSkipMarks());
                        };
                        Cards.Children.Add(CardFrame(T.SettingsClearSkips, null, clear));
                        AddWatchTogether();
                    }
                    // Beside Motion: how the mouse wheel moves a page.
                    if (pane.Name == "playback" && group == "picture")
                        Cards.Children.Add(SmoothScrollingCard());
                    if (pane.Name == "downloads" && group == "files")
                        Cards.Children.Add(WhenClosingCard());
                }
                if (pane.Name == "general")
                    ShowHidden();
                State.Done();
#if KAERI_TESTING
                if (!readying)
                    Demo();
#endif
                break;
        }
        quiet = false;
    }

    /// <summary>
    /// The subtitle group's preview and rows. A change to the style draws this group again, in
    /// its place, and leaves the rest of the pane as it is.
    /// </summary>
    void SubtitleRows(SubtitleStyle style)
    {
        var drawn = Drawn.Fingerprint(style);
        var rows = new SubtitleSettings(ctx, style, () => quiet).Rows().ToList();
        foreach (var element in rows)
            Cards.Children.Add(element);
        refresh.Add(() =>
        {
            if (ctx.Known.Settings?.SubtitleStyle is not { } now)
                return;
            var said = Drawn.Fingerprint(now);
            var at = rows.Count == 0 ? -1 : Cards.Children.IndexOf(rows[0]);
            if (said == drawn || at < 0)
                return;
            drawn = said;
            var focus = Ui.MarkFocus(Cards);
            foreach (var old in rows)
                Cards.Children.Remove(old);
            rows = new SubtitleSettings(ctx, now, () => quiet).Rows().ToList();
            for (var i = 0; i < rows.Count; i++)
                Cards.Children.Insert(at + i, rows[i]);
            Ui.RestoreFocus(Cards, focus);
        });
    }

    /// <summary>
    /// Hidden titles, at General's foot: what was marked Not interested, each with Restore. A title
    /// hidden until it airs says it comes back by itself. The group keeps its rows by title: one
    /// restored fades out and only it goes, and the engine's later list adds or takes away only
    /// the rows that changed, so the pane never redraws around them.
    /// </summary>
    void ShowHidden()
    {
        Cards.Children.Add(Heading(T.SettingsHiddenTitles));
        Cards.Children.Add(Note(T.SettingsHiddenTitlesBody));
        hiddenGroup = new StackPanel { Spacing = 4 };
        hiddenRows.Clear();
        hiddenNone = Note(T.SettingsHiddenEmpty);
        hiddenNone.Visibility = Visibility.Collapsed;
        hiddenGroup.Children.Add(hiddenNone);
        Cards.Children.Add(hiddenGroup);
        // Asked each time the pane opens; the engine's answer fills the group.
        ctx.Send(new Command.LoadHiddenTitles());
        FillHidden();
    }

    StackPanel? hiddenGroup;
    TextBlock? hiddenNone;
    readonly Dictionary<uint, FrameworkElement> hiddenRows = [];

    void FillHidden()
    {
        if (hiddenGroup is not { } group || hiddenNone is null)
            return;
        // Never "nothing hidden" before the engine has said.
        if (!ctx.Known.HiddenLoaded)
            return;
        var hidden = ctx.Known.Hidden.Where(h => !ctx.Known.RestoredHere.Contains(h.Entry.Id)).ToArray();
        var desired = new List<UIElement> { hiddenNone };
        foreach (var title in hidden)
        {
            if (!hiddenRows.TryGetValue(title.Entry.Id, out var row))
                hiddenRows[title.Entry.Id] = row = HiddenRow(title);
            desired.Add(row);
        }
        foreach (var gone in hiddenRows.Keys.Where(id => !hidden.Any(h => h.Entry.Id == id)).ToList())
            hiddenRows.Remove(gone);
        Drawn.Arrange(group.Children, desired, Ui.HoldingFocus(group, group.Children));
        var none = hidden.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
        if (hiddenNone.Visibility != none)
            hiddenNone.Visibility = none;
    }

    FrameworkElement HiddenRow(HiddenTitle title)
    {
        var row = new Grid { ColumnSpacing = 12, MinHeight = 64, Padding = new Thickness(12, 8, 12, 8), CornerRadius = new CornerRadius(4), Background = Ui.Res<Brush>("RaisedBrush") };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Spacing = 2 };
        text.Children.Add(new TextBlock { Text = title.Entry.Title, Style = Ui.Res<Style>("ShowTitleStyle") });
        if (title.UntilAirs)
            text.Children.Add(new TextBlock { Text = T.SettingsHiddenUntilAirs, Style = Ui.Res<Style>("HazeCaptionStyle") });
        // When it was hidden, as the engine words it ("Hidden 3d ago"); nothing when the time was not kept.
        if (title.HiddenAt > 0)
            text.Children.Add(new TextBlock
            {
                Text = T.SettingsHiddenOn(Wording.AgoCompact(Math.Max(0, DateTimeOffset.UtcNow.ToUnixTimeSeconds() - title.HiddenAt))),
                Style = Ui.Res<Style>("HazeCaptionStyle"),
            });
        row.Children.Add(text);
        var restore = new Button { Content = T.SettingsRestore, MinHeight = 32, VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetName(restore, $"{T.SettingsRestore}, {title.Entry.Title}");
        var id = title.Entry.Id;
        restore.Click += (_, _) =>
        {
            ctx.Known.RestoredHere.Add(id);
            ctx.Send(new Command.RestoreUpNext(id));
            // Focus to the next row's Restore, or the group, before this row fades away.
            var at = hiddenGroup?.Children.IndexOf(row) ?? -1;
            if (hiddenGroup is { } group && at >= 0)
            {
                var next = group.Children.Skip(at + 1).Concat(group.Children.Take(at).Reverse()).OfType<Grid>().FirstOrDefault();
                (next?.Children.OfType<Button>().FirstOrDefault())?.Focus(FocusState.Keyboard);
            }
            Motion.Hide(row);
            DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, async () =>
            {
                await Task.Delay(Motion.FadeOutTime + TimeSpan.FromMilliseconds(50));
                FillHidden();
            });
        };
        Grid.SetColumn(restore, 1);
        row.Children.Add(restore);
        return row;
    }

    StackPanel? tvGroup;
    string? tvsDrawn;

    void TvChanged()
    {
        if (tvGroup is { } group)
            ShowTvs(group);
    }

    /// <summary>
    /// The TVs this PC is paired with, each with what is known of it and Forget, then the way to
    /// pair another, and the code a TV lists this PC with.
    /// </summary>
    void ShowTvs(StackPanel group)
    {
        var tv = ctx.Tv;
        var now = DateTimeOffset.UtcNow;
        var notes = tv.Paired.Select(p => (p, Note: TvWords.Note(p, tv.Connected == p.Fingerprint, now))).ToList();
        // Drawn again only when what it says changed, so a click in it is not lost.
        var key = string.Join("|", notes.Select(n => $"{n.p.Fingerprint},{n.p.Name},{n.Note}")) + tv.ShortFingerprint;
        if (key == tvsDrawn && group.Children.Count > 0)
            return;
        tvsDrawn = key;
        group.Children.Clear();
        foreach (var (paired, note) in notes)
        {
            var forget = new Button { Content = T.ActionForget };
            AutomationProperties.SetName(forget, T.TvForgetLabel(paired.Name));
            forget.Click += async (_, _) =>
            {
                if (XamlRoot is { } root && await Ui.Confirm(root, T.TvForgetTitle(paired.Name), T.TvForgetDetail, T.ActionForget))
                    await tv.Forget(paired.Fingerprint);
            };
            group.Children.Add(CardFrame(paired.Name, note, forget, "\uE7F4"));
        }
        var pair = new Button { Content = T.TvPairMenu };
        pair.Click += (_, _) => tv.OpenPicker();
        group.Children.Add(CardFrame(tv.Paired.Length == 0 ? T.TvNonePaired : T.SettingsAnotherTv, TvWords.PairNote, pair, tv.Paired.Length == 0 ? "\uE7F4" : "\uE710"));
        var foot = Ui.Text(TvWords.Footnote, "HazeCaptionStyle");
        foot.Margin = new Thickness(2, 4, 0, 0);
        group.Children.Add(foot);
    }

    static TextBlock Heading(string text) => new()
    {
        Text = text,
        Style = Res<Style>("BodyStrongTextBlockStyle"),
        Margin = new Thickness(0, 16, 0, 4),
    };

    /// <summary>Smooth scrolling: the app's own setting, kept on this device. Off, the wheel moves pages as Windows does.</summary>
    static SettingsCard SmoothScrollingCard()
    {
        var toggle = new ToggleSwitch { IsOn = SmoothScrolling.On, OnContent = "", OffContent = "", MinWidth = 0 };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle, T.SettingsSmoothScrolling);
        toggle.Toggled += (_, _) => SmoothScrolling.Set(toggle.IsOn);
        return CardFrame(T.SettingsSmoothScrolling, T.SettingsSmoothScrollingDetail, toggle);
    }

    /// <summary>
    /// Hide chat in watch parties: the app's own setting, kept on this device. A party's "Show
    /// chat" turns it off too, so the switch reads it again whenever the pane is shown.
    /// </summary>
    SettingsCard HideChatCard()
    {
        var toggle = new ToggleSwitch { IsOn = ChatSetting.Hidden, OnContent = "", OffContent = "", MinWidth = 0 };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle, T.RoomSettingsHideChat);
        toggle.Toggled += (_, _) =>
        {
            if (!quiet)
                ChatSetting.Set(toggle.IsOn);
        };
        refresh.Add(() =>
        {
            if (toggle.IsOn != ChatSetting.Hidden)
                toggle.IsOn = ChatSetting.Hidden;
        });
        return CardFrame(T.RoomSettingsHideChat, T.RoomSettingsHideChatLine, toggle);
    }


    /// <summary>
    /// Your name in rooms: a text box on the card, the device's kind as its placeholder. It saves
    /// on Enter and when focus leaves; while it is focused and empty, the card says what others
    /// see instead. The engine's word on the name fills it again unless someone is typing.
    /// </summary>
    Kaeri.Windows.Player.RoomNameBox? roomNameBox;

    SettingsCard RoomNameCard()
    {
        var box = roomNameBox = new Kaeri.Windows.Player.RoomNameBox(240, RoomWords.NameTitle);
        var card = CardFrame(RoomWords.NameTitle, RoomWords.NameLine, box);
        var focused = false;
        void Describe() => card.Description = focused && RoomNaming.EmptyLine(box.Text, ctx.Known.RoomName) is { } empty
            ? $"{RoomWords.NameLine} {empty}" : RoomWords.NameLine;
        void Save()
        {
            if (ctx.Known.RoomName is not null)
                RoomNameUi.Save(ctx, box.Text);
        }
        box.Show(ctx.Known.RoomName);
        box.Changed += Describe;
        box.Box.GotFocus += (_, _) =>
        {
            focused = true;
            Describe();
        };
        box.Box.LostFocus += (_, _) =>
        {
            focused = false;
            Describe();
            Save();
            box.Show(ctx.Known.RoomName);
        };
        box.Entered += Save;
        refresh.Add(() => box.Show(ctx.Known.RoomName, keepTyping: focused));
        ctx.Send(RoomNaming.Load());
        return card;
    }

    /// <summary>
    /// Playback › Watch together: Hide chat in rooms, and the relays new rooms start on, with
    /// Edit. The relays are the engine's; this device keeps Hide chat itself.
    /// </summary>
    void AddWatchTogether()
    {
        var heading = Heading(T.RoomSettingsGroup);
        watchTogetherCard = heading;
        Cards.Children.Add(heading);
        Cards.Children.Add(Note(T.RoomSettingsGroupLine));
        Cards.Children.Add(RoomNameCard());
        Cards.Children.Add(HideChatCard());
        var count = new TextBlock { TextWrapping = TextWrapping.WrapWholeWords };
        void Count()
        {
            var relays = ctx.Known.RoomRelays;
            var chosen = relays?.Chosen is { Length: > 0 } c ? c : relays?.Defaults ?? [];
            count.Text = relays is null ? "" : T.RoomSettingsRelaysCount(chosen.Length);
        }
        Count();
        refresh.Add(Count);
        var edit = new Button { Content = T.RoomSettingsRelaysEdit };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(edit, T.RoomEditRelays);
        edit.Click += async (_, _) =>
        {
            if (ctx.Known.RoomRelays is { } relays && XamlRoot is { } root
                && await Kaeri.Windows.Player.RoomPopups.EditDefaultRelays(root, relays) is { } chosen)
                ctx.Send(new Command.Room(new RoomCommand.SetRelays(chosen)));
        };
        var card = CardFrame(T.RoomRelays, null, edit);
        card.Description = count;
        Cards.Children.Add(card);
        ctx.Send(new Command.Room(new RoomCommand.LoadRelays()));
    }
    /// <summary>A card's description with the reason a feature is paused under it, in the text colour.</summary>
    static StackPanel PausedLine(string detail, string reason)
    {
        var lines = new StackPanel { Spacing = 2 };
        lines.Children.Add(new TextBlock { Text = detail, TextWrapping = TextWrapping.WrapWholeWords });
        var why = new TextBlock
        {
            Text = reason, TextWrapping = TextWrapping.WrapWholeWords, Name = "PausedLine",
            Foreground = (Brush)Application.Current.Resources["TextFillColorPrimaryBrush"],
        };
        lines.Children.Add(why);
        return lines;
    }

    /// <summary>A row as Windows 11 Settings draws one: the Toolkit's SettingsCard.</summary>
    static SettingsCard CardFrame(string title, string? description, FrameworkElement? control, string? glyph = null)
    {
        var card = new SettingsCard { Header = title, Description = description, Content = control };
        if (glyph is not null)
            card.HeaderIcon = new FontIcon { Glyph = glyph };
        return card;
    }

    /// <summary>
    /// What closing the window does while episodes download: ask, keep going, or stop. The close
    /// dialog's "Don't ask again" sets it too, so the box reads it again whenever the pane is shown.
    /// </summary>
    SettingsCard WhenClosingCard()
    {
        var choices = new[] { (CloseChoice.Ask, T.DownloadsBackgroundAsk), (CloseChoice.KeepGoing, T.DownloadsBackgroundKeep), (CloseChoice.Stop, T.DownloadsBackgroundStop) };
        var box = new ComboBox { MinWidth = 200, ItemsSource = choices.Select(c => c.Item2).ToList() };
        int Kept() => Array.FindIndex(choices, c => c.Item1 == ctx.Window.WhenClosing);
        box.SelectedIndex = Kept();
        refresh.Add(() =>
        {
            if (box.SelectedIndex != Kept())
                box.SelectedIndex = Kept();
        });
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, T.DownloadsBackgroundTitle);
        box.SelectionChanged += (_, _) =>
        {
            if (!quiet && box.SelectedIndex >= 0)
                ctx.Window.WhenClosing = choices[box.SelectedIndex].Item1;
        };
        return CardFrame(T.DownloadsBackgroundTitle, T.SettingsClosingDetail, box);
    }

    /// <summary>
    /// The app's own language: the system's by default, or one this build ships, a draft one
    /// labelled. Kept in the app's language override and read at start, so a change says that a
    /// restart applies it.
    /// </summary>
    SettingsCard LanguageCard()
    {
        static string Name((string Tag, string Name, string? Flag, bool Draft) l) => l.Draft ? $"{l.Name} · {T.LanguageDraftLabel}" : l.Name;
        var languages = T.Languages.ToList();
#if KAERI_TESTING
        languages.Add(("qps-ploc", "Pseudo", null, true));
#endif
        var box = new ComboBox { MinWidth = 200 };
        box.Items.Add(new ComboBoxItem { Content = T.LanguageFollowSystem });
        foreach (var l in languages)
            box.Items.Add(FlaggedItem(Name(l), l.Flag));
        var at = languages.FindIndex(l => l.Tag == StringResources.Chosen);
        box.SelectedIndex = at + 1;
        AutomationProperties.SetName(box, T.SettingsLanguageApp);
        string? Description()
        {
            var parts = new List<string>();
            if (languages.FirstOrDefault(l => l.Tag == StringResources.Chosen) is { Draft: true })
                parts.Add(T.LanguageDraftNote);
            if (StringResources.Chosen != StringResources.AtStart)
                parts.Add(T.LanguageRestartNote);
            return parts.Count == 0 ? null : string.Join(" ", parts);
        }
        // Restart beside the picker once another language is chosen, as the Mac has it.
        var restart = new Button { Content = T.SettingsLanguageRestart };
        restart.Click += (_, _) => Relaunch.Now("a new app language");
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        row.Children.Add(restart);
        row.Children.Add(box);
        void ShowRestart() => restart.Visibility = StringResources.Chosen != StringResources.AtStart ? Visibility.Visible : Visibility.Collapsed;
        ShowRestart();
        var card = CardFrame(T.SettingsLanguageApp, Description(), row, "\uF2B7");
        box.SelectionChanged += (_, _) =>
        {
            if (quiet || box.SelectedIndex < 0)
                return;
            StringResources.Choose(box.SelectedIndex == 0 ? null : languages[box.SelectedIndex - 1].Tag);
            card.Description = Description();
            ShowRestart();
        };
        return card;
    }

    /// <summary>
    /// A language's row in the picker: its flag, 20 by 15 with corners 2 and a hairline edge in the
    /// faint rule, then its name. The flag is decoration, hidden from Narrator; the item's name is
    /// the language's.
    /// </summary>
    static ComboBoxItem FlaggedItem(string name, string? flag)
    {
        var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        if (flag is not null)
        {
            var image = new Image
            {
                Width = 20,
                Height = 15,
                Stretch = Stretch.Fill,
                Source = new BitmapImage(new Uri($"ms-appx:///Assets/Flags/{flag}.png")),
            };
            AutomationProperties.SetAccessibilityView(image, AccessibilityView.Raw);
            line.Children.Add(new Border
            {
                Width = 20,
                Height = 15,
                CornerRadius = new CornerRadius(2),
                BorderThickness = new Thickness(0.5),
                BorderBrush = (Brush)Application.Current.Resources["FaintRuleBrush"],
                Child = image,
                VerticalAlignment = VerticalAlignment.Center,
            });
        }
        line.Children.Add(new TextBlock { Text = name, VerticalAlignment = VerticalAlignment.Center });
        var item = new ComboBoxItem { Content = line };
        AutomationProperties.SetName(item, name);
        return item;
    }

    static TextBlock Note(string text)
    {
        var note = Ui.Text(text, "HazeCaptionStyle");
        note.Margin = new Thickness(0, -2, 0, 6);
        return note;
    }

    /// <summary>
    /// Torrents: the switch, saying where traffic goes, the optional proxy switch, and with a
    /// proxy set its check. The Mac's Sources pane and Linux's torrents group.
    /// </summary>
    void ShowTorrents()
    {
        if (ctx.Known.Setting(K.Torrents) is not { } row || ctx.Known.Settings is not { } settings)
            return;
        var view = settings.Torrent;
        Cards.Children.Add(Heading(T.TorrentsTitle));
        // Its line says where traffic goes (Describe), kept up to date with the switch.
        Cards.Children.Add(Card(row));

        // Route torrent traffic through a proxy: always there. On opens the form, and goes back
        // off unless a proxy passes its check and is saved; off removes the proxy at once.
        var route = new ToggleSwitch { IsOn = view.Proxy is not null, OnContent = "", OffContent = "", MinWidth = 0 };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(route, T.TorrentsProxyRoute);
        route.Toggled += async (_, _) =>
        {
            if (quiet)
                return;
            if (!route.IsOn)
            {
                ctx.Send(Torrents.SetProxy(null));
                return;
            }
            if (await TorrentDialog.Ask(ctx, XamlRoot, TorrentDialog.Purpose.Route))
            {
                ProxySaved();
                return;
            }
            quiet = true;
            route.IsOn = false;
            quiet = false;
        };
        var protectRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        savedMark = null;
        if (view.Proxy is not null)
        {
            // Proxy saved, in the row and faded in place: its room is kept, so nothing moves.
            savedMark = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 8, 0), Opacity = 0 };
            savedMark.Children.Add(Ui.Dot(Colours.Water));
            savedMark.Children.Add(new TextBlock { Text = TorrentWords.ProxySaved, VerticalAlignment = VerticalAlignment.Center });
            Motion.QuickOpacity(savedMark);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetAccessibilityView(savedMark, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
            protectRow.Children.Add(savedMark);
            // Edit proxy… once a proxy is saved: its form, filled in but for the password,
            // saved only once the new details pass the check.
            var edit = new Button { Content = T.SettingsEditProxy, VerticalAlignment = VerticalAlignment.Center };
            edit.Click += async (_, _) =>
            {
                if (await TorrentDialog.Ask(ctx, XamlRoot, TorrentDialog.Purpose.EditProxy))
                    ProxySaved();
            };
            protectRow.Children.Add(edit);
        }
        protectRow.Children.Add(route);
        protectCard = CardFrame(T.TorrentsProxyRoute, T.TorrentsProxyRouteDetail, protectRow);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetLiveSetting(protectCard, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        Cards.Children.Add(protectCard);
        ShowSaved();

        // The proxy check: how it went, with Check now. Only while a proxy is set and has said so.
        if (view.Proxy is not null)
        {
            guardCard = CardFrame(T.TorrentsLastCheck, null, null);
            Cards.Children.Add(guardCard);
            ShowProxyCheck();
            guardClock.Start();
            // UDP trackers bypass the proxy, so through one they are skipped unless this lets them through.
            if (ctx.Known.Setting(K.UdpTrackersWithProxy) is { } udp)
                Cards.Children.Add(Card(udp));
        }

        // Whether a cast plays torrents, which this PC then serves to the TV: only while torrents
        // are on, as the engine's row says and the Mac and Linux show it.
        if (SettingsCatalog.IsOn(row) && ctx.Known.Setting(K.TorrentsWhileCasting) is { } casting)
            Cards.Children.Add(Card(casting));
    }

    /// <summary>
    /// A proxy saved once its check passed: said beside the proxy switch for a few seconds, and kept
    /// through the redraw the saved settings bring.
    /// </summary>
    bool ProxySaved()
    {
        savedUntil = DateTimeOffset.UtcNow.AddSeconds(8);
        savedClock.Stop();
        savedClock.Start();
        ShowSaved();
        AnnounceSaved();
        return true;
    }

    /// <summary>Narrator says it on the card the saved settings' redraw leaves, once it has.</summary>
    async void AnnounceSaved()
    {
        await Task.Delay(700);
        if (protectCard is { } card && savedUntil is not null)
            Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer.CreatePeerForElement(card)
                ?.RaiseAutomationEvent(Microsoft.UI.Xaml.Automation.Peers.AutomationEvents.LiveRegionChanged);
    }

    /// <summary>The proxy switch's Proxy saved: shown while it stands, faded out otherwise, in the same place.</summary>
    void ShowSaved()
    {
        if (protectCard is null)
            return;
        var showing = savedUntil is { } until && DateTimeOffset.UtcNow < until;
        if (!showing)
            savedUntil = null;
        if (savedMark is not null)
            savedMark.Opacity = showing ? 1 : 0;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(protectCard, showing ? T.SettingsCardState(T.TorrentsProxyRoute, TorrentWords.ProxySaved) : T.TorrentsProxyRoute);
    }

    // The Chromecast switch under Play on TV, for the testing build to scroll to.
    FrameworkElement? castCard;
    FrameworkElement? findCard;
    FrameworkElement? watchTogetherCard;

#if KAERI_TESTING
    bool demoed;

    /// <summary>
    /// A torrent state to bring up on Sources for a screenshot, on the testing build:
    /// <c>--show=torrent</c> (the proxy form), <c>torrent-proxy</c> (it with a proxy typed),
    /// <c>torrents-on</c> (torrents on and a saved proxy), <c>torrents-checking</c> and
    /// <c>torrents-failed</c> (Proxy check while it checks, and failed with Check now),
    /// <c>torrent-edit</c> (Edit proxy filled in), <c>torrent-edit-checking</c> and
    /// <c>torrent-edit-failed</c> (a new proxy's check under way, and failed with nothing
    /// saved), and <c>torrent-edit-saved</c> (passed, and Proxy saved beside the switch).
    /// </summary>
    async void Demo()
    {
        // --show=settings-cast-tvs: Integrations scrolled to Play on TV and its Chromecast switch.
        if (!demoed && pane.Name == "integrations" && ctx.Options.Show == "settings-cast-tvs" && castCard is { } cast)
        {
            demoed = true;
            await Task.Delay(800);
            cast.StartBringIntoView(new BringIntoViewOptions { VerticalAlignmentRatio = 0.6, AnimationDesired = false });
            return;
        }
        // --show=room-settings(-relays): Playback scrolled to Watch together, and its relays editor open.
        if (!demoed && pane.Name == "playback" && ctx.Options.Show?.StartsWith("room-settings", StringComparison.Ordinal) == true && watchTogetherCard is { } together)
        {
            demoed = true;
            await Task.Delay(800);
            together.StartBringIntoView(new BringIntoViewOptions { VerticalAlignmentRatio = 0.4, AnimationDesired = false });
            if (ctx.Options.Show == "room-settings-relays")
            {
                for (var i = 0; i < 30 && ctx.Known.RoomRelays is null; i++)
                    await Task.Delay(100);
                if (ctx.Known.RoomRelays is { } relays && XamlRoot is { } root)
                    _ = Kaeri.Windows.Player.RoomPopups.EditDefaultRelays(root, relays);
            }
            if (ctx.Options.Show is not ("room-settings" or "room-settings-name" or "room-settings-name-empty"))
                return;
            // The pane can rebuild its cards as the engine's settings and the name come in: once
            // they settle, scroll again to the cards as they are then.
            await Task.Delay(2500);
            if (watchTogetherCard is { } settled)
                settled.StartBringIntoView(new BringIntoViewOptions { VerticalAlignmentRatio = 0.4, AnimationDesired = false });
            // room-settings-name(-empty): the name field focused, holding Ada or nothing.
            if (ctx.Options.Show is "room-settings-name" or "room-settings-name-empty" && roomNameBox is { } name)
            {
                name.Box.Focus(FocusState.Programmatic);
                name.Box.Text = ctx.Options.Show == "room-settings-name" ? "Ada" : "";
                name.Box.SelectionStart = name.Text.Length;
            }
            return;
        }
        // --show=found-set-*: Playback scrolled to Find skip times, for a screenshot.
        if (!demoed && pane.Name == "playback" && ctx.Options.Show?.StartsWith("found-set-", StringComparison.Ordinal) == true && findCard is { } find)
        {
            demoed = true;
            await Task.Delay(800);
            find.StartBringIntoView(new BringIntoViewOptions { VerticalAlignmentRatio = 0.5, AnimationDesired = false });
            return;
        }
        if (demoed || pane.Name != "sources" || ctx.Options.Show is not { } show || !show.StartsWith("torrent", StringComparison.Ordinal))
            return;
        demoed = true;
        await Task.Delay(800);
        var draft = TorrentDraft.From(ctx.Known.Settings);
        switch (show)
        {
            case "torrent":
                await TorrentDialog.Ask(ctx, XamlRoot, TorrentDialog.Purpose.Route, from: draft);
                break;
            case "torrent-proxy":
                await TorrentDialog.Ask(ctx, XamlRoot, TorrentDialog.Purpose.Route,
                    from: draft with { Host = "proxy.example", Port = "1080", User = "kai" });
                break;
            case "torrents-on" or "torrents-checking" or "torrents-failed"
                or "torrent-edit" or "torrent-edit-checking" or "torrent-edit-failed" or "torrent-edit-saved":
            {
                // Torrents on, through a saved proxy.
                var saved = draft with { Host = "proxy.example", Port = "1080", User = "kai" };
                ctx.Send(new Command.SetSetting(K.Torrents, new SettingValue.Bool(true)));
                ctx.Send(Torrents.SetProxy(saved.Proxy));
                await Task.Delay(2500);
                switch (show)
                {
                    case "torrent-edit":
                        await TorrentDialog.Ask(ctx, XamlRoot, TorrentDialog.Purpose.EditProxy);
                        break;
                    case "torrent-edit-checking" or "torrent-edit-failed" or "torrent-edit-saved":
                    {
                        // New details typed, then Save: held, answered as failed, or the fixture's pass.
                        var typed = TorrentDraft.From(ctx.Known.Settings) with { Host = "relay.example", Port = "1081" };
                        if (await TorrentDialog.Ask(ctx, XamlRoot, TorrentDialog.Purpose.EditProxy, from: typed, shown: d => d.PressSave()))
                            ProxySaved();
                        break;
                    }
                    case "torrents-checking" or "torrents-failed":
                    {
                        // The check's word as the engine would say it, after the fixture's own pass.
                        await Task.Delay(1500);
                        Event said = new Event.TorrentProxy(show == "torrents-checking" ? ProxyStatus.Checking : ProxyStatus.Failed);
                        ctx.Known.Take(said);
                        ctx.Heard([said]);
                        break;
                    }
                }
                break;
            }
        }
    }
#endif

    bool Sent(Command command)
    {
        ctx.Send(command);
        return true;
    }

    /// <summary>
    /// The Proxy check card as the engine last said: the line under it, a dot and its word, and
    /// Check now. Water for passed, vermilion for failed, haze otherwise. The card is hidden
    /// until the engine has said something other than direct.
    /// </summary>
    void ShowProxyCheck()
    {
        if (guardCard is null)
            return;
        var check = ctx.Known.ProxyCheck;
        guardCard.Visibility = check is null or { Status: ProxyStatus.Direct } ? Visibility.Collapsed : Visibility.Visible;
        var ago = check is { } c ? (long)(DateTimeOffset.UtcNow - c.At).TotalSeconds : (long?)null;
        var (note, word, isFailed) = TorrentWords.Check(check?.Status, ago);
        guardCard.Description = note;
        var verdict = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, VerticalAlignment = VerticalAlignment.Center };
        var colour = isFailed ? Ui.Vermilion : check?.Status == ProxyStatus.Passed ? Colours.Water : Colours.Haze;
        verdict.Children.Add(Ui.Dot(colour));
        verdict.Children.Add(new TextBlock { Text = word, VerticalAlignment = VerticalAlignment.Center });
        var again = new Button { Content = T.TorrentsCheckNow, Margin = new Thickness(8, 0, 0, 0), IsEnabled = check?.Status != ProxyStatus.Checking };
        again.Click += (_, _) => ctx.Send(Torrents.CheckNow());
        verdict.Children.Add(again);
        guardCard.Content = verdict;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(guardCard, T.SettingsCardCheck(T.TorrentsLastCheck, word, note ?? ""));
    }

    /// <summary>Why finding skip times is paused, by Windows' name for power saving, or null while it runs. Unavailable says it can't run in this build.</summary>
    internal static string? FindSkipsPause(SkipFindPause? paused) => paused switch
    {
        SkipFindPause.LowPower => T.PlayerSkipPausedEnergySaver,
        SkipFindPause.Storage => T.PlayerSkipPausedStorage,
        SkipFindPause.Unavailable => T.PlayerSkipUnavailable,
        _ => null,
    };

    /// <summary>
    /// A row's card. The control is made once; the engine's later values reach it in place, under
    /// <c>quiet</c> so they are not sent back, and a box being typed in keeps what is in it.
    /// </summary>
    FrameworkElement Card(SettingRow row)
    {
        var key = row.Key;
        var title = Title(key);
        FrameworkElement control;
        Action<SettingRow> take;
        switch (SettingsCatalog.ControlFor(row))
        {
            case SettingControl.Switch:
            {
                var toggle = new ToggleSwitch { IsOn = SettingsCatalog.IsOn(row), OnContent = "", OffContent = "", MinWidth = 0 };
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle, title);
                toggle.Toggled += (_, _) =>
                {
                    if (quiet)
                        return;
                    ctx.Send(new Command.SetSetting(key, new SettingValue.Bool(toggle.IsOn)));
                };
                take = now =>
                {
                    if (toggle.IsOn != SettingsCatalog.IsOn(now))
                        toggle.IsOn = SettingsCatalog.IsOn(now);
                };
                control = toggle;
                break;
            }
            case SettingControl.Choice:
            {
                var options = SettingsCatalog.Options(key);
                var box = new ComboBox { MinWidth = 200, ItemsSource = options.Select(o => o.Shown).ToList() };
                int At(SettingRow r) => SettingsCatalog.Current(r) is { } current ? options.ToList().IndexOf(current) : -1;
                var at = At(row);
                if (at < 0)
                    box.PlaceholderText = SettingsCatalog.Shown(key, row.Value);
                else
                    box.SelectedIndex = at;
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, title);
                box.SelectionChanged += (_, _) =>
                {
                    if (!quiet && box.SelectedIndex >= 0 && box.SelectedIndex != at)
                        ctx.Send(new Command.SetSetting(key, options[box.SelectedIndex].Value));
                };
                take = now =>
                {
                    // An open list is the person's: the value waits until it closes.
                    if (box.IsDropDownOpen)
                        return;
                    at = At(now);
                    if (at < 0)
                    {
                        box.PlaceholderText = SettingsCatalog.Shown(key, now.Value);
                        if (box.SelectedIndex != -1)
                            box.SelectedIndex = -1;
                    }
                    else if (box.SelectedIndex != at)
                        box.SelectedIndex = at;
                };
                control = box;
                break;
            }
            case SettingControl.Text when key == K.DownloadDir:
                control = FolderControl(row, out take);
                break;
            case SettingControl.Text:
            {
                // mpv's options are one to a line: a box that takes several, where Enter starts the
                // next line and leaving the box saves them. The box breaks its lines at \r, where
                // the engine's text breaks at \n. It takes several lines before its text is set, or
                // it keeps only the first.
                var lines = key == K.MpvOptions;
                var text = SettingsCatalog.TypedText(row) ?? "";
                string Shown(string engine) => lines ? engine.Replace('\n', '\r') : engine;
                var box = new TextBox { MinWidth = lines ? 320 : 220, PlaceholderText = T.SettingsNotSet };
                if (lines)
                {
                    box.AcceptsReturn = true;
                    box.TextWrapping = TextWrapping.Wrap;
                    box.MinHeight = 96;
                }
                box.Text = Shown(text);
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, title);
                string Typed() => box.Text.Replace("\r\n", "\n").Replace('\r', '\n').Trim();
                void Commit()
                {
                    if (!quiet && Typed() != text.Trim())
                    {
                        // The options go as a list, one to a line, as the config file keeps them.
                        SettingValue value = lines
                            ? new SettingValue.Strings([.. Typed().Split('\n').Select(l => l.Trim()).Where(l => l.Length > 0)])
                            : new SettingValue.Str(Typed());
                        ctx.Send(new Command.SetSetting(key, value));
                    }
                }
                box.LostFocus += (_, _) => Commit();
                box.KeyDown += (_, e) =>
                {
                    if (e.Key == global::Windows.System.VirtualKey.Enter && !lines)
                        Commit();
                };
                take = now =>
                {
                    text = SettingsCatalog.TypedText(now) ?? "";
                    // What is being typed is never replaced.
                    if (box.FocusState == FocusState.Unfocused && Typed() != text.Trim())
                        box.Text = Shown(text);
                };
                control = box;
                break;
            }
            default:
            {
                var shown = new TextBlock { Text = SettingsCatalog.Shown(key, row.Value), Style = Res<Style>("HazeBodyStyle") };
                take = now => shown.Text = SettingsCatalog.Shown(key, now.Value);
                control = shown;
                break;
            }
        }
        var card = CardFrame(title, null, control);
        string? described = null;
        void Apply(SettingRow now)
        {
            take(now);
            var description = Describe(now);
            // Paused by a power saving mode or low storage: the reason joins the line, in the text colour.
            var why = key == K.FindSkipTimes && ctx.Known.SkipFindPaused is SkipFindPause.LowPower or SkipFindPause.Storage
                ? FindSkipsPause(ctx.Known.SkipFindPaused) : null;
            var said = $"{description}\u0001{why}";
            if (said != described)
            {
                described = said;
                if (why is not null)
                    card.Description = PausedLine(description ?? "", why);
                else if (description is not null)
                    card.Description = description;
                else
                    card.ClearValue(SettingsCard.DescriptionProperty);
            }
            // A row whose switch is off waits, greyed, as Windows Settings shows a dependent row.
            var needs = SettingsCatalog.Needs(key);
            card.IsEnabled = needs.All(k => SettingsCatalog.IsOn(ctx.Known.Setting(k)));
            // Greyed under Auto-play next, the row says what it waits on: its control is the focus stop.
            if (needs.Contains(K.AutoNext))
                AutomationProperties.SetHelpText(control, card.IsEnabled ? "" : T.SettingsPreloadA11yDimmed);
        }
        Apply(row);
        refresh.Add(() =>
        {
            if (ctx.Known.Setting(key) is { } now)
                Apply(now);
        });
        return card;
    }

    /// <summary>
    /// The download folder, as the Mac's folder menu has it: the path, Browse… for the system's
    /// folder picker, and Open folder in File Explorer. The path changes in place.
    /// </summary>
    FrameworkElement FolderControl(SettingRow row, out Action<SettingRow> take)
    {
        static string Path(SettingRow r) => SettingsCatalog.TypedText(r) is { Length: > 0 } typed ? typed : SettingsCatalog.Shown(r.Key, r.Value);
        var path = new TextBlock
        {
            Text = Path(row),
            Style = Res<Style>("HazeBodyStyle"),
            TextTrimming = TextTrimming.CharacterEllipsis,
            MaxWidth = 260,
            VerticalAlignment = VerticalAlignment.Center,
        };
        ToolTipService.SetToolTip(path, path.Text);
        var browse = new Button { Content = T.SettingsFolderBrowse };
        AutomationProperties.SetName(browse, $"{T.SettingsFolderBrowse} {T.DownloadsFolder}");
        browse.Click += async (_, _) =>
        {
            if (await ctx.Window.PickFolder() is { Length: > 0 } picked && picked != path.Text)
                ctx.Send(new Command.SetSetting(K.DownloadDir, new SettingValue.Str(picked)));
        };
        // Only a folder that is there opens; the engine's own place has words, not a path.
        var open = new Button { Content = T.DownloadsOpenFolder, IsEnabled = Directory.Exists(path.Text) };
        open.Click += async (_, _) =>
        {
            try
            {
                if (Directory.Exists(path.Text))
                    await global::Windows.System.Launcher.LaunchFolderPathAsync(path.Text);
            }
            catch (Exception)
            {
                // A folder that cannot be shown: nothing to open.
            }
        };
        var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        line.Children.Add(path);
        line.Children.Add(browse);
        line.Children.Add(open);
        take = now =>
        {
            var shown = Path(now);
            if (path.Text != shown)
            {
                path.Text = shown;
                ToolTipService.SetToolTip(path, shown);
                open.IsEnabled = Directory.Exists(shown);
            }
        };
        return line;
    }

    /// <summary>A row's line under its title: the catalogue's for the rows that have one, or how many shows set it their own way.</summary>
    string? Describe(SettingRow row)
    {
        var overridden = ctx.Known.Settings?.Overridden?.FirstOrDefault(o => o.Key == row.Key);
        string? description = overridden is { Shows: > 0 } o ? T.SettingsOverridden((long)o.Shows) : null;
        if (row.Key == K.Trailers)
            description = T.SettingsNoteTrailersWindows;
        if (row.Key == K.PresenceRich)
            description = T.SettingsPresenceRichDetail(KaeriFfiMethods.TrackerName("anilist"));
        if (row.Key == K.UpdateBeta)
            description = T.UpdatesBetaDetail;
        if (row.Key == K.FindSkipTimes)
            description = ctx.Known.SkipFindPaused == SkipFindPause.Unavailable ? T.PlayerSkipUnavailable : T.SettingsFindSkipsDetail;
        if (row.Key == K.AskWasOpening)
            description = T.SettingsAskWasOpeningDetail;
        if (row.Key == K.ShareSkipTimes)
            description = T.SettingsShareSkipsDetail;
        if (row.Key == K.CastTvs)
            description = T.SettingsNoteCastTvsPc;
        // What warms during the ending, and with torrent playback on, that torrents do the same.
        if (row.Key == K.PreloadMetered)
            description = SettingsCatalog.PreloadLine(SettingsCatalog.IsOn(ctx.Known.Setting(K.Torrents)));
        if (row.Key == K.TorrentsWhileCasting)
            description = T.SettingsNoteTorrentsWhileCastingPc;
        if (row.Key == K.UdpTrackersWithProxy)
            description = T.TorrentsProxyUdpTrackersDetail;
        // Torrents: where traffic goes while they are on.
        if (row.Key == K.Torrents && ctx.Known.Settings is { } settings)
            description = SettingsCatalog.IsOn(row) ? TorrentWords.OnNote(settings.Torrent) : TorrentWords.OffNote;
        return description ?? ReadingDetail(row) ?? Detail(row.Key);
    }

    /// <summary>The line under a row, where the Mac has one, unless the row says something of its own.</summary>
    static string? Detail(K key) => key switch
    {
        K.AdultTitles => T.SettingsAdultDetail(KaeriFfiMethods.TrackerName("anilist")),
        K.HoverCards => T.SettingsHoverCardsNote,
        K.Translation => T.SettingsAudioDetail,
        K.CommitThreshold => T.SettingsCountsWatchedDetail,
        K.SkipButton => T.SettingsSkipButtonDetail,
        K.SpoilerProtection => T.SettingsSpoilerDetail,
        K.ShowFollowing => T.SettingsAnilistFollowingFooter,
        K.DownloadQuality => T.SettingsQualityDetailWindows,
        K.MergeSubtitles => T.SettingsMergeSubtitlesDetailWindows,
        K.KeepNextEpisodes => T.SettingsKeepNextDetail,
        K.KeepSeeding => T.SettingsKeepSeedingDetailWindows,
        K.EpisodeNotifications => T.SettingsNewEpisodesDetail,
        K.EpisodeDiscussions => T.SettingsDiscussionsNoteWindows,
        K.CommentImages => T.SettingsCommentImagesNoteWindows,
        _ => null,
    };

    void ShowAccounts()
    {
        Cards.Children.Add(PrivateCard());
        // What private mode leaves alone, then its shortcut, under the card as the board has it.
        var under = Ui.Text(Privately.Under, "HazeCaptionStyle");
        under.Margin = new Thickness(2, 8, 0, 0);
        Cards.Children.Add(under);
        Cards.Children.Add(Heading(T.SettingsTrackers));
        // Each card keeps itself current: sync, an expired sign-in, and one under way.
        // MangaUpdates tracks reading only, so it is here while reading is on, as onboarding says.
        string[] trackers = ctx.Known.Medium.Reads ? ["anilist", "mal", "kitsu", "simkl", "trakt", "mangaupdates"] : ["anilist", "mal", "kitsu", "simkl", "trakt"];
        foreach (var tracker in trackers)
        {
            Cards.Children.Add(AccountCard.For(ctx, tracker));
            // What the last pull found different from AniList, under its card, with Review.
            if (tracker == "anilist")
            {
                if (ctx.Known.Setting(K.ShowFollowing) is { } following)
                    Cards.Children.Add(FollowingCard(following));
                var review = new Button { Content = T.SettingsDifferencesReview };
                review.Click += async (_, _) =>
                {
                    if (XamlRoot is { } root)
                        await Sync.ConflictsDialog.Show(ctx, root);
                    ShowConflicts();
                };
                conflictsCard = CardFrame("", null, review, "");
                Cards.Children.Add(conflictsCard);
                ShowConflicts();
            }
        }
        var sync = new Button { Content = T.AccountsSyncNow };
        sync.Click += (_, _) => ctx.Send(new Command.SyncNow());
        Cards.Children.Add(Heading(T.SettingsSync));
        Cards.Children.Add(CardFrame(T.AccountsSyncAll, T.SettingsSyncDetail, sync));
    }

    ToggleSwitch? privateToggle;

    /// <summary>
    /// Private mode, first in Accounts: the engine's state as it last said it, never saved, so
    /// every launch shows it off. The switch is silk, since private is a state and not an accent.
    /// </summary>
    SettingsCard PrivateCard()
    {
        var toggle = PrivateUi.Silk(new ToggleSwitch { IsOn = ctx.Known.Private.On, OnContent = "", OffContent = "", MinWidth = 0 });
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(toggle, T.PrivateMode);
        // A redraw from the engine's word sets what it already is, so only a hand on the switch asks.
        toggle.Toggled += (_, _) =>
        {
            if (toggle.IsOn != ctx.Known.Private.On)
                ctx.Window.SetPrivate(toggle.IsOn);
        };
        privateToggle = toggle;
        var card = CardFrame(T.PrivateMode, T.PrivateModeDetail, toggle);
        card.HeaderIcon = new FontIcon { Glyph = PrivateUi.Glyph, FontSize = 20 };
        return card;
    }

    /// <summary>
    /// Show people you follow, with its footer, under AniList's card: this device's switch, shown
    /// only while AniList is signed in, as the AniList card says.
    /// </summary>
    FrameworkElement FollowingCard(SettingRow row)
    {
        var card = Card(row);
        void Signed()
        {
            var shown = Following.SignedIn(ctx.Known) ? Visibility.Visible : Visibility.Collapsed;
            if (card.Visibility != shown)
                card.Visibility = shown;
        }
        void Heard(IReadOnlyList<Event> batch)
        {
            if (batch.Any(e => e is Event.Sync))
                Signed();
        }
        Signed();
        refresh.Add(Signed);
        card.Loaded += (_, _) =>
        {
            ctx.Batch -= Heard;
            ctx.Batch += Heard;
            Signed();
        };
        card.Unloaded += (_, _) => ctx.Batch -= Heard;
        return card;
    }

    /// <summary>A setting found by Search settings: its row's name and the pane it is on.</summary>
    sealed record Hit(string Name, Pane Pane)
    {
        public override string ToString() => $"{Name} · {Pane.Title}";
    }

    /// <summary>Every row Search settings finds, by the name it shows: the engine's rows and the app's own.</summary>
    IEnumerable<Hit> Index()
    {
        foreach (var p in PaneList)
        {
            yield return new Hit(p.Title, p);
            foreach (var (group, keys) in p.Groups)
            {
                yield return new Hit(GroupHeading(group), p);
                foreach (var key in keys.Where(k => ctx.Known.Setting(k) is not null))
                    yield return new Hit(Title(key), p);
            }
            string[] own = p.Name switch
            {
                "general" => [T.SettingsLanguageApp, T.SettingsHiddenTitles],
                "playback" => [T.SettingsClearSkips, T.RoomSettingsHideChat, T.RoomRelays, T.SettingsSmoothScrolling],
                "downloads" => [T.DownloadsBackgroundTitle],
                "sources" => [T.TorrentsProxyRoute],
                "accounts" => [T.PrivateMode, .. new[] { "anilist", "mal", "kitsu", "simkl", "trakt" }.Select(KaeriFfiMethods.TrackerName), T.AccountsSyncAll,
                    .. Following.SignedIn(ctx.Known) && ctx.Known.Setting(K.ShowFollowing) is not null ? [T.SettingsAnilistFollowing] : Array.Empty<string>()],
                "devices" => [T.DevicesName, T.CloudGroup, T.TvPlayOn],
                "integrations" => [T.SettingsDiscord],
                "about" => [T.AboutReportBug, T.SettingsGroupCrashes, T.SettingsCrashSave, T.UpdatesTitle],
                _ => [],
            };
            foreach (var name in own)
                yield return new Hit(name, p);
        }
    }

    /// <summary>Ctrl+F on Settings: the settings' own search.</summary>
    internal void FocusFind() => Find.Focus(FocusState.Keyboard);

    void OnFindChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput)
            return;
        var text = sender.Text.Trim();
        if (text.Length == 0)
        {
            sender.ItemsSource = null;
            return;
        }
        var hits = Index().Where(h => h.Name.Contains(text, StringComparison.CurrentCultureIgnoreCase))
            .DistinctBy(h => (h.Name, h.Pane.Name)).Take(8).ToList();
        sender.ItemsSource = hits.Count > 0 ? hits : new List<string> { T.SearchNothingFound(text) };
    }

    void OnFindSubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        var text = args.QueryText.Trim();
        var hit = args.ChosenSuggestion as Hit
            ?? (text.Length == 0 ? null : Index().FirstOrDefault(h => h.Name.Contains(text, StringComparison.CurrentCultureIgnoreCase)));
        if (hit is null)
            return;
        sender.Text = "";
        sender.ItemsSource = null;
        Go(hit);
    }

    /// <summary>Opens the hit's pane and brings its row into view with the focus on it.</summary>
    void Go(Hit hit)
    {
        ShowPane(hit.Pane.Name);
        DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () =>
        {
            if (Named(Cards, hit.Name) is not { } found)
                return;
            found.StartBringIntoView(new BringIntoViewOptions { VerticalAlignmentRatio = 0.3, AnimationDesired = Motion.Enabled });
            if ((found as Control)?.IsTabStop == true)
                ((Control)found).Focus(FocusState.Keyboard);
            else
                (FocusManager.FindFirstFocusableElement(found) as Control)?.Focus(FocusState.Keyboard);
        });
    }

    /// <summary>The card or heading that shows <paramref name="name"/>, searched through the pane.</summary>
    static FrameworkElement? Named(DependencyObject at, string name)
    {
        if (at is SettingsCard { Header: string header } card && header == name)
            return card;
        if (at is TextBlock { Text: var text } block && text == name)
            return block;
        if (at is Panel panel)
        {
            foreach (var child in panel.Children)
                if (Named(child, name) is { } found)
                    return found;
        }
        else if (at is Border { Child: { } inner })
            return Named(inner, name);
        return null;
    }

    SettingsCard? conflictsCard;

    /// <summary>The differences card, in place: its count, or hidden while there are none.</summary>
    void ShowConflicts()
    {
        if (conflictsCard is not { } card)
            return;
        var count = ctx.Known.Conflicts.Select(c => c.AnilistId).Distinct().Count();
        var shown = count > 0 ? Visibility.Visible : Visibility.Collapsed;
        if (card.Visibility != shown)
            card.Visibility = shown;
        var header = count > 0 ? T.SettingsDifferences(count, KaeriFfiMethods.TrackerName("anilist")) : "";
        if (card.Header as string != header)
            card.Header = header;
    }

    void ShowAbout()
    {
        var top = new Grid { ColumnSpacing = 24, Margin = new Thickness(0, 8, 0, 8) };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.Children.Add(new Nagare(6));
        var text = new StackPanel { Spacing = 6, VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(new TextBlock { Text = T.AppName, Style = Res<Style>("SubtitleTextBlockStyle") });
        text.Children.Add(new TextBlock { Text = T.AboutVersion(ctx.Updater.RunningBeta ? T.UpdatesVersionBeta(Updater.Current) : Updater.Current), Style = Res<Style>("HazeBodyStyle") });
        text.Children.Add(new TextBlock { Text = T.LegalHostsNoContent, Style = Res<Style>("HazeBodyStyle"), TextWrapping = TextWrapping.WrapWholeWords });
        text.Children.Add(new HyperlinkButton { Content = T.AboutLegalLink, NavigateUri = new Uri("https://kaeri.app/legal/"), Padding = new Thickness(0) });
        text.Children.Add(new UpdatePanel(ctx, ctx.Updater) { Margin = new Thickness(0, 6, 0, 0) });
        Grid.SetColumn(text, 1);
        top.Children.Add(text);
        Cards.Children.Add(top);
        // Beta updates, under the update panel: one switch in a settings card.
        if (ctx.Known.Setting(K.UpdateBeta) is { } beta)
            Cards.Children.Add(Card(beta));
        var report = new Button { Content = T.ActionReport };
        report.Click += (_, _) => ReportDialog.Show(ctx, XamlRoot);
        Cards.Children.Add(CardFrame(T.AboutReportBug, T.AboutReportBugDetail, report));
        ShowCrashes();
        Cards.Children.Add(Heading(T.SettingsNotices));
        // The typeface's and the library's names are their own, and stay as they are.
        foreach (var (name, line) in new[]
        {
            (T.AppName, T.AboutLicence),
            ("Zen Kaku Gothic New", T.AboutFontLicence),
            ("libmpv", T.SettingsLibmpvLicence),
            (T.SettingsArtwork, T.SettingsArtworkDetail),
        })
            Cards.Children.Add(CardFrame(name, line, null));
    }

    /// <summary>
    /// Settings, About, Crash reports. Saving is off until it is switched on; while it is, Ask
    /// after a crash and the saved reports show. Windows has no record of its own to offer from
    /// before, so there is no "kept by the system" list. The switch stays; what is under it is
    /// drawn again alone when saving or the saved reports change, so About itself never redraws.
    /// </summary>
    void ShowCrashes()
    {
        Cards.Children.Add(Heading(T.SettingsGroupCrashes));
        SettingsCard Switch(K key, string title, string detail, out ToggleSwitch toggle)
        {
            var made = toggle = new ToggleSwitch { IsOn = SettingsCatalog.IsOn(ctx.Known.Setting(key)), OnContent = "", OffContent = "", MinWidth = 0 };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(made, title);
            made.Toggled += (_, _) =>
            {
                if (!quiet)
                    ctx.Send(new Command.SetSetting(key, new SettingValue.Bool(made.IsOn)));
            };
            return CardFrame(title, detail, made);
        }
        Cards.Children.Add(Switch(K.SaveCrashReports, T.SettingsCrashSave, T.SettingsCrashSaveDetail, out var save));
        var group = new StackPanel { Spacing = 4 };
        Cards.Children.Add(group);
        Cards.Children.Add(Ui.Haze(T.SettingsCrashFootnote));
        ToggleSwitch? ask = null;
        string? drawn = null;
        void Fill()
        {
            var saving = SettingsCatalog.IsOn(ctx.Known.Setting(K.SaveCrashReports));
            var saved = KaeriFfiMethods.CrashList();
            var key = Drawn.Fingerprint((saving, saved.Select(c => c.Id).ToArray()));
            if (key == drawn)
                return;
            drawn = key;
            var focus = Ui.MarkFocus(group);
            group.Children.Clear();
            ask = null;
            if (saving)
                group.Children.Add(Switch(K.AskAfterCrash, T.SettingsCrashAsk, T.SettingsCrashAskDetail, out ask));
            if (saving || saved.Length > 0)
            {
                group.Children.Add(new TextBlock
                {
                    Text = $"{T.SettingsCrashSaved} · {saved.Length}",
                    Style = Res<Style>("BodyStrongTextBlockStyle"),
                    Margin = new Thickness(0, 8, 0, 0),
                });
                if (saved.Length == 0)
                    group.Children.Add(Ui.Haze(T.SettingsCrashNone));
                foreach (var crash in saved)
                {
                    var when = DateTimeOffset.FromUnixTimeMilliseconds(crash.AtMs).ToLocalTime().ToString("g", System.Globalization.CultureInfo.CurrentCulture);
                    var view = new Button { Content = T.SettingsCrashView };
                    view.Click += (_, _) => ViewCrash(crash);
                    var delete = new Button { Content = T.SettingsCrashDelete };
                    delete.Click += (_, _) =>
                    {
                        KaeriFfiMethods.CrashDelete(crash.Id);
                        Fill();
                    };
                    var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                    buttons.Children.Add(view);
                    buttons.Children.Add(delete);
                    group.Children.Add(CardFrame(T.ReportCrashItem(when, ReportDialog.Place(crash.Place)), null, buttons));
                }
                if (saved.Length > 0)
                {
                    var all = new Button { Content = T.SettingsCrashDeleteAll };
                    all.Click += (_, _) =>
                    {
                        KaeriFfiMethods.CrashDeleteAll();
                        Fill();
                    };
                    group.Children.Add(all);
                }
            }
            Ui.RestoreFocus(group, focus);
        }
        Fill();
        refresh.Add(() =>
        {
            var on = SettingsCatalog.IsOn(ctx.Known.Setting(K.SaveCrashReports));
            if (save.IsOn != on)
                save.IsOn = on;
            Fill();
            if (ask is { } asking && asking.IsOn != SettingsCatalog.IsOn(ctx.Known.Setting(K.AskAfterCrash)))
                asking.IsOn = SettingsCatalog.IsOn(ctx.Known.Setting(K.AskAfterCrash));
        });
    }

    async void ViewCrash(CrashSummary crash)
    {
        var text = KaeriFfiMethods.CrashText(crash.Id) ?? "";
        var box = new TextBox
        {
            Text = text,
            IsReadOnly = true,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.NoWrap,
            FontFamily = new FontFamily("Cascadia Mono"),
            FontSize = 12,
            MinWidth = 480,
            MaxHeight = 360,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box, T.SettingsCrashView);
        var dialog = new ContentDialog
        {
            XamlRoot = XamlRoot,
            Title = T.SettingsCrashView,
            Content = box,
            PrimaryButtonText = T.ReportCopy,
            CloseButtonText = T.ActionClose,
        };
        dialog.PrimaryButtonClick += (_, e) =>
        {
            e.Cancel = true;
            Ui.TryCopy(text);
        };
        await Dialogs.Show(dialog);
    }
}
