using Kaeri.App;
using Kaeri.Engine.Model;
using Xunit;

namespace Kaeri.App.Tests;

public class SyncTests
{
    const long Now = 1_800_000_000;

    static SyncDeviceView Device(long? seen, string? remoteKey = null, SyncFolderKind? folder = SyncFolderKind.Dropbox) =>
        new("b", "Mika's phone", false, seen, [], [], folder, [], SyncDeviceKind.Phone, RemoteKey: remoteKey);

    static SyncStatus Status(SyncProblem? problem = null, bool syncing = false, SyncFolderKind kind = SyncFolderKind.Dropbox, params SyncCloudView[] clouds) =>
        new(true, syncing, "Study PC", new SyncFolderView(kind, "Dropbox", null), [], Now - 120, null, [], [], clouds, problem);

    [Fact]
    public void RecoveryKeysReadInGroupsOfFourUpperCase()
    {
        Assert.Equal(new[] { "ABCD", "EFGH", "JKLM", "NPQR", "STUV", "WXYZ" }, SyncWords.KeyGroups("abcd-efgh jklm\nnpqr stuv wxyz"));
        Assert.True(SyncWords.KeyReady("ABCD EFGH JKLM NPQR STUV WXYZ"));
        Assert.False(SyncWords.KeyReady("ABCD EFGH JKLM NPQR STUV WXY"));
    }

    [Fact]
    public void PairingCodesAreSixDigitsSpacedThreeAndThree()
    {
        Assert.Equal("042 917", SyncWords.SpacedCode("042917"));
        Assert.Equal("04291", SyncWords.SpacedCode("04291"));
        Assert.True(SyncWords.CodeReady("042 917"));
        Assert.False(SyncWords.CodeReady("04291a"));
        Assert.Equal("042917", SyncWords.CodeDigits("0-4 2a917"));
        Assert.Equal("kaeri://pair/042917@192.0.2.4:47812", SyncWords.PairLink("042917", "192.0.2.4:47812"));
    }

    [Fact]
    public void TheCountdownReadsMinutesAndSecondsAndStopsAtNothing()
    {
        Assert.Equal("1:48", SyncWords.MinutesSeconds(108));
        Assert.Equal("0:05", SyncWords.MinutesSeconds(5));
        Assert.Equal("0:00", SyncWords.MinutesSeconds(-3));
    }

    [Fact]
    public void ADeviceUnseenForAMonthIsMarkedAmber()
    {
        Assert.Equal(SyncMark.Water, SyncWords.SeenLine(Device(Now - 300), Now).Mark);
        var (line, mark) = SyncWords.SeenLine(Device(Now - 31 * 86_400), Now);
        Assert.Equal(SyncMark.Amber, mark);
        Assert.Contains("31", line);
        Assert.Equal(("", SyncMark.None), SyncWords.SeenLine(Device(null), Now));
    }

    [Fact]
    public void RemoteJoinsTheLineOnlyForATvPair()
    {
        Assert.DoesNotContain(T.DevicesRemoteSwitch, SyncWords.DeviceLine(Device(Now - 60), Now, false).Line);
        Assert.EndsWith($" · {T.DevicesRemoteSwitch}", SyncWords.DeviceLine(Device(Now - 60, "0a1b"), Now, false).Line);
        Assert.Equal(T.DevicesRemoteOnly, SyncWords.DeviceLine(Device(null, folder: null), Now, true).Line);
    }

    [Fact]
    public void TheCloudCardSaysWhatTheFolderNeeds()
    {
        Assert.IsType<CloudState.Syncing>(SyncWords.State(Status(syncing: true), Now, false));
        Assert.IsType<CloudState.Synced>(SyncWords.State(Status(), Now, false));
        var signedOut = new SyncProblem.SignInNeeded(SyncFolderKind.Dropbox);
        // Signed out by hand is the person's own doing; otherwise the service signed Kaeri out.
        Assert.IsType<CloudState.SignedOut>(SyncWords.State(Status(signedOut), Now, byHand: true));
        var problem = Assert.IsType<CloudState.Problem>(SyncWords.State(Status(signedOut), Now, false));
        Assert.Equal(ProblemFix.SignInAgain, problem.Fix);
        Assert.Contains("PC", problem.Line);
        Assert.IsType<CloudState.Offline>(SyncWords.State(Status(new SyncProblem.Unreachable()), Now, false));
        var gone = Assert.IsType<CloudState.Problem>(SyncWords.State(Status(new SyncProblem.Unreachable(), kind: SyncFolderKind.Directory), Now, false));
        Assert.Equal(ProblemFix.ChooseFolder, gone.Fix);
    }

