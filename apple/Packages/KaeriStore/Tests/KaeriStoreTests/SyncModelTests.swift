// What the sync model does with the engine's events: which cloud services it offers, how a status
// and a problem change what the screens show.

@testable import KaeriStore
import KaeriKit
import Testing

@MainActor
struct SyncModelTests {
    @Test func aServiceWithoutAClientIdIsHiddenAndOneThatNeedsAPhoneIsKept() {
        let sync = SyncModel()
        sync.apply(.syncStatus(SyncStatus(enabled: false, syncing: false, clouds: [
            SyncCloudView(service: .dropbox, way: .unavailable(reason: .noClientId), signedIn: false),
            SyncCloudView(service: .googleDrive, way: .unavailable(reason: .needsPhone), signedIn: false),
            SyncCloudView(service: .oneDrive, way: .sheet, signedIn: false),
        ])))
        #expect(sync.offered.map(\.service) == [.googleDrive, .oneDrive])
    }

    @Test func aFolderThatHoldsAnotherGroupOpensTheRestoreSheet() {
        let sync = SyncModel()
        sync.choose(.googleDrive, deviceName: "Kim’s Mac")
        sync.apply(.syncProblem(.groupExists))
        #expect(sync.sheet == .restore(.googleDrive))
    }

    /// The restore screen, as a folder that holds another group opens it.
    private static func restoring(_ clock: SteppedClock, sent: @escaping (Command) -> Void = { _ in }) -> SyncModel {
        let sync = Self.stepped(clock)
        sync.send = sent
        sync.addCloudFolder()
        sync.choose(.googleDrive, deviceName: "Kim’s Mac")
        sync.apply(.syncProblem(.groupExists))
        return sync
    }

