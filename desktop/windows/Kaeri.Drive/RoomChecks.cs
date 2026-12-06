// The room's column as UI Automation sees it, on the testing build's room frames (MainWindow.Room.cs
// rehearsals), in English (--language=en). Fixture scene "watching" with a fake room; never the
// person's profile, and nothing is clicked or typed.
//
//   dotnet run --project desktop/windows/Kaeri.Drive -- --app <Kaeri.exe> --media <dir> --out <dir> --only room-invited
//
// room-invited (F84): opened from an invite and not joined yet, the column shows "The chat opens
// when you join" where the chat field is once joined: no field, no Send, no reaction buttons.
// Each check that fails is a note starting "FAIL F84", and the run exits 1.

using FlaUI.Core.AutomationElements;
using FlaUI.Core.Definitions;

static class RoomChecks
{
    const string OpensLine = "The chat opens when you join";
    const string Field = "Say something";
    const string Send = "Send";
    static readonly string[] Reactions = ["Laugh", "Gasp", "Clap", "Cry"];

    public static async Task Invited(Run run)
    {
        // The frame stages the fake room after the player opens (about 4 s); the column follows.
        AutomationElement? column = null;
        for (var i = 0; i < 60 && column is null; i++)
        {
            column = Shown(run, OpensLine) ?? Shown(run, "Invitation");
            if (column is null)
                await Task.Delay(500);
        }
        if (column is null)
        {
            Fail(run, "the invited column never showed (no \"Invitation\" heading, no line)");
            return;
        }
        await Task.Delay(1500);

        var failed = 0;
        void Check(bool ok, string what)
        {
            if (ok)
                return;
            failed++;
            Fail(run, what);
        }
        Check(Shown(run, OpensLine, ControlType.Text) is not null, $"no \"{OpensLine}\" line in the column");
        Check(Shown(run, Field, ControlType.Edit) is null, $"the chat field (\"{Field}\") is there before joining");
        Check(Shown(run, Send, ControlType.Button) is null, $"\"{Send}\" is there before joining");
        foreach (var reaction in Reactions)
            Check(Shown(run, reaction, ControlType.Button) is null, $"the reaction button \"{reaction}\" is there before joining");
        if (failed == 0)
            run.Note("PASS F84: the invited column says the chat opens on joining; no field, Send or reaction buttons");
    }

    static void Fail(Run run, string what)
    {
        run.Note($"FAIL F84: {what}");
        Environment.ExitCode = 1;
    }

    /// <summary>An element named <paramref name="name"/> that a person can see: in the tree, on screen, with a size.</summary>
    static AutomationElement? Shown(Run run, string name, ControlType? type = null) =>
        run.Window.FindAllDescendants(cf => type is { } t ? cf.ByName(name).And(cf.ByControlType(t)) : cf.ByName(name))
            .FirstOrDefault(e => Run.Safe(() => !e.IsOffscreen) && Run.Safe(() => e.BoundingRectangle) is { Width: > 0, Height: > 0 });
}