    [Fact]
    public void ThePickerOffersOnlyWhatSignsInHereAlphabetically()
    {
        var status = Status(clouds:
        [
            new(SyncFolderKind.OneDrive, new SyncCloudWay.Browser(), false),
            new(SyncFolderKind.GoogleDrive, new SyncCloudWay.Unavailable(CloudUnavailable.NoClientId), false),
            new(SyncFolderKind.Dropbox, new SyncCloudWay.DeviceCode(), false),
        ]);
        Assert.Equal(new[] { SyncFolderKind.Nextcloud, SyncFolderKind.OneDrive }, SyncWords.Offered(status).Select(o => o.Kind));
    }

    [Fact]
    public void ProblemsSayWhatWentWrongForTheServiceChosen()
    {
        Assert.Contains("cloud.example", SyncWords.ProblemText(new SyncProblem.Unreachable(), SyncFolderKind.Nextcloud, "cloud.example"));
        Assert.Equal(T.CloudErrWebdav, SyncWords.ProblemText(new SyncProblem.Unreachable(), SyncFolderKind.WebDav, ""));
        Assert.Equal(T.RkeyWrong, SyncWords.ProblemText(new SyncProblem.WrongRecoveryKey(), null, ""));
        Assert.Equal("cloud.example:8443", SyncWords.HostOf(" https://cloud.example:8443/remote.php/dav "));
    }

    [Fact]
    public void ASignInThatFailsSaysWhichStepFailed()
    {
        var refused = SyncWords.SignInError(new SyncProblem.SignInDenied(SyncFolderKind.GoogleDrive), SyncFolderKind.GoogleDrive, "", false);
        Assert.Equal(T.CloudErrSigninTitle("Google Drive"), refused.Title);
        Assert.Equal(T.CloudErrDeniedShort("Google Drive"), refused.Line);
        var late = SyncWords.SignInError(new SyncProblem.SignInExpired(SyncFolderKind.GoogleDrive), SyncFolderKind.GoogleDrive, "", false);
        Assert.Equal(T.CloudErrTimeout, late.Line);
        var other = SyncWords.SignInError(new SyncProblem.Other("details"), SyncFolderKind.GoogleDrive, "details", false);
        Assert.Equal(T.CloudErrSigninOther("Google Drive"), other.Line);
        // After the folder was reached the title says the set-up failed, with the fixed line, never the engine's words.
        var full = SyncWords.SignInError(new SyncProblem.Other("full"), SyncFolderKind.GoogleDrive, "full", true);
        Assert.Equal((T.CloudErrSetupTitle, T.CloudErrSetupOther("Google Drive")), full);
        var away = SyncWords.SignInError(new SyncProblem.Unreachable(), SyncFolderKind.GoogleDrive, "", false);
        Assert.Equal((T.CloudErrSigninTitle("Google Drive"), T.CloudErrOffline("Google Drive")), away);
    }

    [Fact]
    public void SyncOnWithNothingToSyncWithReadsAsOff()
    {
        Assert.True(SyncWords.Bare(new SyncStatus(false, false, Devices: [], Notes: [], StoresToJoin: [], Clouds: [])));
        var alone = Status() with { Folder = null, Devices = [Device(Now) with { ThisDevice = true }] };
        Assert.True(SyncWords.Bare(alone));
        Assert.False(SyncWords.Bare(Status()));
        Assert.False(SyncWords.Bare(alone with { Devices = [Device(Now)] }));
    }

    [Fact]
    public void CopySignInsAsksForTrackersAndEachCloud()
    {
        var device = Device(Now) with { Trackers = ["anilist", "mal"], SignIns = [SyncFolderKind.Dropbox] };
        Assert.Equal("AniList, MyAnimeList, Dropbox", SyncWords.SignInNames(device));
        var copy = SyncWords.CopyAll(device);
        Assert.IsType<SyncCopy.Trackers>(copy[0]);
        Assert.Equal(SyncFolderKind.Dropbox, Assert.IsType<SyncCopy.Cloud>(copy[1]).Service);
    }

