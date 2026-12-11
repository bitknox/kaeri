using System.Globalization;
using Kaeri.Engine.Core;
using Kaeri.Engine.Ffi;
using Kaeri.Engine.Model;

namespace Kaeri.App;

/// <summary>One broadcast: a title's episode and when it airs, in Unix seconds.</summary>
public sealed record Broadcast(Entry Entry, uint Episode, long Airs, long? Was)
{
    /// <summary>
    /// This episode is watched, as the engine marks the row from history (<c>airing_watched</c>).
    /// Never the title's count of watched episodes, which ran past episodes not yet aired once one
    /// was watched out of order or outside the numbering.
    /// </summary>
    public bool Watched => Entry.AiringWatched;

    /// <summary>Aired and not watched: the water dot.</summary>
    public bool IsNew(long now) => Airs <= now && !Watched;

    /// <summary>When it airs, the first thing a cell says: "16:30", or "~16:30" when the time is an estimate.</summary>
    public string Clock(TimeZoneInfo zone, CultureInfo? culture = null)
    {
        var shown = Calendar.Time(Airs, zone, culture);
        return Entry.AiringApproximate ? T.CalendarTimeEstimate(shown) : shown;
    }

    /// <summary>"Moved from 23:00" when the schedule moved it later, or nothing.</summary>
    public string? DelayNote(TimeZoneInfo zone, CultureInfo? culture = null) =>
        Was is { } was ? T.CalendarMovedFrom(Calendar.Time(was, zone, culture)) : null;

    /// <summary>
    /// The line under the show: "E8 out 1 d 2 h ago" once it has aired, "E9 in 1 h 30 min"
    /// before, with " · Dubbed" last for a dub.
    /// </summary>
    public string Status(long now)
    {
        var seconds = Airs - now;
        if (seconds <= 0)
        {
            var ago = Wording.Ago(-seconds);
            return Dubbed ? T.CalendarCellOutDubbed(Episode, ago) : T.CalendarCellOut(Episode, ago);
        }
        var span = Wording.Countdown(seconds);
        return Dubbed ? T.CalendarCellInDubbed(Episode, span) : T.CalendarCellIn(Episode, span);
    }

    /// <summary>
    /// The broadcast as Narrator reads it, in the order the cell shows it: "Atelier Hotaru, E10
    /// dubbed, about 16:30, Moved from 23:00, in 4 h 30 min". An estimate is said as one, where
    /// the cell marks it with a tilde that would be read out as one.
    /// </summary>
    public string Spoken(long now, TimeZoneInfo zone, CultureInfo? culture = null)
    {
        var time = Calendar.Time(Airs, zone, culture);
        var parts = new List<string> { Entry.Title, EpisodeText, Entry.AiringApproximate ? T.CalendarTimeAbout(time) : time };
        if (DelayNote(zone, culture) is { } note)
            parts.Add(note);
        var seconds = Airs - now;
        parts.Add(seconds <= 0 ? T.CalendarOut(Wording.Ago(-seconds)) : Wording.In(seconds));
        return string.Join(", ", parts);
    }

    /// <summary>
    /// The episode with the row's mark after it: "E10 dubbed" for a dub row, "E10" for a sub
    /// row, which is not marked.
    /// </summary>
    public string EpisodeText => Dubbed ? T.CalendarEpisodeDubbed(Episode) : T.EpisodeNumberShort(Episode);

    /// <summary>
    /// A row of the dub's own time, or of an episode out in the dub: the model's
    /// <c>calendar_mark</c>. Only dubs are marked, so a sub row says nothing.
    /// </summary>
    public bool Dubbed => Entry.AiringTranslation == Translation.Dub || Entry.AiringDubbed;
}

/// <summary>The calendar's week: Monday first, in the viewer's time zone.</summary>
public static class Calendar
{
    /// <summary>A title is yours when it is under way here or on your Watching or Planning list, and not dropped.</summary>
    public static bool IsMine(Entry entry) =>
        entry.ListStatus is not LibrarySegment.Dropped &&
        (entry.Progress is not null || entry.ListStatus is LibrarySegment.Watching or LibrarySegment.Planning);

