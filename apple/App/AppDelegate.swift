// What the app does at launch and at quit, around the store.

import KaeriDesign
import KaeriKit
import KaeriPlayerUI
import KaeriStore
import KaeriStrings
import KaeriUI
import Foundation
import Observation
#if os(macOS)
import AppKit
#else
import UIKit
#endif

@MainActor
final class AppDelegate: NSObject {
    let store: AppStore
    /// Crash reports, only while Settings has saving on.
    private var crashCollection: CrashCollection?
    let navigator = Navigator()
    /// The player the app hosts for the engine, fed the store's playback events.
    let player: PlayerModel
    /// Where the app is and the network the device uses, told to the engine.
    let phases: SystemPhases
    /// What the device says of itself, told to the engine for when trailers may play.
    private let device: DeviceWatch
    private var started = false
    /// Spotlight's titles, kept the shelf's once the engine is up.
    private var spotlight: SpotlightIndexer?
    /// New-episode notifications: the centre, their actions, the background refresh.
    private(set) var notices: AppNotifications!
    /// The Fixtures app's directory for this launch, removed at quit.
    private var temporary: URL?
    /// The episode playing, handed off to your other devices; it pauses here when one takes it.
    private let playing: PlayingActivity
    /// Now Playing and the remote commands for a TV this device casts to or drives, while its own
    /// player is down: the media keys on the Mac, the Lock Screen on iPhone and iPad.
    private let tvNowPlaying: TVNowPlaying

    override init() {
        let store = AppStore()
        self.store = store
        #if FIXTURES
        // `-KaeriStillAt <seconds>`: a still shot, on the engine's still clock.
        let time = Timekeeper.stillFromLaunch() ?? .wall
        #else
        let time = Timekeeper.wall
        #endif
        let player = PlayerModel(send: { [weak store] command in store?.send(command) }, time: time)
        self.player = player
        player.discussionHost = DiscussionHost(
            enabled: { [weak store] in store?.discussionsOn ?? false },
            count: { [weak store] key in store?.discussion.count(key.media, episode: key.episode) },
            open: { [weak store] key in store?.discussion.show(key) })
        phases = SystemPhases(
            send: { [weak store] command in store?.send(command) },
            playing: { [weak player] in player.map { $0.isPresented && !$0.paused } ?? false },
            downloading: { [weak store] in store?.continued.stage == .running })
        device = DeviceWatch(send: { [weak store] command in store?.send(command) })
        playing = player.playingActivity { [weak store] id in store?.titles[id]?.showTitle }
        // The art: the episode's still, else the show's banner or cover, as the cast's mini has it.
        let art = NowPlayingArt(
            url: { [weak store] id, still in
                still ?? id.flatMap { store?.titles[$0] }.flatMap { $0.bannerUrl ?? $0.coverUrl }
            },
            image: { [weak store] url in store?.artwork?.image(url) },
            fetch: { [weak store] url in await store?.artwork?.show(url, maxPixelSize: 1024) })
        tvNowPlaying = TVNowPlaying(tv: store.tv, player: player, art: art) { [weak store] in
            store?.privacy.holds(show: $0) ?? false
        }
        super.init()
        player.skipFindPause = { [weak store] in store?.settings.pausedOverride ?? store?.settings.view?.skipFindPaused }
        #if FIXTURES
        // `-KaeriSkipPause low-power|storage`: a shot of finding paused, whatever the device says.
        let arguments = ProcessInfo.processInfo.arguments
        if let at = arguments.firstIndex(of: "-KaeriSkipPause"), arguments.indices.contains(at + 1) {
            store.settings.pausedOverride = arguments[at + 1] == "storage" ? .storage : .lowPower
        }
        #endif
        store.onPlayback = { [weak player = self.player] event in player?.apply(event) }
        store.playerTakesPlay = { [weak player = self.player] command in player?.playAsked(command) ?? false }
        // Play on TV from the player: the TV picker over it, and the player closed once the TV
        // plays the episode.
        player.playOnTVHandler = { [weak store] request in store?.tv.offer(request) }
        store.playerSays = { [weak player] text, kind in player?.say(text, kind: kind) }
        #if os(iOS)
        // The playback's Live Activity, told what plays as Now Playing is, and its Play and Pause.
        player.onLiveActivity = { [weak store] playing in store?.playbackChanged(playing) }
        store.playbackActivity.takeControls(
            play: { [weak player = self.player] in if player?.paused == true { player?.togglePause() } },
            pause: { [weak player = self.player] in player?.pause() })
        #endif
        store.tv.handedOff = { [weak player = self.player, weak store] in
            player?.viewerClosed()
            #if os(iOS)
            // The card sits on the player's cover, so it leaves with it, in one animation, rather
            // than going down with the cover and coming up again over the window. The
            // now-playing bar leads back to it.
            store?.tv.sheetClosed()
            #endif
        }
        // The App Intents reach the app here, from its first moment: an intent can be what
        // launched it, before any window has started the engine.
        let intents = IntentsBridge.shared
        intents.store = store
        intents.navigator = navigator
        intents.start = { [weak self] in Task { await self?.start() } }
        #if !FIXTURES
        // The Fixtures app's home is made at its start, a new one every launch.
        intents.shelfFile = Shelf.file(in: EngineHome.resolve())
        #endif
        notices = AppNotifications(
            store: store,
            navigator: navigator,
            storeStarted: { [weak self] in self?.started ?? false },
            backgroundLaunch: { Self.backgroundLaunch() }
        )
        // Before launch ends, as the system asks of a notification's delegate and the background
        // task's handler.
        notices.launch()
        #if os(iOS)
        // Downloads go on after the app leaves, in the system's window for them. What the window
        // means for the engine, SystemPhases says, with the scene and the player: one teller of
        // where the app is, so a window opening or closing away is said there.
        store.continued.playing = { [weak player = self.player] in
            guard let player else { return false }
            return player.isPresented && !player.paused
        }
        store.continued.send = { [weak phases = self.phases] _ in phases?.downloadsWindowChanged() }
        BackgroundDownloads.install(in: store)
        #endif
        #if os(macOS)
        // The Mac updates in place, when the viewer presses Update (MacUpdater). The Fixtures
        // app goes through the steps and installs nothing.
        #if FIXTURES
        store.updates.installer = RehearsedInstaller()
        #else
        store.updates.installer = MacUpdater()
        #endif
        #endif
        crashCollection = CrashCollection(store: store)
        store.onProfileSwitch = { [weak self] id in self?.enterProfile(id) }
        player.openSubtitleSettings = { [weak player, weak navigator] in
            player?.viewerClosed()
            navigator?.openSettings(.playback)
        }
        player.openFixMatch = { [weak player, weak navigator] id in
            player?.viewerClosed()
            navigator?.matchPicker = MatchPickerRequest(id: id, fromMenu: false)
        }
        player.openPluginStores = { [weak player, weak navigator] in
            player?.viewerClosed()
            navigator?.open(.pluginStores)
        }
        player.openDownloads = { [weak player, weak navigator] in
            player?.viewerClosed()
            #if os(iOS)
            navigator?.showDownloads(compact: UIDevice.current.userInterfaceIdiom == .phone)
            #else
            navigator?.showDownloads(compact: false)
            #endif
        }
        watchPlaying()
    }