    @Test func startingOverKeepsTheRestoreContentItsFirst600MsThenShowsEachStepAndTheKey() {
        let clock = SteppedClock()
        var sent: [Command] = []
        let sync = Self.restoring(clock) { sent.append($0) }
        #expect(sync.sheet == .restore(.googleDrive) && sync.cloudStep == nil)
        sync.confirmingStartOver = true
        sent = []
        sync.startOver(.googleDrive, deviceName: "Kim’s Mac")
        #expect(!sync.confirmingStartOver)
        #expect(sent == [.syncGroup(.clearFolderAndStart(deviceName: "Kim’s Mac", folder: SyncFolderSpec(kind: .googleDrive)))])
        #expect(sync.cloudStep == nil && sync.cloudCancelDimmed && sync.holdsSheet,
                "the restore content stays, with Cancel dimmed and the sheet held")
        sync.apply(.syncSignIn(service: .googleDrive, step: .clearing))
        Self.advance(sync, clock, 599)
        #expect(sync.cloudStep == nil, "work shows only past 600 ms from the tap")
        Self.advance(sync, clock, 1)
        #expect(sync.cloudStep == .clearing(.googleDrive))
        sync.apply(.syncSignIn(service: .googleDrive, step: .finishing))
        Self.advance(sync, clock, 600)
        #expect(sync.cloudStep == .settingUp(.googleDrive))
        sent = []
        sync.cancelCloudStep()
        #expect(sent.isEmpty && sync.sheet == .restore(.googleDrive), "Cancel can't stop it half way")
        sync.apply(.syncRecoveryKey("K7QM4XR9TB2HWN6CP3ZD8FLA"))
        sync.apply(.syncStatus(SyncStatus(enabled: true, syncing: false)))
        sync.apply(.syncSignIn(service: .googleDrive, step: nil))
        Self.advance(sync, clock, 400)
        #expect(sync.cloudStep == .key && sync.sheet == .restore(.googleDrive), "the same sheet becomes the key")
        #expect(sync.startedOver == .googleDrive, "the key step says sync started over")
        sync.keySaved()
        #expect(sync.sheet == nil && sync.cloudStep == nil && sync.startedOver == nil)
    }

    @Test func aQuickStartOverGoesFromTheRestoreContentStraightToTheKey() {
        let clock = SteppedClock()
        let sync = Self.restoring(clock)
        sync.startOver(.googleDrive, deviceName: "Kim’s Mac")
        sync.apply(.syncSignIn(service: .googleDrive, step: .clearing))
        sync.apply(.syncSignIn(service: .googleDrive, step: .finishing))
        sync.apply(.syncRecoveryKey("K7QM4XR9TB2HWN6CP3ZD8FLA"))
        sync.apply(.syncSignIn(service: .googleDrive, step: nil))
        #expect(sync.cloudStep == .key)
    }

    @Test func thePickerGoingAfterAStartOverBeganLeavesItsSteps() {
        let clock = SteppedClock()
        let sync = Self.restoring(clock)
        sync.startOver(.googleDrive, deviceName: "Kim’s Mac")
        sync.pickerClosed()
        sync.apply(.syncSignIn(service: .googleDrive, step: .clearing))
        Self.advance(sync, clock, 600)
        #expect(sync.cloudStep == .clearing(.googleDrive))
    }

    @Test func theSignInThatFoundTheOtherGroupEndingLateLeavesAStartOverOnTheRestoreScreen() {
        let clock = SteppedClock()
        let sync = Self.restoring(clock)
        sync.startOver(.googleDrive, deviceName: "Kim’s Mac")
        sync.apply(.syncSignIn(service: .googleDrive, step: nil))
        sync.apply(.syncSignIn(service: .googleDrive, step: .clearing))
        Self.advance(sync, clock, 600)
        #expect(sync.sheet == .restore(.googleDrive) && sync.cloudStep == .clearing(.googleDrive))
    }

    @Test func aStartOverThatStopsSaysWhyAndTryAgainSendsItAgain() {
        let clock = SteppedClock()
        var sent: [Command] = []
        let sync = Self.restoring(clock) { sent.append($0) }
        sync.startOver(.googleDrive, deviceName: "Kim’s Mac")
        sync.apply(.syncSignIn(service: .googleDrive, step: .clearing))
        Self.advance(sync, clock, 600)
        sync.apply(.syncProblem(.clearRefused))
        sync.apply(.syncStatus(SyncStatus(enabled: false, syncing: false)))
        sync.apply(.syncSignIn(service: .googleDrive, step: nil))
        Self.advance(sync, clock, 400)
        #expect(sync.cloudStep == .startOverFailed(.googleDrive, .clearRefused))
        #expect(sync.sheet == .restore(.googleDrive) && !sync.holdsSheet)
        sent = []
        sync.tryAgain(deviceName: "Kim’s Mac")
        #expect(sent == [.syncGroup(.clearFolderAndStart(deviceName: "Kim’s Mac", folder: SyncFolderSpec(kind: .googleDrive)))])
        #expect(sync.cloudCancelDimmed)
        sync.apply(.syncProblem(.unreachable))
        Self.advance(sync, clock, 600)
        #expect(sync.cloudStep == .startOverFailed(.googleDrive, .unreachable))
    }

    /// A start over whose sign-in the viewer cancels: the engine ends it with a problem, and
    /// "Deleting old sync data" gives way to the stop page with Try again. A contract test of the
    /// engine's events: the app needed no change for it.
    @Test(arguments: [SyncProblem.signInDenied(service: .googleDrive), .other("The sign-in was cancelled.")])
    func aStartOverWhoseSignInIsCancelledStopsWithTryAgain(problem: SyncProblem) {
        let clock = SteppedClock()
        var sent: [Command] = []
        let sync = Self.restoring(clock) { sent.append($0) }
        sync.startOver(.googleDrive, deviceName: "Kim’s Mac")
        sync.apply(.syncSignIn(service: .googleDrive, step: .sheet(url: "https://auth.example/start", callbackScheme: "kaeri")))
        Self.advance(sync, clock, 600)
        #expect(sync.cloudStep == .clearing(.googleDrive))
        // In the engine's order: the problem, the status `fail` says after it, and the sign-in's
        // end from `clear_and_start` once the start over is over.
        sync.apply(.syncProblem(problem))
        sync.apply(.syncStatus(SyncStatus(enabled: false, syncing: false)))
        sync.apply(.syncSignIn(service: .googleDrive, step: nil))
        Self.advance(sync, clock, 400)
        #expect(sync.cloudStep == .startOverFailed(.googleDrive, problem))
        #expect(sync.signIn == nil, "no sign-in sheet stays up")
        #expect(sync.sheet == .restore(.googleDrive) && !sync.holdsSheet && !sync.cloudCancelDimmed)
        sent = []
        sync.tryAgain(deviceName: "Kim’s Mac")
        #expect(sent == [.syncGroup(.clearFolderAndStart(deviceName: "Kim’s Mac", folder: SyncFolderSpec(kind: .googleDrive)))])
    }

    /// A start over waiting on its sign-in, its sheet swiped away, and another service picked:
    /// the engine ends the old sign-in for the newer one with SignInDenied for the old service
    /// and that sign-in's end. Neither is the new sheet's: it waits on its own page.
    @Test(arguments: [false, true])
    func anOldStartOversEndDoesNotEndASignInToAnotherService(oldEndFirst: Bool) {
        let clock = SteppedClock()
        let sync = Self.restoring(clock)
        sync.startOver(.googleDrive, deviceName: "Kim’s Mac")
        sync.apply(.syncSignIn(service: .googleDrive, step: .sheet(url: "https://auth.example/start", callbackScheme: "kaeri")))
        Self.advance(sync, clock, 600)
        sync.sheet = nil
        sync.restoreClosed()

        sync.addCloudFolder()
        sync.choose(.dropbox, deviceName: "Kim’s Mac")
        let page = SyncSignInStep.sheet(url: "https://box.example/start", callbackScheme: "kaeri")
        let oldEnd: [Event] = [
            .syncProblem(.signInDenied(service: .googleDrive)),
            .syncStatus(SyncStatus(enabled: false, syncing: false)),
            .syncSignIn(service: .googleDrive, step: nil),
        ]
        for event in oldEndFirst ? oldEnd + [.syncSignIn(service: .dropbox, step: page)] : [.syncSignIn(service: .dropbox, step: page)] + oldEnd {
            sync.apply(event)
        }
        Self.advance(sync, clock, 400)
        #expect(sync.sheet == .picker)
        #expect(sync.cloudStep == .waiting(.dropbox))
        #expect(sync.signIn == SyncSignInRequest(service: .dropbox, step: page), "the new page stays up")
        #expect(sync.problem == nil)

        // The new sign-in's own end still closes the sheet.
        sync.apply(.syncSignIn(service: .dropbox, step: nil))
        #expect(sync.sheet == nil)
    }

    /// The restore sheet swiped away while its start over waits on a sign-in: the sign-in is
    /// cancelled, so it doesn't wait on under a folder set up another way (a directory or WebDAV
    /// set-up doesn't end it). A start over past its sign-in sends nothing.
    @Test func swipingAwayAStartOverWaitingOnItsSignInCancelsTheSignIn() {
        let clock = SteppedClock()
        var sent: [Command] = []
        let sync = Self.restoring(clock) { sent.append($0) }
        sync.startOver(.googleDrive, deviceName: "Kim’s Mac")
        sync.apply(.syncSignIn(service: .googleDrive, step: .sheet(url: "https://auth.example/start", callbackScheme: "kaeri")))
        Self.advance(sync, clock, 600)
        sent = []
        sync.sheet = nil
        sync.restoreClosed()
        #expect(sent == [.cancelSyncSignIn])
        #expect(sync.signIn == nil)

        let past = Self.restoring(clock) { sent.append($0) }
        past.startOver(.googleDrive, deviceName: "Kim’s Mac")
        past.apply(.syncSignIn(service: .googleDrive, step: .clearing))
        Self.advance(past, clock, 600)
        sent = []
        past.sheet = nil
        past.restoreClosed()
        #expect(sent.isEmpty)
    }

    @Test func cancelOnAStartOverThatStoppedGoesBackToTheKeyFieldAndSendsNothing() {
        let clock = SteppedClock()
        var sent: [Command] = []
        let sync = Self.restoring(clock) { sent.append($0) }
        sync.restoreKey = "K7QM 4XR9"
        sync.startOver(.googleDrive, deviceName: "Kim’s Mac")
        sync.apply(.syncSignIn(service: .googleDrive, step: .clearing))
        Self.advance(sync, clock, 600)
        sync.apply(.syncProblem(.unreachable))
        Self.advance(sync, clock, 400)
        #expect(sync.cloudStep == .startOverFailed(.googleDrive, .unreachable))
        sent = []
        sync.cancelCloudStep()
        #expect(sent.isEmpty, "the engine changed nothing, so there is nothing to undo")
        #expect(sync.sheet == .restore(.googleDrive) && sync.cloudStep == nil,
                "the restore screen shows its field again, with Start over")
        #expect(sync.problem == nil && sync.startedOver == nil && !sync.cloudCancelDimmed && !sync.holdsSheet)
        #expect(sync.restoreKey == "K7QM 4XR9", "what was typed stays")
        sync.startOver(.googleDrive, deviceName: "Kim’s Mac")
        #expect(sent == [.syncGroup(.clearFolderAndStart(deviceName: "Kim’s Mac", folder: SyncFolderSpec(kind: .googleDrive)))],
                "Start over works again from the field")
    }

    @Test func enterNewKeyOpensTheRestoreScreenAndAJoinThatWorksClosesIt() {
        let sync = SyncModel()
        var sent: [Command] = []
        sync.send = { sent.append($0) }
        sync.apply(.syncProblem(.groupReplaced))
        sync.enterNewKey(.googleDrive)
        #expect(sync.sheet == .restore(.googleDrive) && sync.restoreKey.isEmpty)
        sync.join(.googleDrive, key: "K7QM4XR9TB2HWN6CP3ZD8FLA", deviceName: "Kim’s Mac")
        #expect(sent.last == .joinSync(deviceName: "Kim’s Mac", folder: SyncFolderSpec(kind: .googleDrive), recoveryKey: "K7QM4XR9TB2HWN6CP3ZD8FLA"))
        sync.apply(.syncStatus(SyncStatus(enabled: true, syncing: false)))
        sync.apply(.syncSignIn(service: .googleDrive, step: nil))
        #expect(sync.sheet == nil)
    }

    @Test func aWrongKeyKeepsTheRestoreScreen() {
        let sync = SyncModel()
        sync.enterNewKey(.googleDrive)
        sync.join(.googleDrive, key: "K7QM4XR9TB2HWN6CP3ZD8FLA", deviceName: "Kim’s Mac")
        sync.apply(.syncProblem(.wrongRecoveryKey))
        sync.apply(.syncSignIn(service: .googleDrive, step: nil))
        #expect(sync.sheet == .restore(.googleDrive) && sync.problem == .wrongRecoveryKey)
    }

    private static let page = SyncSignInStep.sheet(url: "https://accounts.example/auth", callbackScheme: "example.apps.123")

    /// A sync model whose cloud steps wait on `clock`, so a slow or busy machine changes nothing
    /// a test sees: a step shows only as the test moves the clock past its time.
    private static func stepped(_ clock: SteppedClock) -> SyncModel {
        SyncModel(now: { clock.now }, schedule: false)
    }

    /// Move the clock on and let the sheet catch up with it.
    private static func advance(_ sync: SyncModel, _ clock: SteppedClock, _ ms: Int64) {
        clock.advance(.milliseconds(ms))
        sync.refreshCloudStep()
    }

    @Test func aRefusalStaysInTheSheetThatWaitedAndTryAgainChoosesTheServiceAgain() {
        let clock = SteppedClock()
        let sync = Self.stepped(clock)
        var sent: [Command] = []
        sync.send = { sent.append($0) }
        sync.addCloudFolder()
        sync.choose(.googleDrive, deviceName: "Kim’s Mac")
        #expect(sync.cloudStep == .waiting(.googleDrive), "the wait shows at once on the tap")
        sync.apply(.syncSignIn(service: .googleDrive, step: Self.page))
        // The engine says the problem, then the status, then that the sign-in is over.
        sync.apply(.syncProblem(.signInDenied(service: .googleDrive)))
        sync.apply(.syncStatus(SyncStatus(enabled: false, syncing: false)))
        sync.apply(.syncSignIn(service: .googleDrive, step: nil))
        Self.advance(sync, clock, 399)
        #expect(sync.cloudStep == .waiting(.googleDrive), "the wait keeps its 400 ms")
        Self.advance(sync, clock, 1)
        #expect(sync.cloudStep == .failed(.googleDrive, .signInDenied(service: .googleDrive), folder: false))
        #expect(sync.sheet == .picker, "the sheet stays open to say it")

        sent = []
        sync.tryAgain(deviceName: "Kim’s Mac")
        #expect(sync.cloudStep == .waiting(.googleDrive))
        #expect(sent == [.startSync(deviceName: "Kim’s Mac", folder: SyncFolderSpec(kind: .googleDrive))])
    }

    @Test func aQuickSetUpGoesFromTheWaitStraightToTheKeyInTheSameSheet() {
        let clock = SteppedClock()
        let sync = Self.stepped(clock)
        sync.addCloudFolder()
        sync.choose(.googleDrive, deviceName: "Kim’s Mac")
        sync.apply(.syncSignIn(service: .googleDrive, step: Self.page))
        sync.signInReturned(.googleDrive)
        sync.apply(.syncSignIn(service: .googleDrive, step: .finishing))
        sync.apply(.syncRecoveryKey("K7QM4XR9TB2HWN6CP3ZD8FLA"))
        sync.apply(.syncSignIn(service: .googleDrive, step: nil))
        Self.advance(sync, clock, 399)
        #expect(sync.cloudStep == .waiting(.googleDrive), "the wait keeps its 400 ms")
        Self.advance(sync, clock, 1)
        #expect(sync.cloudStep == .key, "connecting and setting up never showed")
        #expect(sync.sheet == .picker && sync.holdsSheet)
        sync.keySaved()
        #expect(sync.sheet == nil && sync.cloudStep == nil && sync.recoveryKey == nil)
    }

    @Test func aSlowFolderShowsSettingUpAndCannotBeCancelled() {
        let clock = SteppedClock()
        let sync = Self.stepped(clock)
        var sent: [Command] = []
        sync.send = { sent.append($0) }
        sync.addCloudFolder()
        sync.choose(.dropbox, deviceName: "Kim’s Mac")
        sync.apply(.syncSignIn(service: .dropbox, step: .finishing))
        Self.advance(sync, clock, 599)
        #expect(sync.cloudStep == .waiting(.dropbox), "setting up waits 600 ms before it shows")
        Self.advance(sync, clock, 1)
        #expect(sync.cloudStep == .settingUp(.dropbox))
        sent = []
        sync.cancelCloudStep()
        #expect(sent.isEmpty && sync.cloudStep == .settingUp(.dropbox) && sync.sheet == .picker)
        sync.apply(.syncProblem(.unreachable))
        Self.advance(sync, clock, 399)
        #expect(sync.cloudStep == .settingUp(.dropbox), "setting up keeps its 400 ms")
        Self.advance(sync, clock, 1)
        #expect(sync.cloudStep == .failed(.dropbox, .unreachable, folder: true))
    }

    @Test func cancellingTheWaitGoesBackToTheListAndTheEndThatFollowsLeavesItOpen() {
        let sync = SyncModel()
        var sent: [Command] = []
        sync.send = { sent.append($0) }
        sync.addCloudFolder()
        sync.choose(.oneDrive, deviceName: "Kim’s Mac")
        sync.apply(.syncSignIn(service: .oneDrive, step: Self.page))
        sync.cancelCloudStep()
        #expect(sync.cloudStep == nil && sync.sheet == .picker)
        #expect(sent.last == .cancelSyncSignIn)
        sync.apply(.syncSignIn(service: .oneDrive, step: nil))
        #expect(sync.sheet == .picker)
    }

    @Test func anotherServiceMovesTheFolderAndTheSheetClosesWhenItEnds() {
        let sync = SyncModel()
        var sent: [Command] = []
        sync.send = { sent.append($0) }
        sync.useAnotherService()
        #expect(sync.switching && sync.sheet == .picker)
        sync.choose(.dropbox, deviceName: "Kim’s Mac")
        #expect(sent == [.syncGroup(.changeSyncFolder(folder: SyncFolderSpec(kind: .dropbox)))])
        sync.apply(.syncSignIn(service: .dropbox, step: .finishing))
        sync.apply(.syncSignIn(service: .dropbox, step: nil))
        #expect(sync.sheet == nil && sync.cloudStep == nil)
    }

    @Test func removingTheFolderChangesItToNone() {
        let sync = SyncModel()
        var sent: [Command] = []
        sync.send = { sent.append($0) }
        sync.removingFolder = true
        sync.removeFolder()
        #expect(!sync.removingFolder)
        #expect(sent == [.syncGroup(.changeSyncFolder(folder: nil))])
    }

    @Test func syncOnAloneWithoutAFolderReadsAsOff() {
        let sync = SyncModel()
        sync.apply(.syncStatus(SyncStatus(enabled: true, deviceName: "Kim’s Mac", devices: [
            SyncDeviceView(id: "me", name: "Kim’s Mac", thisDevice: true, lastSeen: 0),
        ], syncing: false)))
        #expect(sync.enabled && !sync.inUse)
        #expect(sync.rowState == .off)
    }

    @Test func aStagedStatusIsNotReplacedByTheEngine() {
        let sync = SyncModel()
        sync.staged = true
        sync.stage(status: SyncStatus(enabled: true, syncing: false))
        sync.apply(.syncStatus(SyncStatus(enabled: false, syncing: false)))
        #expect(sync.enabled)
    }

    @Test func theKeySheetOpensWithTheKeyAndForgetsItWhenDone() {
        let sync = SyncModel()
        sync.apply(.syncRecoveryKey("K7QM4XR9TB2HWN6CP3ZD8FLA"))
        #expect(sync.sheet == .recoveryKey)
        sync.keySaved()
        #expect(sync.recoveryKey == nil && sync.sheet == nil)
    }

    @Test func aTypedCodeIsSentAsPairWithCodeAndShowsTheTryUnderWay() {
        let sync = SyncModel()
        var sent: [Command] = []
        sync.send = { sent.append($0) }
        sync.pairWithCode("042917", deviceName: "Kim’s Mac")
        #expect(sync.pair == .working)
        #expect(sent == [.syncGroup(.pairWithCode(deviceName: "Kim’s Mac", code: "042917"))])
    }

    @Test func aWrongCodeNamesTheDeviceThatTurnedItDownAndNotFoundDoesNot() {
        let sync = SyncModel()
        sync.pairWithCode("042917", deviceName: "Kim’s Mac")
        sync.apply(.syncPairFailed(problem: .wrongCode, device: "Kim’s iPhone"))
        #expect(sync.pair == .failed(.code))
        #expect(sync.pairFailedDevice == "Kim’s iPhone")
        sync.apply(.syncProblem(.unreachable))
        #expect(sync.pair == .failed(.code))
        sync.pairWithCode("042917", deviceName: "Kim’s Mac")
        #expect(sync.pairFailedDevice == nil)
        sync.apply(.syncPairFailed(problem: .notFound, device: nil))
        #expect(sync.pair == .failed(.notFound))
    }

    @Test func closingTheCodeSheetSendsPairStopAndForgetsTheCode() {
        let sync = SyncModel()
        var sent: [Command] = []
        sync.send = { sent.append($0) }
        sync.apply(.syncInvite(code: "042917", port: 47_812, seconds: 120))
        #expect(sync.invite != nil)
        sync.pairSheetClosed()
        #expect(sync.invite == nil)
        #expect(sent == [.pairStop])
    }

    @Test func renamingSendsTheTrimmedNameAndIgnoresAnEmptyOne() {
        let sync = SyncModel()
        var sent: [Command] = []
        sync.send = { sent.append($0) }
        sync.rename("   ")
        #expect(sent.isEmpty)
        sync.rename("  Kim’s Mac mini ")
        #expect(sent == [.syncGroup(.renameDevice(name: "Kim’s Mac mini"))])
        #expect(sync.deviceName == "Kim’s Mac mini")
    }

    @Test func joiningStoresThroughAPairedDeviceSendsItsAddressesAndTheNextPairingAsksWithoutOne() {
        let sync = SyncModel()
        var sent: [Command] = []
        sync.send = { sent.append($0) }
        sync.joinStores(from: nil)
        sync.joinStores(from: "Kitchen iPad", ["store.example"])
        #expect(sent == [
            .syncGroup(.joinStoresFrom(device: nil, stores: [], address: nil)),
            .syncGroup(.joinStoresFrom(device: "Kitchen iPad", stores: ["store.example"], address: nil)),
        ])
    }

    @Test func eachStoreProblemHasItsOwnLineNamingTheStoreAndTheDevice() {
        let lines = [SyncStoreProblem.offline, .refused, .notAllowed].map { SyncWords.storeProblem($0, store: "Hotaru", device: "Kitchen iPad") }
        #expect(Set(lines).count == 3)
        #expect(lines.allSatisfy { $0.contains("Hotaru") })
        #expect(lines[0].contains("Kitchen iPad") && lines[2].contains("Kitchen iPad"))
    }

    @Test func theSwitchesSendTheDevicesIdAndTheNewValue() {
        let sync = SyncModel()
        var sent: [Command] = []
        sync.send = { sent.append($0) }
        let tv = SyncDeviceView(id: "tv", name: "Living room TV", thisDevice: false, remoteKey: "ab12")
        sync.setSync(tv, on: false)
        sync.setRemote(tv, on: false)
        #expect(sent == [
            .syncGroup(.setDeviceSync(device: "tv", on: false)),
            .syncGroup(.setDeviceRemote(device: "tv", on: false)),
        ])
    }

    @Test func theRemoteKeysOfTVsWhoseRemoteIsOffAreCollected() {
        let sync = SyncModel()
        sync.apply(.syncStatus(SyncStatus(enabled: true, devices: [
            SyncDeviceView(id: "a", name: "Living room TV", thisDevice: false, remoteKey: "ab12", remoteOff: true),
            SyncDeviceView(id: "b", name: "Den TV", thisDevice: false, remoteKey: "cd34"),
            SyncDeviceView(id: "c", name: "Kim’s iPhone", thisDevice: false),
        ], syncing: false)))
        #expect(sync.remoteOff == ["ab12"])
    }

    @Test func aPausedDeviceKeepsItsRowAndASyncPassIsWorded() {
        let sync = SyncModel()
        sync.apply(.syncStatus(SyncStatus(enabled: true, devices: [
            SyncDeviceView(id: "me", name: "Kim’s Mac", thisDevice: true),
            SyncDeviceView(id: "b", name: "Kitchen iPad", thisDevice: false, paused: true),
        ], syncing: false)))
        #expect(sync.others.map(\.paused) == [true])
        #expect(sync.syncingPartner == "Kitchen iPad")
    }
}