    /// <summary>
    /// The broadcasts in <paramref name="rows"/>, oldest first, each title as it now stands. Each
    /// is dated by its own instant (<c>airing_at</c>), never the window's anchor plus
    /// <c>AiringIn</c>: that counts from when the engine built the row, so a page loaded later
    /// landed early by however long after the anchor it was asked for.
    /// </summary>
    public static List<Broadcast> Broadcasts(IEnumerable<Entry> rows, Known known, bool mine)
    {
        var list = new List<Broadcast>();
        foreach (var row in rows)
        {
            if (row.AiringAt is not { } airs || row.AiringEpisode is not { } episode)
                continue;
            var entry = row;
            if (known.Entry(row.Id) is { } now)
                entry = row with { Progress = now.Progress, ListStatus = now.ListStatus ?? row.ListStatus };
            // An episode watched since the calendar came is ticked by the title's table.
            if (known.Episodes.TryGetValue(row.Id, out var table) &&
                table.FirstOrDefault(e => e.Number.Trim() == episode.ToString(CultureInfo.InvariantCulture)) is { } mark)
                entry = entry with { AiringWatched = mark.Completed };
            if (mine && !IsMine(entry))
                continue;
            list.Add(new Broadcast(entry, episode, airs, row.DelayedFrom));
        }
        list.Sort((a, b) => a.Airs.CompareTo(b.Airs));
        return list;
    }

    /// <summary>The Monday that starts the week <paramref name="offset"/> weeks from the one holding <paramref name="now"/>.</summary>
    public static DateOnly WeekStart(long now, int offset, TimeZoneInfo zone)
    {
        var today = DateOnly.FromDateTime(TimeZoneInfo.ConvertTime(DateTimeOffset.FromUnixTimeSeconds(now), zone).DateTime);
        var sinceMonday = ((int)today.DayOfWeek + 6) % 7;
        return today.AddDays(-sinceMonday + 7 * offset);
    }

    /// <summary>The day a Unix time falls on, in <paramref name="zone"/>.</summary>
    public static DateOnly Day(long unix, TimeZoneInfo zone) =>
        DateOnly.FromDateTime(TimeZoneInfo.ConvertTime(DateTimeOffset.FromUnixTimeSeconds(unix), zone).DateTime);

    /// <summary>The seven days from <paramref name="monday"/>, each with its broadcasts in order.</summary>
    public static List<(DateOnly Day, List<Broadcast> Broadcasts)> Week(DateOnly monday, IEnumerable<Broadcast> broadcasts, TimeZoneInfo zone)
    {
        var days = Enumerable.Range(0, 7).Select(i => (Day: monday.AddDays(i), Broadcasts: new List<Broadcast>())).ToList();
        foreach (var b in broadcasts)
        {
            var at = Day(b.Airs, zone).DayNumber - monday.DayNumber;
            if (at is >= 0 and < 7)
                days[at].Broadcasts.Add(b);
        }
        return days;
    }

    /// <summary>
    /// "19 to 25 October 2026", or across months "28 September to 4 October 2026", with the
    /// month names of the system's locale and the catalogue's word between them.
    /// </summary>
    public static string WeekTitle(DateOnly monday, CultureInfo? culture = null)
    {
        culture ??= CultureInfo.CurrentCulture;
        var sunday = monday.AddDays(6);
        if (monday.Year != sunday.Year)
            return T.CalendarWeekRange(monday.ToString("d MMMM yyyy", culture), sunday.ToString("d MMMM yyyy", culture));
        if (monday.Month != sunday.Month)
            return T.CalendarWeekRange(monday.ToString("d MMMM", culture), sunday.ToString("d MMMM yyyy", culture));
        return T.CalendarWeekRange(monday.Day.ToString(culture), sunday.ToString("d MMMM yyyy", culture));
    }

    /// <summary>A clock time on the system's clock: "16:30", or "4:30 PM" where the locale says so.</summary>
    public static string Time(long unix, TimeZoneInfo zone, CultureInfo? culture = null) =>
        TimeZoneInfo.ConvertTime(DateTimeOffset.FromUnixTimeSeconds(unix), zone).ToString("t", culture ?? CultureInfo.CurrentCulture);
}