    [Fact]
    public void KnownKeepsTheGroupTheInviteAndTheProblemsADialogAnswers()
    {
        var known = new Known();
        known.Take(new Event.SyncProblem(new SyncProblem.WrongRecoveryKey()));
        known.Take(new Event.SyncStatus(Status()));
        // A wrong key is the restore dialog's to clear, not a pass that worked.
        Assert.IsType<SyncProblem.WrongRecoveryKey>(known.SyncTrouble);
        known.Take(new Event.SyncProblem(new SyncProblem.Unreachable()));
        known.Take(new Event.SyncStatus(Status()));
        Assert.Null(known.SyncTrouble);
        Assert.Equal("Study PC", known.SyncGroup?.DeviceName);
        known.Take(new Event.SyncInvite("482913", 47_812, 120));
        Assert.Equal("482913", known.PairInvite?.Code);
        known.Take(new Event.SyncSignIn(SyncFolderKind.Dropbox, new SyncSignInStep.Browser("https://auth.example")));
        Assert.Equal(SyncFolderKind.Dropbox, known.SyncSigningIn?.Service);
        known.Take(new Event.SyncRecoveryKey("K7QF2M9XHD4RTB6WPN3ZC8JA"));
        Assert.Null(known.SyncSigningIn);
        Assert.Equal("K7QF2M9XHD4RTB6WPN3ZC8JA", known.RecoveryKey);
    }

    [Fact]
    public void AGroupStartedOverElsewhereOffersEnterNewKey()
    {
        var replaced = Assert.IsType<CloudState.Problem>(SyncWords.State(Status(new SyncProblem.GroupReplaced()), Now, false));
        Assert.Equal(ProblemFix.EnterNewKey, replaced.Fix);
        Assert.Equal(T.CloudErrStartedOver("Dropbox"), replaced.Line);
        Assert.Equal(T.CloudErrStartedOver("Google Drive"), SyncWords.ProblemText(new SyncProblem.GroupReplaced(), SyncFolderKind.GoogleDrive, ""));
    }

    [Fact]
    public void TheRestoreDialogCountsTheDevicesTheEngineFound()
    {
        Assert.Equal(3, SyncWords.RestoreCount(Status() with { RestoreDevices = 3 }));
        // Not known: the devices this PC knows of, and at least two.
        Assert.Equal(2, SyncWords.RestoreCount(Status() with { Devices = [Device(Now)] }));
        Assert.Equal(4, SyncWords.RestoreCount(Status() with { Devices = [Device(Now), Device(Now), Device(Now), Device(Now)] }));
        Assert.Equal(2, SyncWords.RestoreCount(null));
    }

    [Fact]
    public void AStartOverThatStopsSaysWhy()
    {
        Assert.Equal(T.RkeyStartOverErrRefused("Google Drive"), SyncWords.StartOverError(new SyncProblem.ClearRefused(), SyncFolderKind.GoogleDrive, ""));
        Assert.Equal(T.CloudErrOffline("Google Drive"), SyncWords.StartOverError(new SyncProblem.Unreachable(), SyncFolderKind.GoogleDrive, ""));
        Assert.Contains("cloud.example", SyncWords.StartOverError(new SyncProblem.Unreachable(), SyncFolderKind.Nextcloud, "cloud.example"));
    }

    static Event Step(SyncSignInStep? step) => new Event.SyncSignIn(SyncFolderKind.GoogleDrive, step);

    [Fact]
    public void AStartOverFollowsItsStepsToTheNewKey()
    {
        var flow = new StartOver(SyncFolderKind.GoogleDrive);
        Assert.True(flow.Working);
        Assert.Equal(StartOverStep.Sent, flow.Step);
        Assert.True(flow.Take(Step(new SyncSignInStep.Clearing())));
        Assert.Equal(StartOverStep.Clearing, flow.Step);
        Assert.True(flow.Take(Step(new SyncSignInStep.Finishing())));
        Assert.Equal(StartOverStep.SettingUp, flow.Step);
        Assert.False(flow.Take(new Event.SyncStatus(Status())));
        Assert.True(flow.Take(new Event.SyncRecoveryKey("K7QM4XR9TB2HWN6CP3ZD8FLA")));
        Assert.Equal(StartOverStep.Key, flow.Step);
        Assert.Equal("K7QM4XR9TB2HWN6CP3ZD8FLA", flow.Key);
        Assert.False(flow.Working);
        // The sign-in's end after the key is no longer the start over's.
        Assert.False(flow.Take(Step(null)));
    }

