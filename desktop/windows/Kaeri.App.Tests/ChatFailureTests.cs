// F60: an own line the engine gave up on (the conversation's Failed) is never lost. The column
// shows one row, "Couldn't send · Try again", at the end; the field over the video takes the
// text back. F59: a late echo can clear the failure, and both let go of it then.

using Kaeri.App;
using Xunit;

namespace Kaeri.App.Tests;

public class ChatFailureTests
{
    [Fact]
    public void AFailedOwnLineShowsOneRowAtTheEnd()
    {
        var failure = new ChatFailure();
        Assert.Equal(ChatFailure.Step.None, failure.Take(null, linesAdded: false));
        Assert.Equal(ChatFailure.Step.Add, failure.Take("see you at the end", linesAdded: false));
        Assert.Equal("see you at the end", failure.Shown);
        // The same failure again keeps its one row where it is (focus on Try again stays) ...
        Assert.Equal(ChatFailure.Step.None, failure.Take("see you at the end", linesAdded: false));
        // ... and moves it to the end when new lines come.
        Assert.Equal(ChatFailure.Step.MoveToEnd, failure.Take("see you at the end", linesAdded: true));
        // Another line failing instead replaces the row.
        Assert.Equal(ChatFailure.Step.Replace, failure.Take("one more", linesAdded: false));
        Assert.Equal("one more", failure.Shown);
    }

    [Fact]
    public void AFailureThatClearsTakesItsRowAway()
    {
        // F59: a late echo clears Failed; the row goes rather than staying failed.
        var failure = new ChatFailure();
        failure.Take("see you at the end", linesAdded: false);
        Assert.Equal(ChatFailure.Step.Remove, failure.Take(null, linesAdded: true));
        Assert.Null(failure.Shown);
        Assert.Equal(ChatFailure.Step.None, failure.Take(null, linesAdded: false));
    }

    [Fact]
    public void TheFieldTakesTheLineBackAndLetsGoOfItWhenALateEchoClearsIt()
    {
        var back = new ChatPutBack();
        // Into an empty field, once.
        Assert.Equal("see you at the end", back.Take("see you at the end", ""));
        Assert.Null(back.Take("see you at the end", "see you at the end"));
        // A late echo: the line is in the chat now, so the field empties rather than send it twice.
        Assert.Equal("", back.Take(null, "see you at the end"));

        // Something else typed is never touched: not on the failure, not when it clears.
        var typing = new ChatPutBack();
        Assert.Null(typing.Take("see you at the end", "half a th"));
        Assert.Null(typing.Take(null, "half a th"));
        // Nor a line put back and then edited.
        var edited = new ChatPutBack();
        edited.Take("see you", "");
        Assert.Null(edited.Take(null, "see you soon"));
    }
}