    /// Another profile: the engine stops, then the app starts again in it, so nothing of the
    /// old profile stays in memory. The Mac opens a new instance; an iPhone or iPad closes and
    /// opens on the next launch, in the profile chosen.
    private func enterProfile(_ id: String) {
        UserDefaults.standard.set(id, forKey: "profileToEnter")
        Task { @MainActor in
            await store.shutdown(within: .seconds(3))
            #if os(macOS)
            let configuration = NSWorkspace.OpenConfiguration()
            configuration.createsNewApplicationInstance = true
            NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: configuration) { _, _ in
                DispatchQueue.main.async { NSApp.terminate(nil) }
            }
            #else
            exit(0)
            #endif
        }
    }

    /// In the background, what waits follows whether the player plays: watched here rather than
    /// by a view, which the system does not update while the app is away.
    private func watchPlaying() {
        withObservationTracking {
            _ = player.isPresented
            _ = player.paused
        } onChange: { [weak self] in
            Task { @MainActor in
                self?.phases.playingChanged()
                self?.watchPlaying()
            }
        }
    }

    /// The engine a background refresh or a notification's Mark watched starts when the app has
    /// none running: the app's own, on its own directories and keychain. None for the Fixtures
    /// app, whose engine lives only as long as its window.
    static func backgroundLaunch() -> (EngineLaunch, AppHost)? {
        #if FIXTURES
        return nil
        #else
        return (EngineLaunch.app(platform: platform), AppHost(secrets: KeychainSecrets(), open: open))
        #endif
    }

    #if FIXTURES && os(macOS)
    /// The main window in full screen, and the move there finished.
    static func enterFullScreen() async {
        guard let window = NSApp.windows.first(where: { $0.isVisible && $0.canBecomeMain }) else { return }
        if !window.styleMask.contains(.fullScreen) { window.toggleFullScreen(nil) }
        let deadline = ContinuousClock.now + .seconds(10)
        while !window.styleMask.contains(.fullScreen), ContinuousClock.now < deadline {
            try? await Task.sleep(for: .milliseconds(50))
        }
        try? await Task.sleep(for: .milliseconds(1500))
    }
    #endif

    /// Start the engine, once, however many windows ask.
    func start() async {
        guard !started else { return }
        started = true
        // Said from the start, queued for the engine until it is up.
        phases.watchNetwork()
        device.start()
        // An engine a background refresh started stops first: one engine on the files at a time.
        await notices.yieldBackgroundEngine()
        #if FIXTURES
        TrailerStandIn.install()
        let (launch, temporary) = EngineLaunch.fixtures(platform: Self.platform)
        self.temporary = temporary
        // The testing engine keeps tokens in files of its own; nothing reaches the keychain.
        let secrets: any SecretBackend = MemorySecrets()
        #else
        var launch = EngineLaunch.app(platform: Self.platform)
        // The profile a switch chose, used once; after it the engine remembers the last in use.
        launch.profile = UserDefaults.standard.string(forKey: "profileToEnter")
        UserDefaults.standard.removeObject(forKey: "profileToEnter")
        let secrets: any SecretBackend = KeychainSecrets()
        #endif
        await store.start(launch, host: AppHost(secrets: secrets, open: Self.open))
        if store.phase == .running {
            // The Fixtures app's titles go under its own domain, and its shelf in its own home.
            let spotlight = SpotlightIndexer(store: store, file: Shelf.file(in: launch.home))
            // The titles "Open … in Kaeri" is offered for follow the shelf.
            spotlight.onUpdate = { KaeriShortcuts.updateAppShortcutParameters() }
            spotlight.start()
            self.spotlight = spotlight
            IntentsBridge.shared.shelfFile = Shelf.file(in: launch.home)
        }
        #if FIXTURES
        store.applyWatchedArgument()
        store.applyDelayArguments()
        #endif
        // What apple/scripts/shots.sh waits for before it takes a screenshot, flushed because
        // the Simulator writes the app's output to a file, which would hold it back.
        var ready = await store.settle()
        #if FIXTURES
        if store.applyGoOfflineArgument() { ready = await store.settle() }
        #endif
        store.applyShowcase()
        #if FIXTURES
        // A launch sheet whose row the showcase puts up (sheet=proxy) opens only once it is
        // there: wait for the sheet to be taken, and for it to slide in.
        if navigator.launchSheet != nil {
            let deadline = ContinuousClock.now + .seconds(3)
            while navigator.launchSheet != nil, ContinuousClock.now < deadline {
                try? await Task.sleep(for: .milliseconds(50))
            }
            try? await Task.sleep(for: .milliseconds(600))
        }
        #endif
        // The week's notifications, scheduled, when there are any to schedule.
        await store.notifications.refreshPermission()
        if store.wantsWeek { store.refreshNotices() }
        #if FIXTURES
        // A screenshot of the player: play the Playing scene's episode to the state named.
        if let shot = PlayerShot.named(in: ProcessInfo.processInfo.arguments) {
            ready = await player.stage(shot, store: store)
        }
        #if os(macOS)
        // `-KaeriFullScreen before|after`: the main window in full screen before the reader
        // scene's book opens, or after it has.
        let fullScreen = ProcessInfo.processInfo.arguments.firstIndex(of: "-KaeriFullScreen").flatMap {
            ProcessInfo.processInfo.arguments.indices.contains($0 + 1) ? ProcessInfo.processInfo.arguments[$0 + 1] : nil
        }
        if fullScreen == "before" { await Self.enterFullScreen() }
        #endif
        // A screenshot of the reader: the reading scene's work, open with its pages in.
        if ReaderModel.shotWork(arguments: ProcessInfo.processInfo.arguments) != nil {
            ready = await store.reader.stage() && ready
        }
        #if os(macOS)
        if fullScreen == "after" { await Self.enterFullScreen() }
        // `-KaeriLeaveFullScreen <seconds>`: out of full screen again that long after the shot.
        if let at = ProcessInfo.processInfo.arguments.firstIndex(of: "-KaeriLeaveFullScreen"),
           ProcessInfo.processInfo.arguments.indices.contains(at + 1),
           let seconds = Double(ProcessInfo.processInfo.arguments[at + 1]) {
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(seconds))
                guard let window = NSApp.windows.first(where: { $0.styleMask.contains(.fullScreen) }) else { return }
                window.toggleFullScreen(nil)
                while window.styleMask.contains(.fullScreen) { try? await Task.sleep(for: .milliseconds(50)) }
                try? await Task.sleep(for: .milliseconds(1200))
                print("KAERI_LEFT_FULL_SCREEN")
                fflush(stdout)
            }
        }
        #endif
        // A screenshot of Play on TV: the scene the arguments name, on screen.
        if let scene = TVScene.named() {
            ready = await store.tv.reached(scene) && ready
        }
        // A screenshot of sync: the state the arguments name, on screen.
        if let scene = SyncScene.named() {
            ready = await store.sync.stage(scene, store: store) && ready
        }
        // A screenshot of private mode: on, with its notice, or a title always private.
        if let scene = PrivateScene.named() { await store.stage(scene) }
        // A screenshot of a prelaunch state: what came in, the demo, or the first-run join.
        if let scene = PrelaunchScene.named() {
            store.cameIn.stage(scene)
            store.sync.stage(prelaunch: scene)
            if !scene.isJoin, !scene.isProgressLine { store.stagePrelaunchSources(scene) }
            store.stagePrelaunchLine(scene)
            store.playPrelaunchRow(scene)
        }
        // A screenshot of casting: the scene the arguments name, on screen.
        if let scene = CastScene.named() {
            ready = await store.tv.cast.reached(scene, tv: store.tv) && ready
        }
        // A name chosen first, for Settings' set state and the rooms after it.
        await RoomNameStage.apply(store)
        // A screenshot of the room: its scene around a Fixtures episode.
        if let scene = RoomScene.named() {
            ready = await player.stage(scene, store: store) && ready
        }
        // A screenshot of a missing episode: Check again pressed, and its answer in.
        ready = await store.stageCheckAgain() && ready
        #endif
        if ready {
            print("KAERI_READY")
            fflush(stdout)
        }
        #if FIXTURES
        // `-KaeriDrive <folder>`: the cross-device room session's verbs (apple/scripts/session-drive.sh).
        let engineHome = EngineHome.overrideRoot(
            environment: ProcessInfo.processInfo.environment, arguments: ProcessInfo.processInfo.arguments
        ) ?? temporary
        SessionDrive.start(store: store, player: player, home: engineHome)
        #endif
        #if FIXTURES
        // `-KaeriSkipPauseFlip`: Low Power Mode on at 0.8 s and off at 3.8 s, from 1.5 s after the
        // scene is ready, for the recording of the paused line (motion E).
        if ProcessInfo.processInfo.arguments.contains("-KaeriSkipPauseFlip") {
            try? await Task.sleep(for: .seconds(2.3))
            store.settings.pausedOverride = .lowPower
            try? await Task.sleep(for: .seconds(3))
            store.settings.pausedOverride = nil
        }
        #endif
        #if FIXTURES && os(macOS)
        // The Mac feature video's Home sequence: see VideoHomeSequence.
        if let file = VideoHomeSequence.marksFile() {
            await VideoHomeSequence.run(file: file, navigator: navigator, store: store)
        }
        #endif
        #if FIXTURES
        // apple/scripts/pip-check.sh: back out of Picture in Picture once in it, however it got
        // there (the shot's toggle, or going home while it plays).
        let arguments = ProcessInfo.processInfo.arguments
        if let index = arguments.firstIndex(of: "-KaeriPictureInPictureReturn"),
            arguments.indices.contains(index + 1), let seconds = Int(arguments[index + 1])
        {
            let returned = await player.returnFromPictureInPicture(within: seconds)
            print("KAERI_PIP_RETURNED \(returned)")
            fflush(stdout)
        }
        #endif
        // A transition for the motion audit's recordings, two seconds after the screen is up.
        if let motion = MotionDemo.from() {
            await motion.prelude(navigator: navigator, store: store)
            try? await Task.sleep(for: .seconds(2))
            print("KAERI_MOTION")
            fflush(stdout)
            motion.run(navigator: navigator, store: store)
        }
        #if FIXTURES
        // What the screens cost against AniList's rate limit, step by step.
        if RequestAudit.requested {
            await RequestAudit.run(navigator: navigator, store: store)
        }
        #endif
    }

    private func quit() {
        store.shutdown()
        if let temporary { try? FileManager.default.removeItem(at: temporary) }
    }

    /// This device, as the engine is told it.
    static var platform: FfiPlatform {
        #if os(macOS)
        .macOs
        #else
        UIDevice.current.userInterfaceIdiom == .pad ? .ipadOs : .ios
        #endif
    }

    /// Open a link in the browser or the app for it. Called on the engine's threads.
    nonisolated static func open(_ url: URL) -> Bool {
        #if os(macOS)
        return NSWorkspace.shared.open(url)
        #else
        Task { @MainActor in UIApplication.shared.open(url) }
        return true
        #endif
    }
}