    [Fact]
    public void TheEndOfTheSignInThatFoundTheOtherGroupLeavesAStartOverGoing()
    {
        var flow = new StartOver(SyncFolderKind.GoogleDrive);
        // Claimed, so the picker that is still closing never takes it, and ignored.
        Assert.True(flow.Take(Step(null)));
        Assert.Equal(StartOverStep.Sent, flow.Step);
        Assert.True(flow.Working);
        Assert.True(flow.Take(Step(new SyncSignInStep.Clearing())));
        Assert.True(flow.Take(Step(new SyncSignInStep.Finishing())));
        Assert.True(flow.Take(new Event.SyncRecoveryKey("K7QM4XR9TB2HWN6CP3ZD8FLA")));
        Assert.Equal(StartOverStep.Key, flow.Step);
    }

    [Fact]
    public void AStartOverThatFailsKeepsWhyAndStopsTakingEvents()
    {
        var flow = new StartOver(SyncFolderKind.GoogleDrive);
        flow.Take(Step(new SyncSignInStep.Clearing()));
        Assert.True(flow.Take(new Event.SyncProblem(new SyncProblem.ClearRefused())));
        Assert.Equal(StartOverStep.Failed, flow.Step);
        Assert.IsType<SyncProblem.ClearRefused>(flow.Failure);
        Assert.False(flow.Working);
        Assert.False(flow.Take(new Event.SyncProblem(new SyncProblem.Unreachable())));
    }

    static Event SignIn(SyncFolderKind service, SyncSignInStep? step) => new Event.SyncSignIn(service, step);

    static Event Denied(SyncFolderKind service) => new Event.SyncProblem(new SyncProblem.SignInDenied(service));

    // A contract test: it passes on the shipped app too. With the engine's ClearFolderAndStart, a
    // start over whose sign-in is cancelled ends on SignInDenied, which the shipped flow already
    // turns into the stop page. It holds the app to the engine's order, the trailing end included.
    [Fact]
    public void AStartOverWhoseSignInIsCancelledStopsWithTryAgain()
    {
        var flow = new StartOver(SyncFolderKind.GoogleDrive);
        // The end of the sign-in that found the other group, then the start over's own browser.
        Assert.True(flow.Take(Step(null)));
        Assert.True(flow.Take(Step(new SyncSignInStep.Browser("https://auth.example"))));
        Assert.True(flow.Working);
        // clear_and_start_in on Ended::Cancelled: fail(SignInDenied) is the problem and the status.
        Assert.True(flow.Take(Denied(SyncFolderKind.GoogleDrive)));
        Assert.Equal(StartOverStep.Failed, flow.Step);
        Assert.False(flow.Take(new Event.SyncStatus(Status(kind: SyncFolderKind.GoogleDrive))));
        Assert.IsType<SyncProblem.SignInDenied>(flow.Failure);
        Assert.False(flow.Working);
        Assert.Equal(T.CloudErrDenied("Google Drive"), SyncWords.StartOverError(flow.Failure!, SyncFolderKind.GoogleDrive, ""));
        // Then cloud::ended: the sign-in's end, which only closes a picker still waiting.
        Assert.False(flow.Take(Step(null)));
        Assert.Equal(StartOverStep.Failed, flow.Step);
        // A later sign-in's steps and key belong to its own dialog.
        Assert.False(flow.Take(Step(new SyncSignInStep.Browser("https://auth.example"))));
        Assert.False(flow.Take(new Event.SyncRecoveryKey("K7QM4XR9TB2HWN6CP3ZD8FLA")));
    }

    [Fact]
    public void ASignInToAnotherServiceCancelsAStartOverStillWaitingOnItsOwn()
    {
        var flow = new StartOver(SyncFolderKind.Nextcloud);
        Assert.True(flow.Take(SignIn(SyncFolderKind.Nextcloud, new SyncSignInStep.Browser("https://cloud.example/login"))));
        Assert.Equal(Overtake.Cancel, flow.Overtaken(SyncFolderKind.GoogleDrive));
        Assert.Equal(StartOverStep.Stopped, flow.Step);
        Assert.False(flow.Working);
        // The picker's sign-in to Google Drive is the picker's, step by step, while the engine ends
        // the cancelled run: SignInDenied for Nextcloud, the status, then Nextcloud's sign-in end.
        Assert.False(flow.Take(Step(new SyncSignInStep.Browser("https://auth.example"))));
        Assert.True(flow.Take(Denied(SyncFolderKind.Nextcloud)));
        Assert.False(flow.Take(new Event.SyncStatus(Status(kind: SyncFolderKind.Nextcloud))));
        Assert.True(flow.Take(SignIn(SyncFolderKind.Nextcloud, null)));
        Assert.Equal(StartOverStep.Stopped, flow.Step);
        // Each once: everything after is the new flow's, its own refusal and end too.
        Assert.False(flow.Take(Step(new SyncSignInStep.Connecting())));
        Assert.False(flow.Take(Step(new SyncSignInStep.Finishing())));
        Assert.False(flow.Take(Denied(SyncFolderKind.Nextcloud)));
        Assert.False(flow.Take(Denied(SyncFolderKind.GoogleDrive)));
        Assert.False(flow.Take(new Event.SyncProblem(new SyncProblem.GroupExists())));
        Assert.False(flow.Take(Step(null)));
        Assert.Equal(Overtake.None, flow.Overtaken(SyncFolderKind.Dropbox));
    }

