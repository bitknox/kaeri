namespace Kaeri.App;

/// <summary>
/// An own line no relay echoed (the conversation's <c>Failed</c>), as the room's column shows
/// it: one row, "Couldn't send · Try again", at the conversation's end. The engine may clear
/// it again when a late echo comes (F59), so the row goes as it came. Pure, for the tests.
/// </summary>
public sealed class ChatFailure
{
    /// <summary>What the column does with its row after a change.</summary>
    public enum Step
    {
        /// <summary>Nothing changes: the row stays where it is, or there is none.</summary>
        None,
        /// <summary>A line failed: add the row at the end.</summary>
        Add,
        /// <summary>New lines came after it: the same row moves to the end, focus and all.</summary>
        MoveToEnd,
        /// <summary>Another line failed in its place: a new row at the end.</summary>
        Replace,
        /// <summary>No line is failed now (sent again, or echoed late): the row goes.</summary>
        Remove,
    }

    /// <summary>The text of the line the row is for; null with no row.</summary>
    public string? Shown { get; private set; }

    /// <summary>The conversation now says <paramref name="failed"/>; <paramref name="linesAdded"/> when new lines came with it.</summary>
    public Step Take(string? failed, bool linesAdded)
    {
        var was = Shown;
        Shown = failed;
        if (failed is null)
            return was is null ? Step.None : Step.Remove;
        if (was is null)
            return Step.Add;
        if (was != failed)
            return Step.Replace;
        return linesAdded ? Step.MoveToEnd : Step.None;
    }
}

/// <summary>
/// The chat field over the video, which has no row of its own: a line that failed goes back
/// into the field, if it is empty, to send again. If the failure clears (a late echo, F59)
/// while the field still holds just that line, the field empties, so it is never sent twice.
/// </summary>
public sealed class ChatPutBack
{
    string? returned;

    /// <summary>
    /// The conversation now says <paramref name="failed"/>, with <paramref name="field"/> in the
    /// field: the field's new text, or null to leave it as it is.
    /// </summary>
    public string? Take(string? failed, string field)
    {
        if (failed is null)
        {
            var back = returned;
            returned = null;
            return back is not null && field == back ? "" : null;
        }
        if (returned == failed)
            return null;
        returned = failed;
        return field.Length == 0 ? failed : null;
    }
}
