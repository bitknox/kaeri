using Kaeri.App;
using Kaeri.Engine.Model;
using Xunit;

namespace Kaeri.App.Tests;

/// <summary>Your name in rooms (0.6.0): what the views read from the engine's name, against the board.</summary>
public class RoomNameTests
{
    static readonly RoomNameView Unset = new(Chosen: null, Device: "Windows PC", Max: 24);
    static readonly RoomNameView Ada = new(Chosen: "Ada", Device: "Windows PC", Max: 24);

    static RoomView Room(bool named = false) => new("room", named ? "Ada" : "Windows PC", new RoomConnection.Connected(), NameChosen: named);

    [Fact]
    public void SettingsShowsTheNameOrTheDeviceDimmed()
    {
        Assert.Equal(("Windows PC", true), RoomNaming.Shown(Unset));
        Assert.Equal(("Ada", false), RoomNaming.Shown(Ada));
    }

    [Fact]
    public void TheCountShowsFromTwentyCharacters()
    {
        Assert.Null(RoomNaming.Count(new string('a', 19), 24));
        Assert.Equal("20 / 24", RoomNaming.Count(new string('a', 20), 24));
        Assert.Equal("24 / 24", RoomNaming.Count(new string('a', 24), 24));
        // A person counts an emoji with its modifier as one.
        Assert.Equal("20 / 24", RoomNaming.Count(new string('a', 19) + "👋🏽", 24));
    }

    /// <summary>0.6.1 name board: the count is said in words, from 20 characters as it shows, and a cut paste says so.</summary>
    [Fact]
    public void TheCountAndACutPasteAreSaidInWords()
    {
        Assert.Null(RoomNaming.CountSpoken(new string('a', 19), 24));
        Assert.Equal("20 of 24 characters", RoomNaming.CountSpoken(new string('a', 20), 24));
        Assert.Equal("24 of 24 characters", RoomNaming.CountSpoken(new string('a', 24), 24));
        Assert.Equal("Shortened to 24 characters.", RoomNaming.Cut(new string('a', 30), new string('a', 24), 24));
        Assert.Null(RoomNaming.Cut("  Ada  ", "Ada", 24));
        Assert.Null(RoomNaming.Cut(new string('a', 24), new string('a', 24), 24));
    }

    [Fact]
    public void CleaningKeepsWhatTheEngineKeeps()
    {
        Assert.Equal("Ada Lovelace", RoomNaming.Clean("  Ada \t  Lovelace"));
        // The trailing space stays while typing; Save's trim is the engine's.
        Assert.Equal("Ada ", RoomNaming.Clean("Ada "));
        Assert.Equal("Ada", RoomNaming.Clean("A‮da‏\u0007"));
        Assert.Equal(new string('x', 24), RoomNaming.Clean(new string('x', 30)));
    }

    [Fact]
    public void TheEmptyLineSaysWhatOthersSee()
    {
        Assert.Equal("Left empty, others see Windows PC.", RoomNaming.EmptyLine("", Unset));
        Assert.Equal("Left empty, others see Windows PC.", RoomNaming.EmptyLine("  ", Ada));
        Assert.Null(RoomNaming.EmptyLine("Ada", Unset));
    }

    [Fact]
    public void TheChatLineShowsOnlyInARoomWithNoName()
    {
        Assert.Equal("Others in the room see you as Windows PC.", RoomNaming.Hint(Room(), "Windows PC"));
        Assert.Null(RoomNaming.Hint(Room(named: true), "Ada"));
        Assert.Null(RoomNaming.Hint(null, "Windows PC"));
    }

    [Fact]
    public void TheInviteSaysTheNameTheRoomWillSee()
    {
        Assert.Equal("Others see you as Windows PC", RoomNaming.InvitedAs(Unset));
        Assert.Equal("Others see you as Ada", RoomNaming.InvitedAs(Ada));
    }

    [Fact]
    public void AnInviteWithNoNameSaysYoureInvited()
    {
        var glimpse = new RoomGlimpse(null, null, [], new RoomEpisodeInfo(1, "9", "Natsukaze Relay"), true, false);
        Assert.Equal("You're invited", Rooms.Line(Rooms.Invited(glimpse, 0, name: Unset)).Title);
        Assert.Equal("Mika invited you", Rooms.Line(Rooms.Invited(glimpse with { By = "Mika" }, 0, name: Unset)).Title);
    }

    [Fact]
    public void AnInviteWithNoNameGoesThroughEveryViewCall()
    {
        // As the engine hands a link with no by=: empty or missing, members missing or there.
        var ep = new RoomEpisodeInfo(1, "9", "Natsukaze Relay");
        var people = new[] { new RoomMember("m", "Mika", false, MemberState.Watching), new RoomMember("r", "Ren", false, MemberState.Watching) };
        foreach (var glimpse in new[]
        {
            new RoomGlimpse(null, "", people, ep, true, false),
            new RoomGlimpse(null, null, people, ep, true, false),
            new RoomGlimpse(null, null, null!, ep, true, false),
            new RoomGlimpse(null, "", null!, null, false, true),
        })
        {
            foreach (var name in new RoomNameView?[] { Unset, null })
            {
                var scene = Rooms.Invited(glimpse, 0, name: name);
                var line = Rooms.Line(scene);
                Assert.Equal("You're invited", line.Title);
                Assert.NotNull(line.Detail);
                _ = Rooms.PanelFor(scene);
                _ = scene.Start;
                Assert.Null(RoomNaming.Hint(scene.View, ""));
                Assert.NotNull(RoomNaming.InvitedAs(scene.Name));
            }
        }
    }

    [Fact]
    public void AFaceTakesTheNewInitial()
    {
        Assert.Equal("A", Rooms.Initial("ada"));
        Assert.Equal("W", Rooms.Initial("Windows PC"));
    }
}