#if os(macOS)
extension AppDelegate: NSApplicationDelegate {
    /// No window tabs: ⌘T is the calendar's Go to Today. View › Enter Full Screen is the app's
    /// own item (`WindowFullScreenItem`), so AppKit adds no second one.
    func applicationWillFinishLaunching(_ notification: Notification) {
        NSWindow.allowsAutomaticWindowTabbing = false
        UserDefaults.standard.register(defaults: ["NSFullScreenMenuItemEverywhere": false])
    }

    /// The main window on screen once the app has launched, as a Mac app opens with its window:
    /// never the menu bar alone.
    func applicationDidFinishLaunching(_ notification: Notification) {
        DispatchQueue.main.async { [weak self] in self?.showMainWindowIfNone() }
        // ⌘Q's Leave, asked over the player: the room is left, then the app quits.
        store.room.quits = { NSApp.terminate(nil) }
    }

    /// The Dock icon clicked, or the app opened again from the Finder, with no window up: the
    /// main window again.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if !hasVisibleWindows { MainWindow.open?() }
        return true
    }

    private func showMainWindowIfNone() {
        // A launch hidden stays hidden; showing the app shows its window.
        guard !NSApp.isHidden else { return }
        guard !NSApp.windows.contains(where: { $0.isVisible && $0.canBecomeMain }) else { return }
        MainWindow.open?()
    }

    /// Hidden, minimised or covered, the tracker pull rests, and it pulls once when a window is
    /// on screen again. Nothing else waits.
    func applicationDidChangeOcclusionState(_ notification: Notification) {
        phases.windowsVisible(NSApp.occlusionState.contains(.visible))
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        // In a room, quitting leaves it: asked over the player as ⌘W is, or in an alert when the
        // room is kept with the player closed. The others keep watching either way.
        if store.room.asksBeforeQuitting() {
            NSApp.activate()
            return .terminateCancel
        }
        if store.room.asksInAlertBeforeQuitting {
            let alert = NSAlert()
            alert.messageText = RoomCopy.leaveTheRoom
            alert.informativeText = RoomCopy.othersKeepWatching
            alert.addButton(withTitle: RoomCopy.leave)
            alert.addButton(withTitle: RoomCopy.cancel)
            NSApp.activate()
            guard alert.runModal() == .alertFirstButtonReturn else { return .terminateCancel }
            store.room.leaveToQuit()
        }
        if store.tv.cast.connected {
            // This Mac serves the episode: quitting ends it on the TV, so it asks first.
            let name = store.tv.cast.heldName
            let alert = NSAlert()
            alert.messageText = L.castQuitTitle(name: name)
            alert.informativeText = L.castQuitBody(name: name)
            alert.addButton(withTitle: L.castQuitAction)
            alert.addButton(withTitle: L.actionCancel)
            // Quit from the Dock leaves another app in front: the question comes forward with
            // the app, rather than waiting unseen behind it.
            NSApp.activate()
            guard alert.runModal() == .alertFirstButtonReturn else { return .terminateCancel }
            store.tv.cast.disconnect()
        }
        guard store.hasEngine else { return .terminateNow }
        // The windows go first and the engine winds down off the main thread, for at most four
        // seconds, so quitting does not look like a hang.
        for window in NSApp.windows { window.orderOut(nil) }
        Task { @MainActor in
            await store.shutdown(within: .seconds(4))
            NSApp.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }

    func applicationWillTerminate(_ notification: Notification) {
        quit()
    }
}
#else
extension AppDelegate: UIApplicationDelegate {
    func applicationWillTerminate(_ application: UIApplication) {
        quit()
    }

    /// Which way the iPhone may turn, from what covers the app.
    func application(
        _ application: UIApplication, supportedInterfaceOrientationsFor window: UIWindow?
    ) -> UIInterfaceOrientationMask {
        PhoneOrientation.mask
    }
}
#endif