    [Fact]
    public void ASignInToTheSameServiceTakesAStartOversPlaceAndItsProblemsReachTheNewFlow()
    {
        var flow = new StartOver(SyncFolderKind.GoogleDrive);
        Assert.True(flow.Take(Step(new SyncSignInStep.Browser("https://auth.example/1"))));
        Assert.Equal(Overtake.TakenOver, flow.Overtaken(SyncFolderKind.GoogleDrive));
        Assert.Equal(StartOverStep.Stopped, flow.Step);
        // The engine: the new begin is under way, so the cancelled run says only its status and
        // no end. The new flow's browser, its finding the other group and its end are all its own.
        Assert.False(flow.Take(new Event.SyncStatus(Status(kind: SyncFolderKind.GoogleDrive))));
        Assert.False(flow.Take(Step(new SyncSignInStep.Browser("https://auth.example/2"))));
        Assert.False(flow.Take(Step(new SyncSignInStep.Finishing())));
        Assert.False(flow.Take(new Event.SyncProblem(new SyncProblem.GroupExists())));
        Assert.False(flow.Take(new Event.SyncStatus(Status(kind: SyncFolderKind.GoogleDrive))));
        Assert.False(flow.Take(Step(null)));
        // A refusal of the new sign-in is the new flow's too.
        Assert.False(flow.Take(Denied(SyncFolderKind.GoogleDrive)));
    }

    [Fact]
    public void AFolderBegunOverAStartOverCancelsItsSignInFirst()
    {
        // A folder (or WebDAV, or a drive signed in already) never begins a sign-in, so it never
        // ends the start over's: the app cancels it, and the engine ends the run as cancelled.
        var flow = new StartOver(SyncFolderKind.GoogleDrive);
        Assert.True(flow.Take(Step(new SyncSignInStep.Browser("https://auth.example"))));
        Assert.Equal(Overtake.Cancel, flow.Overtaken(SyncFolderKind.Directory));
        Assert.Equal(StartOverStep.Stopped, flow.Step);
        // The folder's own problem, in between, is the folder's.
        Assert.False(flow.Take(new Event.SyncProblem(new SyncProblem.GroupExists())));
        Assert.True(flow.Take(Denied(SyncFolderKind.GoogleDrive)));
        Assert.False(flow.Take(new Event.SyncStatus(Status(kind: SyncFolderKind.GoogleDrive))));
        Assert.True(flow.Take(Step(null)));
        Assert.False(flow.Take(new Event.SyncProblem(new SyncProblem.Unreachable())));
    }

    [Fact]
    public void AStartOverBegunAgainTakesTheStoppedOnesEndBeforeItsOwn()
    {
        var stopped = new StartOver(SyncFolderKind.GoogleDrive);
        stopped.Take(Step(new SyncSignInStep.Browser("https://auth.example")));
        Assert.Equal(Overtake.Cancel, stopped.Overtaken(SyncFolderKind.Dropbox));
        // Delete and start over again before the engine's end of the cancelled run came.
        var again = new StartOver(SyncFolderKind.GoogleDrive, stopped);
        Assert.True(again.Take(Denied(SyncFolderKind.GoogleDrive)));
        Assert.True(again.Take(Step(null)));
        Assert.Equal(StartOverStep.Sent, again.Step);
        Assert.True(again.Working);
        // Its own refusal, after, is its own stop.
        Assert.True(again.Take(Step(new SyncSignInStep.Browser("https://auth.example"))));
        Assert.True(again.Take(Denied(SyncFolderKind.GoogleDrive)));
        Assert.Equal(StartOverStep.Failed, again.Step);
    }

