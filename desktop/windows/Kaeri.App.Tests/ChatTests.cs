// The room's conversation in words: names, times, ticks on the seek bar, muted runs, new
// lines, the field's count and how long a line holds on the video.

using Kaeri.App;
using Kaeri.Engine.Model;
using Xunit;

namespace Kaeri.App.Tests;

[Collection("Strings")]
public class ChatTests
{
    public ChatTests()
    {
        T.Resolver = null;
        T.Language = "en";
    }

    static RoomChatLine Said(ulong id, string from, string text, bool you = false, bool muted = false) =>
        new(id, from, you, new RoomChatBody.Said(text), muted, null);

    // The engine says a reaction's moment (its clock): the line reads that, not its own rounding of `at`.
    static RoomChatLine Reacted(ulong id, string from, Reaction reaction, double at, string clock, params string[] with) =>
        new(id, from, false, new RoomChatBody.Reacted(reaction, at, with), false, clock);

    [Fact]
    public void NamesReadAsASentence()
    {
        Assert.Equal("Ren", Chat.Names("Ren", []));
        Assert.Equal("Ren and Mika", Chat.Names("Ren", ["Mika"]));
        Assert.Equal("Ren, Mika and Sol", Chat.Names("Ren", ["Mika", "Sol"]));
        Assert.Equal("Ren, Mika and 2 others", Chat.Names("Ren", ["Mika", "Sol", "Ada"]));
    }

    [Fact]
    public void AReactionLineNamesEveryoneAndWhen()
    {
        Assert.Equal("Ren and Mika laughed at 12:04", Chat.ReactionLine(Reacted(4, "Ren", Reaction.Laugh, 724.2, "12:04", "Mika")));
        Assert.Null(Chat.ReactionLine(Said(5, "Ren", "hi")));
        Assert.Equal("You", Chat.Who(Said(6, "Ada", "hi", you: true)));
    }

    /// <summary>F34: the line and the tick say the moment as the engine does, the same on every
    /// device, even where rounding `at` here would say the next second.</summary>
    [Fact]
    public void TheMomentIsTheEngines()
    {
        Assert.Equal("Mika laughed at 11:10", Chat.ReactionLine(Reacted(9, "Mika", Reaction.Laugh, 670.9, "11:10")));
        RoomReactionMark[] marks = [new(670.9, "Mika", Reaction.Laugh, "11:10"), new(671.5, "Ren", Reaction.Laugh, "11:11")];
        Assert.Equal("11:10 · Mika and Ren", Chat.Ticks(marks, 1440, 1440, 4).Single().Label(670.9));
    }

    /// <summary>Your own reaction, echoed back by a relay, reads as yours: in its own words, and "You" on its tick.</summary>
    [Fact]
    public void YourOwnReactionIsYoursOnItsLineAndItsTick()
    {
        RoomChatLine Yours(Reaction reaction) => new(7, "Ada", true, new RoomChatBody.Reacted(reaction, 724, []), false, "12:04");
        Assert.Equal("You laughed at 12:04", Chat.ReactionLine(Yours(Reaction.Laugh)));
        Assert.Equal("You gasped at 12:04", Chat.ReactionLine(Yours(Reaction.Gasp)));
        Assert.Equal("You clapped at 12:04", Chat.ReactionLine(Yours(Reaction.Clap)));
        Assert.Equal("You cried at 12:04", Chat.ReactionLine(Yours(Reaction.Cry)));
        // Someone else's line is as ever, even by a name like yours.
        Assert.Equal("Ada laughed at 12:04", Chat.ReactionLine(Reacted(8, "Ada", Reaction.Laugh, 724, "12:04")));

        // Call 19: your own mark, flagged yours by the engine, says You on its tick, alone or shared.
        RoomReactionMark[] yours = [new(100, "Ada", Reaction.Laugh, "1:40", You: true)];
        Assert.Equal("1:40 · You", Chat.Ticks(yours, 600, 600, 4).Single().Label(100));
        RoomReactionMark[] shared = [new(100, "Ada", Reaction.Laugh, "1:40", You: true), new(102, "Ren", Reaction.Laugh, "1:42")];
        Assert.Equal("1:40 · You and Ren", Chat.Ticks(shared, 600, 600, 4).Single().Label(100));
        // Someone else's mark keeps their name, even a name like yours.
        RoomReactionMark[] theirs = [new(100, "Ada", Reaction.Laugh, "1:40"), new(102, "Mika", Reaction.Laugh, "1:42")];
        Assert.Equal("1:40 · Ada and Mika", Chat.Ticks(theirs, 600, 600, 4).Single().Label(100));
    }

    [Fact]
    public void MarksCloseTogetherShareATick()
    {
        // 600 s over 600 px: a second is a pixel, and marks within 4 px share the tick before them.
        RoomReactionMark[] marks =
        [
            new(100, "Mika", Reaction.Laugh, "1:40"),
            new(10, "Ren", Reaction.Gasp, "0:10"),
            new(103, "Sol", Reaction.Laugh, "1:43"),
            new(104, "Mika", Reaction.Clap, "1:44"),
            new(200, "Ren", Reaction.Cry, "3:20"),
        ];
        var ticks = Chat.Ticks(marks, 600, 600, 4);
        Assert.Equal([10.0, 100.0, 200.0], ticks.Select(t => t.At));
        Assert.Equal(["Mika", "Sol"], ticks[1].Who);
        Assert.Equal("1:40 · Mika and Sol", ticks[1].Label(100));
        // F55: a shared tick stands for a stretch; its label says the moment under the pointer,
        // as the preview beside it shows, not the first mark's.
        Assert.Equal("1:43 · Mika and Sol", ticks[1].Label(103.9));
        Assert.Equal("1:00:05 · Mika and Sol", ticks[1].Label(3605.5));
        Assert.Empty(Chat.Ticks(marks, 0, 600, 4));
    }

    [Fact]
    public void FreshLinesAreTheTypedUnmutedOnesAfterTheLastSeen()
    {
        RoomChatLine[] lines =
        [
            Said(1, "Mika", "ok starting"),
            Said(2, "Sol", "muted", muted: true),
            Reacted(3, "Ren", Reaction.Laugh, 3, "0:03"),
            Said(4, "Ren", "ready"),
        ];
        var (fresh, newest) = Chat.Fresh(lines, 1);
        Assert.Equal([4UL], fresh.Select(l => l.Id));
        Assert.Equal(4UL, newest);
        Assert.Equal(7UL, Chat.Fresh([], 7).Newest);
    }

    [Fact]
    public void TheFieldsEndCountsDownTheLastCharactersOrSaysTheWait()
    {
        Assert.Null(Chat.Tail("hello", 150, 0));
        Assert.Equal("20", Chat.Tail(new string('a', 130), 150, 0));
        Assert.Equal("0", Chat.Tail(new string('a', 40), 40, 0));
        Assert.Null(Chat.Tail(new string(' ', 140), 150, 0));
        Assert.Equal("Wait 3\u00A0s", Chat.Tail("hello", 150, 3));
    }

    [Fact]
    public void ALineHoldsFourSecondsAndLongerForLongLines()
    {
        Assert.Equal(TimeSpan.FromSeconds(4), Chat.Hold("ok starting"));
        Assert.Equal(TimeSpan.FromSeconds(4), Chat.Hold(string.Join(' ', Enumerable.Repeat("word", 12))));
        Assert.Equal(TimeSpan.FromSeconds(5), Chat.Hold(string.Join(' ', Enumerable.Repeat("word", 22))));
    }
}