    [Fact]
    public void AnotherSignInLeavesAStartOverPastItsSignInGoing()
    {
        var sent = new StartOver(SyncFolderKind.GoogleDrive);
        // Nothing heard yet: no sign-in of its own to overtake.
        Assert.Equal(Overtake.None, sent.Overtaken(SyncFolderKind.Dropbox));
        Assert.True(sent.Working);

        var clearing = new StartOver(SyncFolderKind.GoogleDrive);
        clearing.Take(Step(new SyncSignInStep.Browser("https://auth.example")));
        clearing.Take(Step(new SyncSignInStep.Clearing()));
        Assert.Equal(Overtake.None, clearing.Overtaken(SyncFolderKind.Dropbox));
        Assert.Equal(StartOverStep.Clearing, clearing.Step);
        // Past the sign-in, its end is the start over's end, as before.
        clearing.Take(Step(new SyncSignInStep.Finishing()));
        Assert.True(clearing.Take(Step(null)));
        Assert.Equal(StartOverStep.Ended, clearing.Step);
    }

    [Fact]
    public void AStartOverOnThisPcsOwnGroupEndsWithNoKey()
    {
        var flow = new StartOver(SyncFolderKind.GoogleDrive);
        flow.Take(Step(new SyncSignInStep.Clearing()));
        flow.Take(Step(new SyncSignInStep.Finishing()));
        Assert.True(flow.Take(Step(null)));
        Assert.Equal(StartOverStep.Ended, flow.Step);
        Assert.Null(flow.Key);
    }

    [Fact]
    public void KnownKeepsARefusedClearForTheRestoreDialog()
    {
        var known = new Known();
        known.Take(new Event.SyncProblem(new SyncProblem.ClearRefused()));
        known.Take(new Event.SyncStatus(Status()));
        Assert.IsType<SyncProblem.ClearRefused>(known.SyncTrouble);
    }

    static SyncState Tracker(string tracker, bool connected, uint outbox = 0, bool expired = false, string? last = null, PullError? failed = null) =>
        new(tracker, connected, outbox, 0, NeedsReauth: expired, Last: last, PullError: failed);

    [Fact]
    public void ABrowserSignInWaitsUntilTheTrackerSaysItIsSignedIn()
    {
        var known = new Known();
        known.SignInStarted("anilist", 7);
        // The job that opened the browser ends; the person is still there.
        known.Take(new Event.Authorize("anilist", "https://anilist.example/authorize", "kaeri"));
        known.Take(new Event.JobDone(7));
        Assert.True(known.SigningIn.ContainsKey("anilist"));
        // Back with the redirect: its job ending without a sign-in ends the wait.
        known.SignInStarted("anilist", 9);
        known.Take(new Event.JobDone(9));
        Assert.False(known.SigningIn.ContainsKey("anilist"));
        known.SignInStarted("anilist", 11);
        known.Take(new Event.Sync(Tracker("anilist", true)));
        Assert.False(known.SigningIn.ContainsKey("anilist"));
    }

    [Fact]
    public void AnExpiredTokenKeepsASignInAgainUnderWay()
    {
        var known = new Known();
        known.SignInStarted("mal", null);
        known.Take(new Event.Sync(Tracker("mal", true, expired: true)));
        Assert.True(known.SigningIn.ContainsKey("mal"));
    }

    [Fact]
    public void ACodeSignInEndsWhenTheCodeComesDown()
    {
        var known = new Known();
        known.SignInStarted("simkl", 3);
        known.Take(new Event.DeviceCode(null));
        Assert.False(known.SigningIn.ContainsKey("simkl"));
    }

    [Fact]
    public void SyncedIsKeptOnlyWithNothingWaitingAndNoFailure()
    {
        var known = new Known();
        known.Take(new Event.Sync(Tracker("anilist", true, outbox: 2, last: "pushed 2")));
        Assert.False(known.SyncedAt.ContainsKey("anilist"));
        known.Take(new Event.Sync(Tracker("anilist", true, last: "pulled", failed: new PullError("offline", 1))));
        Assert.False(known.SyncedAt.ContainsKey("anilist"));
        known.Take(new Event.Sync(Tracker("anilist", true, last: "pulled")));
        Assert.True(known.SyncedAt.ContainsKey("anilist"));
        known.Take(new Event.Sync(Tracker("anilist", false)));
        Assert.False(known.SyncedAt.ContainsKey("anilist"));
    }
}
