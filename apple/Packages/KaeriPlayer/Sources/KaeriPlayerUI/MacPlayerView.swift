// The Mac's player, in the main window (M4): the MacPlayer board, its keys and its pointer. The
// video fills the window's content where the sidebar, the toolbar and the list were, and Back
// returns to the title page.

#if os(macOS)
import KaeriDesign
import KaeriKit
import KaeriPlayer
import KaeriStore
import KaeriStrings
import AppKit
import SwiftUI

/// The player in the main window. The controls fade in on pointer movement or a key, and out 2 s
/// after (M5), never while the pointer is over the bar, while scrubbing or while a menu is open.
/// It grows out of the banner the play started from, and shrinks back into it on Back.
public struct MacPlayerView: View {
    let model: PlayerModel
    @State private var panel: Panel?
    /// The Episodes and Sources panel at the trailing edge, and its tab.
    @State private var sidePanel = false
    @State private var sideTab: PanelTab = .episodes
    /// Whether the Subtitles and audio panel's Style submenu is open beside it.
    @State private var styleOpen = false
    @State private var overBar = false
    @State private var window: NSWindow?
    @State private var height: CGFloat = 0
    /// How the main window looked before the player took it over, to give it back.
    @State private var saved: SavedWindow?
    /// On the way back to browsing: out of the player's full screen first, before the player
    /// shrinks into its banner.
    @State private var leavingFullScreen = false
    /// Grown to the window from the banner; false while it is the banner's size.
    @State private var grown = false
    /// How far below the top the top bar starts: in full screen, under the strip where macOS
    /// keeps the title bar to slide in with the menu bar (`revealStrip`).
    @State private var topInset: CGFloat = 0
    /// The top bar's control under the pointer, as the title bar strip says it: where the
    /// controls' own hover cannot see it.
    @State private var pointed: String?
    /// The episode under the pointer in the Episodes panel.
    @State private var pointedEpisode: String?
    /// The episode Go to episode asks the Episodes panel to scroll to.
    @State private var landedEpisode: String?
    /// The episode whose row has the keyboard's focus in the Episodes panel.
    @State private var focusedEpisode: String?
    /// The room's column has faded in at its place (the player-to-room morph).
    @State private var columnIn = false
    /// The full screen strip's 8 s after any change.
    @State private var stripFresh = false
    @State private var stripTask: Task<Void, Never>?
    /// Full screen has settled: the column has folded away and the strip holds the room.
    @State private var settledFull = false
    /// How much the room's column grew the window by, to give back.
    @State private var grewBy: CGFloat = 0
    /// Where the panels over the video are, which take the scroll wheel from the player.
    @State private var wheelStops: [CGRect] = []
    @FocusState private var focused: Bool
    @Environment(AppStore.self) private var store
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
    /// Reduce Motion, or `KAERI_REDUCE_MOTION=1` for a recording of its variant.
    private var reduceMotion: Bool {
        systemReduceMotion || ProcessInfo.processInfo.environment["KAERI_REDUCE_MOTION"] == "1"
    }
    @Environment(\.playerZoom) private var zoom
    private let metrics = PlayerMetrics.mac

    typealias Panel = PlayerMenu

    public init(model: PlayerModel) {
        self.model = model
    }

    private var visible: Bool {
        (model.controlsVisible || panel != nil || overBar) && !model.stillWatching && model.failure == nil
            // In a room with no source the room's panel is up and the controls come with the
            // pointer: their Episodes and Sources button chooses one.
            && (!curtain || model.roomNeedsSource) && !leavingFullScreen
            // The room's other panels (before play, an invite) cover the controls, as they did
            // when they were drawn over them.
            && (store.room.videoPanel == nil || model.roomNeedsSource) && !model.returning && !sidePanel
    }

    /// Whether the pointer may hide over the video (PlayerPointer).
    private var pointerIdle: Bool {
        PlayerPointer.idle(
            controlsShown: model.controlsVisible || panel != nil || overBar || sidePanel,
            loading: curtain, failed: model.failure != nil, askingStillWatching: model.stillWatching)
    }

    /// The banner holds until the first frame, and comes back between episodes. A roll-on's
    /// starting screen also stays its 0.6 s.
    private var curtain: Bool {
        // A switch to another release holds the old picture instead (`PlayerModel.holding`), and
        // a roll-on the last episode's frame, its starting screen included (`PlayerModel.rollHeld`).
        (model.starting != nil && !model.rollHeld) || (!model.hasPicture && !model.pictureHeld) || model.holdsCurtain
            || model.startingHeld
    }

    /// The room's column is beside the video: in a room (or its invitation) and shown. In full
    /// screen it folds away once the system's zoom settles.
    private var columnShown: Bool {
        store.room.active && store.room.shown && !model.returning
    }

    /// The column is where it can be seen: shown, and not folded away in settled full screen.
    private var columnOnScreen: Bool { columnShown && !settledFull }

    public var body: some View {
        HStack(spacing: 0) {
            playerArea
                .overlay { roomVideoLayer }
            if columnShown {
                RoomColumn(room: store.room, height: height)
                    .opacity(columnIn && !settledFull ? 1 : 0)
                    .offset(x: settledFull && !reduceMotion ? 24 : 0)
                    .frame(width: settledFull ? 0 : RoomColumn.width, alignment: .leading)
                    .clipped()
                    .animation(reduceMotion ? .fadeIn : .standard, value: settledFull)
                    // Folded in full screen it is out of sight, and out of VoiceOver's reach.
                    .accessibilityHidden(settledFull)
                    .transition(.identity)
            }
        }
        .overlay { roomDialogs }
        .background(Color(rgb: 0x0B0D18))
        .ignoresSafeArea()
        .onChange(of: columnShown) { _, shown in roomColumn(shown) }
        // A popover goes with the column: Invite and Details close, having nothing to lose; Edit
        // relays keeps its edits for when the column comes back.
        .onChange(of: columnOnScreen) { _, on in
            if !on, store.room.popoverClosesOutside { store.room.popover = nil }
        }
        .onChange(of: store.room.changedAt) { freshenStrip() }
        .onChange(of: store.room.chatOff, initial: true) { _, off in model.roomChatOff = off }
        .onChange(of: store.room.sourceKey, initial: true) { model.followSources(of: store.room) }
        // A source picked for the room starts: the panel gives way to the starting screen.
        .onChange(of: model.roomNeedsSource) { _, needs in if !needs, sidePanel { closeSidePanel() } }
        .animation(.fadeIn, value: store.room.leaving)
        .animation(.fadeIn, value: store.room.failureNotice)
        .animation(.fadeIn, value: store.room.moving)
        .animation(.fadeIn, value: store.room.videoPanel)
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didEnterFullScreenNotification)) { note in
            guard let window, (note.object as? NSWindow) === window else { return }
            settledFull = true
        }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.willExitFullScreenNotification)) { note in
            guard let window, (note.object as? NSWindow) === window else { return }
            settledFull = false
        }
    }

    /// Over the video: the room's panel when your player has nothing to show, the full screen
    /// strip, and the room's Up next card.
    @ViewBuilder
    private var roomVideoLayer: some View {
        let room = store.room
        if room.popoverClosesOutside {
            // A click on the video, or on the room's panel over it, closes Invite or Details, as
            // one outside any card does. Edit relays keeps its edits until Done or Esc.
            Color.clear.contentShape(.rect).onTapGesture { room.popover = nil }
        }
        if room.inRoom, settledFull || !room.shown {
            RoomStrip(room: room)
                .padding(.trailing, 16)
                .padding(.top, (visible ? 60 : 16) + topInset)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
                .opacity(stripShown ? 1 : 0)
                .animation(stripShown ? .fadeIn : .fadeOut, value: stripShown)
                .animation(.standard, value: visible)
                .allowsHitTesting(stripShown)
        }
        if room.inRoom, room.skipShown, room.view?.upNext.map({ $0.cancelledBy != nil }) ?? true, !cornerTaken {
            Button(RoomCopy.skipOpening) { room.skipOpening() }
                .buttonStyle(RoomButtonStyle(kind: .glass, height: 36, size: 14, padding: 18))
                .padding(.trailing, 20)
                .padding(.bottom, 68)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
                .transition(.opacity)
        }
    }

    /// The player's corner holds a stall, a found-times question or Undo: the room's Skip opening
    /// waits, as the player's own Skip does.
    private var cornerTaken: Bool { ReturnKey.cornerTaken(model.corner) }

    /// The strip shows while anyone isn't watching, for 8 s after any change, and with the
    /// controls (decision 8).
    private var stripShown: Bool {
        store.room.anyoneNotWatching || visible || stripFresh || store.room.view?.waiting.isEmpty == false
    }

    @ViewBuilder
    private var roomDialogs: some View {
        let room = store.room
        if let ask = room.leaving {
            RoomLeaveDialog(room: room, ask: ask)
        } else if let failure = room.failureNotice {
            // A Join that failed while the player covers Watch together's page.
            RoomFailureDialog(room: room, failure: failure)
        }
        if room.moving {
            RoomMoveDialog(room: room)
        }
    }

    var playerArea: some View {
        ZStack {
            Color.black
            PlayerPicture(model: model)
            HeldPictureView(model: model)
            // Clicks on the video, beneath the controls: on the player's root they came before
            // every button's own, and a click on Full Screen paused instead.
            Color.clear
                .contentShape(.rect)
                .gesture(
                    TapGesture(count: 2).onEnded { model.fullScreen.toggle() }
                        .exclusively(before: TapGesture().onEnded { model.togglePause() })
                )
            StartingCurtain(model: model, metrics: metrics, shown: curtain)
                .opacity(curtain ? 1 : 0)
                .animation(curtain ? .easeIn(duration: 0.25) : .fadeIn, value: curtain)
                .allowsHitTesting(curtain)
            BufferingLine(model: model, reduceMotion: reduceMotion)
            // The room's panel, under the controls: with no source their Episodes and Sources
            // button chooses one for the room.
            if let panel = store.room.videoPanel {
                RoomMacVideoPanel(room: store.room, panel: panel)
                    .transition(.opacity)
                    .overlay(alignment: .topLeading) {
                        // The window's own buttons sit on the banner, as on the player's top bar.
                        Color.clear.frame(height: 52)
                    }
            }
            chrome
                .opacity(visible ? 1 : 0)
                .animation(visible ? .fadeIn : .fadeOut, value: visible)
                .allowsHitTesting(visible)
            cards
            PlayerPanelLayer(
                model: model, metrics: .mac, open: sidePanel && !leavingFullScreen && !model.returning,
                tab: $sideTab, close: closeSidePanel)
            if model.stillWatching {
                Palette.controlsDim
                StillWatchingDialog(model: model, metrics: metrics)
            }
        }
        .foregroundStyle(.silk)
        .font(.system(size: 13))
        .clipShape(.rect(cornerRadius: grown ? 0 : ArtShape.bannerRadius))
        .modifier(GrowFromBanner(id: model.staged?.id, zoom: reduceMotion ? nil : zoom, grown: grown))
        // Faded out as it shrinks, while the browsing fades in under it: the way in, reversed.
        .opacity(model.returning ? 0 : 1)
        .ignoresSafeArea()
        .background(WindowReader { window = $0 })
        .onPreferenceChange(WheelStops.self) { wheelStops = $0 }
        .coordinateSpace(.named(ScrollMonitor.space))
        .background(ScrollMonitor(model: model, stops: wheelStops))
        .contentShape(.rect)
        .onContinuousHover { phase in
            if case .active = phase { model.poke() }
        }
        // Hidden with the controls, and shown again on any way out (PlayerPointer).
        .modifier(IdlePointer(idle: pointerIdle, window: window))
        .contextMenu { contextMenu }
        .playerAccessibility(model, escape: backAsking)
        .focusable()
        .focusEffectDisabled()
        .focused($focused)
        .onKeyPress(phases: [.down, .repeat]) { press in key(press) }
        .onAppear { focused = true }
        .onChange(of: model.fullScreen) { _, on in fullScreen(on) }
        .onChange(of: visible, initial: true) { _, on in titleBar(on) }
        .onChange(of: window) { _, window in
            if let window {
                opened(window)
                // Opened in a window already full screen: no notification says so.
                settledFull = window.styleMask.contains(.fullScreen)
            }
            // Closing it stops the playback (`PlayerModel.hostWindow`).
            model.hostWindow = window
            if columnShown { roomColumn(true) }
        }
        .onChange(of: model.backRequests) { backAsking() }
        .onChange(of: model.menuRequests) {
            if model.requestedMenu == .episodes {
                panel = nil
                openSidePanel()
            } else {
                panel = model.requestedMenu
            }
        }
        // A panel opens with its footer on the playing episode, whatever was pointed at last time.
        .onChange(of: panel) {
            pointedEpisode = nil
            focusedEpisode = nil
        }
        .onChange(of: store.room.inRoom, initial: true) { _, inRoom in roomChanged(inRoom) }
        // The opening's skip is the room's: its button stands where the player's would.
        .onChange(of: model.roomSkip, initial: true) { _, to in roomSkipChanged(to) }
        .onChange(of: model.chatRequests) { sayHello() }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didEnterFullScreenNotification)) { note in
            guard let window, (note.object as? NSWindow) === window else { return }
            topInset = Self.revealStrip(of: window)
            PlayerModel.note(.info, "player window full screen, \(Self.describe(window)), top bar \(Int(topInset)) pt down")
            if !model.fullScreen { model.fullScreen = true }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didExitFullScreenNotification)) { note in
            guard let window, (note.object as? NSWindow) === window else { return }
            topInset = 0
            PlayerModel.note(.info, "player window out of full screen, \(Self.describe(window))")
            if model.fullScreen { model.fullScreen = false }
            if leavingFullScreen {
                // After the layout the window's new size brings.
                DispatchQueue.main.async { returnToBrowsing() }
            }
        }
        .onGeometryChange(for: CGFloat.self, of: { $0.size.height }) { height = $0 }
        .onChange(of: SubtitleLift(visible: visible, height: height), initial: true) { _, lift in
            // The subtitles rise above the control row while it is up, as MacPlayer has them.
            model.liftSubtitles(lift.visible ? metrics.subtitleLift / max(lift.height, 1) : 0, animated: !reduceMotion)
        }
        .onAppear {
            // From the banner's frame to the window's, on the standard spring.
            withAnimation(.standard) { grown = true }
            store.room.playerShown = true
            // A failure from before the player came up was said on Watch together's page.
            store.room.noticeRead()
            store.room.closesPlayer = { back() }
            model.asksBeforeStopping = { store.room.asksBeforeClosing() }
        }
        .onDisappear {
            store.room.playerShown = false
            store.room.closesPlayer = {}
            model.asksBeforeStopping = { false }
            stripTask?.cancel()
            stripTask = nil
            // Back to browsing: the player stopped, or moved into Picture in Picture. The main
            // window is given back as it was.
            if let window { restore(window) }
        }
        .preferredColorScheme(.dark)
    }

    /// The cards over the video.
    @ViewBuilder
    private var cards: some View {
        CornerCard(model: model, metrics: metrics)
            .padding(metrics.cornerInset)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
        ResumeNoteView(model: model, metrics: metrics)
            .padding(.top, 60 + topInset)
            .padding(.leading, 20)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .animation(.standard, value: model.resume)
        SkipMarkLayer(model: model, metrics: metrics, layout: .bar)
        // Stats for nerds stays up while the controls hide, below where the top bar's capsule
        // is, under the menus that hang from it.
        StatsPanel(model: model, metrics: metrics)
            .takesScrollWheel()
            .padding(.top, 60 + topInset)
            .padding(.trailing, 16)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
            .animation(model.statsPanel != nil ? .fadeIn : .fadeOut, value: model.statsPanel != nil)
        // A panel is part of the chrome: it fades in and out as the controls do (T4).
        ZStack {
            if let panel {
                panelLayer(panel)
            }
        }
        .animation(panel != nil ? .fadeIn : .fadeOut, value: panel)
        .onChange(of: panel) { styleOpen = false }
    }

    private func scrim(stops: [Gradient.Stop]) -> some View {
        Scrim(stops: stops)
    }

    // MARK: The context menu

    @ViewBuilder
    private var contextMenu: some View {
        Button(model.paused ? L.actionPlay : L.actionPause) { model.togglePause() }
        if let skip = model.skip {
            Button(skip.label) { model.takeSkip() }
        }
        Divider()
        Button(L.playerMarkSkipTimes) { model.beginSkipMark() }
            .disabled(!model.canMarkSkips)
        Button(L.playerSkipTimes) { model.toggleSkipTimes() }
        Divider()
        Button(L.playerMenuSubtitles) { toggle(.tracks) }
        Button(L.playerMenuAudio) { toggle(.tracks) }
        Button(L.playerMenuEpisodes) { toggle(.episodes) }
        Button(L.playerMenuPictureSound) { toggle(.picture) }
            .disabled(model.menus == nil)
        Toggle(L.playerStats, isOn: Binding(get: { model.statsShown }, set: { model.showStats($0) }))
        if let offer = model.discussionOffer {
            Button(offer.count.map { "\(L.discussionOpen) · \(L.discussionApplePlayerNote(count: Int($0)))" } ?? L.discussionOpen) {
                model.openDiscussion()
            }
        }
        Divider()
        Button(L.playerPictureInPicture) { model.togglePictureInPicture() }
            .disabled(!model.pictureInPictureAvailable)
        if model.playOnTVAvailable {
            Button(L.tvPlayOnMenu) { model.playOnTV() }
        }
        if store.room.inRoom {
            if !store.room.chatOff { Button(L.menuSaySomething) { sayHello() } }
        } else if !store.room.active {
            Button(RoomCopy.columnTitle) { startRoom() }
        }
    }

    /// In a room or out of one: marking is off, and the opening's skip is the room's.
    private func roomChanged(_ inRoom: Bool) {
        model.marksBlocked = inRoom
        model.inRoom = inRoom
        model.roomDrawsSkip = true
        if !inRoom {
            // Out of the room, its strip is done: nothing of it times out later.
            stripTask?.cancel()
            stripTask = nil
            stripFresh = false
        }
        let room = store.room
        if inRoom {
            model.skipsWithRoom = { to in
                room.skipTo = to
                room.skipOpening()
            }
        } else {
            model.skipsWithRoom = nil
            room.skipTo = nil
        }
    }

    private func roomSkipChanged(_ to: Double?) {
        if store.room.inRoom { store.room.skipTo = to }
    }

    /// Say something: the room's column opens with its field focused.
    private func sayHello() {
        guard store.room.inRoom, !store.room.chatOff else { return }
        // In full screen the column is folded away: full screen ends first, as the bar's room
        // button does, so the field that takes the keys is one that can be seen.
        if settledFull { model.fullScreen = false }
        store.room.shown = true
        store.room.chatWanted = true
    }

    // MARK: Chrome

    private var chrome: some View {
        ZStack {
            VStack(spacing: 0) {
                scrim(stops: [
                    .init(color: Palette.ground.opacity(0.72), location: 0),
                    .init(color: Palette.ground.opacity(0), location: 1),
                ])
                .frame(height: 112 + topInset)
                Spacer(minLength: 0)
                scrim(stops: [
                    .init(color: Palette.ground.opacity(0), location: 0),
                    .init(color: Palette.ground.opacity(0.35), location: 0.45),
                    .init(color: Palette.ground.opacity(0.72), location: 1),
                ])
                .frame(height: 240)
            }
            .allowsHitTesting(false)
            VStack(spacing: 0) {
                header
                    .padding(.top, topInset)
                Spacer(minLength: 0)
                // Nothing plays to seek in, with no source in the room.
                if !model.roomNeedsSource {
                    controlRow
                        .onHover { overBar = $0 }
                }
            }
        }
    }

    private var header: some View {
        HStack(spacing: 12) {
            // The window's own buttons sit here, outside full screen.
            Color.clear.frame(width: model.fullScreen ? 0 : 60, height: 12)
            // In the window's title bar strip outside full screen, where each of the bar's
            // controls takes its clicks this way and the rest of the strip drags the window.
            icon("chevron.backward", L.actionBack, lit: pointed == L.actionBack) { backAsking() }
                .titleBarControl(active: visible, pointed: { point(L.actionBack, $0) }) { backAsking() }
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Text(model.showTitle)
                    .font(.showTitle(size: 15))
                Text(model.episodeLine)
                    .contentTransition(.opacity)
                    .animation(.standard, value: model.episodeLine)
                if model.isPrivate {
                    PlayerPrivateLabel(size: 13)
                        .transition(.opacity)
                }
            }
            .animation(.fadeIn, value: model.isPrivate)
            .lineLimit(1)
            .overVideoText()
            .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 8) {
                if store.room.inRoom, !store.room.chatOff {
                    ReactionButtons(metrics: metrics)
                        .padding(2)
                        .background(.overVideo(0.62), in: .capsule)
                        .overlay(Capsule().strokeBorder(Palette.glassOverArtEdge, lineWidth: 1))
                        .transition(.opacity)
                }
                HStack(spacing: 0) {
                partyButton
                capsuleButton("captions.bubble", L.playerSubtitlesAndAudio, on: panel == .tracks) { toggle(.tracks) }
                capsuleButton("list.bullet", L.playerEpisodes, on: sidePanel) { toggle(.episodes) }
                }
                .padding(2)
                .background(.overVideo(0.62), in: .capsule)
                .overlay(Capsule().strokeBorder(Palette.glassOverArtEdge, lineWidth: 1))
            }
            .animation(.fadeIn, value: store.room.inRoom)
        }
        .padding(.leading, 20)
        .padding(.trailing, 16)
        .frame(height: 52)
    }

    private var controlRow: some View {
        HStack(spacing: 4) {
            icon(model.paused ? "play.fill" : "pause.fill", model.paused ? L.actionPlay : L.actionPause) { model.togglePause() }
            icon("gobackward.10", L.playerBack10) { model.seek(by: -10) }
            icon("goforward.10", L.playerForward10) { model.seek(by: 10) }
            PlayerTime(seconds: model.position, metrics: metrics)
                .frame(width: 44, alignment: .leading)
                .padding(.leading, 8)
                .accessibilityIdentifier("Elapsed")
            SeekLine(model: model, metrics: metrics)
                .padding(.horizontal, 8)
            PlayerTime(seconds: max(0, (model.duration ?? 0) - model.position), remaining: true, metrics: metrics)
                .frame(width: 48, alignment: .trailing)
            // The speaker on a 28 pt circle that lights, and the line where the board has them:
            // the speaker's centre 22 pt in, the line 38 pt in.
            HStack(spacing: 2) {
                Button { model.toggleMute() } label: {
                    Image(systemName: model.muted ? "speaker.slash.fill" : "speaker.wave.2.fill")
                        .font(.system(size: 13))
                        .frame(width: 28, height: 28)
                        .contentShape(.circle)
                }
                .buttonStyle(OverVideoButtonStyle())
                .accessibilityLabel(model.muted ? L.playerUnmute : L.playerMute)
                VolumeLine(model: model)
            }
            .padding(.leading, 8)
            Button { toggle(.speed) } label: {
                HStack(spacing: 5) {
                    Text(speedLabel(model.speed)).monospacedDigit()
                    Image(systemName: "chevron.down").font(.system(size: 9, weight: .semibold))
                }
                .padding(.horizontal, 8)
                .frame(height: 28)
                .contentShape(.capsule)
            }
            .buttonStyle(OverVideoButtonStyle(on: panel == .speed))
            .padding(.leading, 8)
            .accessibilityLabel(L.playerSpeedIs(speed: speedLabel(model.speed)))
            .help(L.playerSpeed)
            icon("slider.horizontal.3", L.playerPictureAndSound, on: panel == .picture) { toggle(.picture) }
                .disabled(model.menus == nil)
                .opacity(model.menus == nil ? 0.4 : 1)
            if model.playOnTVAvailable {
                icon("tv", L.tvPlayOn) { model.playOnTV() }
            }
            icon("pip.enter", L.playerPictureInPicture) { model.togglePictureInPicture() }
                .disabled(!model.pictureInPictureAvailable)
                .opacity(model.pictureInPictureAvailable ? 1 : 0.4)
            icon(
                model.fullScreen ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right",
                model.fullScreen ? L.playerExitFullScreen : L.playerEnterFullScreen
            ) { model.fullScreen.toggle() }
        }
        .overVideoText()
        .padding(.horizontal, 16)
        .padding(.bottom, 16)
        .frame(height: 36 + 16)
    }

    private func icon(
        _ symbol: String, _ label: String, on: Bool = false, lit: Bool = false, action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 15, weight: .medium))
                .frame(width: 32, height: 32)
                .contentShape(.circle)
        }
        .buttonStyle(OverVideoButtonStyle(on: on, lit: lit))
        .accessibilityLabel(label)
        .voiceControlLabels(label)
        .help(label)
    }

    private func capsuleButton(_ symbol: String, _ label: String, on: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 15))
                .frame(width: 32, height: 32)
                .contentShape(.circle)
        }
        .buttonStyle(OverVideoButtonStyle(on: on, lit: pointed == label))
        .accessibilityLabel(label)
        .voiceControlLabels(label)
        .help(label)
        .titleBarControl(active: visible, pointed: { point(label, $0) }, action: action)
    }

    /// The pointer came onto the top bar's `label`, or left it.
    private func point(_ label: String, _ over: Bool) {
        if over {
            pointed = label
        } else if pointed == label {
            pointed = nil
        }
    }

    // MARK: Panels

    private func toggle(_ which: Panel) {
        // Episodes is the side panel's (player panel board).
        if which == .episodes {
            panel = nil
            if sidePanel { closeSidePanel() } else { openSidePanel() }
            return
        }
        panel = panel == which ? nil : which
        sidePanel = false
        model.poke()
    }

    /// The Episodes and Sources panel opens on Episodes.
    private func openSidePanel() {
        // With no source in the room, the panel is where one is chosen.
        sideTab = model.roomNeedsSource ? .sources : .episodes
        sidePanel = true
        model.poke()
    }

    private func closeSidePanel() {
        sidePanel = false
        focused = true
        model.poke()
    }

    /// The people button: the party's popover while in one, the form that starts one otherwise
    /// (a sheet over the player, as from a title).
    @ViewBuilder
    private var partyButton: some View {
        let room = store.room
        if room.active {
            // In a room: the side button hides the column (the strip takes over) or shows it.
            capsuleButton("sidebar.right", room.shown ? RoomCopy.hideRoom : RoomCopy.showRoom, on: room.shown && !settledFull) {
                if settledFull { model.fullScreen = false } else { room.shown.toggle() }
                model.poke()
            }
        } else {
            roomStartButton
        }
    }

    /// Watch together: this window turns into the room (the morph).
    private var roomStartButton: some View {
        capsuleButton("person.2", RoomCopy.columnTitle, on: false) {
            panel = nil
            sidePanel = false
            startRoom()
        }
    }

    private func startRoom() {
        if let id = model.starting?.id ?? model.staged?.id { store.room.start(id: id, episode: model.episode?.number ?? model.startingEpisode ?? "") }
        model.poke()
    }






    @ViewBuilder
    private func panelLayer(_ which: Panel) -> some View {
        Color.clear
            .contentShape(.rect)
            .onTapGesture { panel = nil }
        VStack(spacing: 0) {
            MenuPanelFrame {
                ScrollViewReader { list in
                    MenuScroll {
                        VStack(alignment: .leading, spacing: 0) {
                            switch which {
                            case .tracks: TrackLists(model: model, metrics: metrics, style: $styleOpen)
                            case .episodes: EpisodeList(model: model, metrics: metrics, pointed: $pointedEpisode, focused: $focusedEpisode, landed: $landedEpisode)
                            case .speed: SpeedList(model: model, metrics: metrics)
                            case .picture: PictureLists(model: model, metrics: metrics)
                            }
                        }
                        .padding(5)
                        .environment(\.pointedMenuRow, model.pointedRow)
                        // The pointer moving on to another row closes the submenu, as in a menu.
                        .environment(\.menuRowEntered) { styleOpen = false }
                    }
                    .onAppear {
                        if let row = selectedRow(which) { list.scrollTo(row, anchor: .center) }
                    }
                    // Go to episode put a row at the top, once its range has crossfaded in.
                    .onChange(of: landedEpisode) { _, number in
                        guard let number else { return }
                        Task {
                            try? await Task.sleep(for: .milliseconds(150))
                            list.scrollTo(EpisodeList.row(number), anchor: .top)
                            landedEpisode = nil
                        }
                    }
                }
            }
            // The pointed or focused episode's title and synopsis in three lines, kept only if
            // the table had synopses when the panel opened.
            if which == .episodes {
                EpisodeFooter(
                    model: model, metrics: metrics, table: model.staged.flatMap { store.titles.episodes[$0.id] } ?? [],
                    pointed: pointedEpisode, focused: focusedEpisode
                )
            }
        }
        .frame(width: Self.panelWidth(which))
        .menuPanelGlass()
        .takesScrollWheel()
        // The Style submenu, beside the panel on the side away from the window's edge, its first
        // row level with the row it opens from, as a Mac menu's submenu opens.
        .overlayPreferenceValue(SubmenuAnchor.self) { anchor in
            if which == .tracks, let anchor, styleOpen || model.pointedRow == L.playerSubsStyle {
                GeometryReader { proxy in
                    styleSubmenu
                        .offset(x: -(Self.panelWidth(.tracks) + 4), y: proxy[anchor].minY - 5)
                }
                .transition(.opacity.animation(.quick))
            }
        }
        // Below the title strip and above the control row, whichever end it hangs from: the top
        // bar's menus under the capsule, the control row's over their buttons.
        .padding(EdgeInsets(top: 50 + topInset, leading: 0, bottom: 60, trailing: Self.panelTrailing(which, playOnTV: model.playOnTVAvailable)))
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: Self.panelHangs(which))
        // One panel for each menu, so going from one to another crossfades rather than jumping
        // the same panel across.
        .id(which)
        .transition(.opacity)
    }

    /// The subtitle style's rows, in a panel of their own.
    private var styleSubmenu: some View {
        VStack(alignment: .leading, spacing: 0) {
            SubtitleStyleRows(model: model, metrics: metrics, submenu: true)
        }
        .padding(5)
        .environment(\.pointedMenuRow, model.pointedRow)
        .frame(width: Self.panelWidth(.tracks))
        .fixedSize(horizontal: false, vertical: true)
        .menuPanelGlass()
        .takesScrollWheel()
    }

    /// How far in from the trailing edge a panel ends: the control row's in line with the end of
    /// the button that opened it, past Full Screen, Picture in Picture, Play on TV when the row
    /// has it and, for the speed, Picture and sound, each 32 pt and 4 apart, in from the row's 16.
    static func panelTrailing(_ which: Panel, playOnTV: Bool = false) -> CGFloat {
        let tv: CGFloat = playOnTV ? 36 : 0
        return switch which {
        case .tracks, .episodes: 16
        case .picture: 84 + tv
        case .speed: 84 + tv + 36
        }
    }

    /// How wide a panel is: Picture and sound wider, so the engine's notes on the upscaling
    /// looks fit on their rows.
    static func panelWidth(_ which: Panel) -> CGFloat {
        which == .picture ? 368 : 264
    }

    static func panelHangs(_ which: Panel) -> Alignment {
        switch which {
        case .tracks, .episodes: .topTrailing
        case .speed, .picture: .bottomTrailing
        }
    }

    /// The row in use in a panel, which a list too long for the window scrolls to as it opens.
    private func selectedRow(_ which: Panel) -> String? {
        switch which {
        case .tracks: TrackLists.selectedRow(model)
        case .episodes: EpisodeList.selectedRow(model)
        case .speed, .picture: nil
        }
    }

    // MARK: Keys

    /// The companion's keys (ux.md, Player window). Arrow keys and S act without showing the
    /// controls; everything else shows them.
    private func key(_ press: KeyPress) -> KeyPress.Result {
        let shift = press.modifiers.contains(.shift)
        let command = press.modifiers.contains(.command)
        let option = press.modifiers.contains(.option)
        if model.skipMark != nil || model.skipTimesOpen, let result = markKey(press, shift: shift) { return result }
        let room = store.room
        // A popover out of sight (Edit relays, with the column hidden) holds nothing: only what can
        // be seen keeps the keys.
        if room.holdsKeys, room.leaving != nil || room.moving || columnOnScreen {
            // A question or popover over the player has the keys: Esc closes it, Return is its
            // own button's, and nothing plays, seeks or skips behind it.
            guard press.key == .escape else { return .ignored }
        }
        switch press.key {
        case .space:
            model.togglePause()
        case .leftArrow:
            model.seek(by: shift ? -30 : -5)
            return .handled
        case .rightArrow:
            model.seek(by: shift ? 30 : 5)
            return .handled
        case .upArrow:
            model.stepVolume(by: 5)
        case .downArrow:
            model.stepVolume(by: -5)
        case .return:
            // The corner's order: a stall, a found-times question or Undo before the room's Up
            // next and Skip opening, then the player's own.
            let up = room.inRoom && room.view?.upNext.map { $0.cancelledBy == nil } == true
            switch ReturnKey.action(corner: model.corner, roomUpNext: up, roomSkip: room.inRoom && room.skipShown) {
            case .switchSource: model.switchSource()
            case .roomUpNext: room.playNextNow()
            case .roomSkip: room.skipOpening()
            case .upNext: model.playNext()
            case .skip: model.takeSkip()
            case .none: return .ignored
            }
        case .escape:
            // In a room, Esc closes what is open over the player before the player itself: the
            // question, Move's list, a popover, then the room's Up next.
            if room.leaving != nil {
                room.leaving = nil
            } else if room.moving {
                room.moving = false
            } else if room.popover != nil {
                room.popover = nil
            } else if room.inRoom, let up = room.view?.upNext, up.cancelledBy == nil {
                room.cancelUpNext()
            } else if sidePanel {
                closeSidePanel()
            } else if panel != nil {
                panel = nil
            } else if model.corner == .upNext {
                model.cancelNext()
            } else if model.corner == .stall {
                model.keepWaiting()
            } else if model.corner == .prompt {
                model.dismissSkipPrompt()
            } else if model.fullScreen {
                model.fullScreen = false
            } else {
                backAsking()
            }
        case .delete:
            model.setSpeed(1)
        default:
            switch press.characters.lowercased() {
            case "s" where option: toggle(.tracks)
            case "a" where option: toggle(.tracks)
            case "s":
                model.takeSkip()
                return .handled
            case "z" where command, "u":
                model.undoSkip()
            case "p" where command && option: model.togglePictureInPicture()
            case "m": model.toggleMute()
            case "n": model.step(shift ? -1 : 1)
            case "f" where !command: model.fullScreen.toggle()
            case "e": toggle(.episodes)
            case "c" where !command && !option:
                sayHello()
            case "i" where !command: model.toggleStats()
            case "[" where command: backAsking()
            case "]": model.setSpeed(min(4, model.speed * 1.1))
            case "[": model.setSpeed(max(0.25, model.speed / 1.1))
            case ".":
                guard command else { return .ignored }
                // In a room ⌘. asks as ⌘W does: Leave, Keep the room or Cancel.
                if !store.room.asksBeforeClosing() { model.viewerClosed() }
            default:
                return .ignored
            }
        }
        model.poke()
        return .handled
    }

    /// The keys while the marking bar is open: Return marks or saves, Esc steps back, the arrows
    /// step an edge (the playhead before the review) by 1 s, or 5 s with Shift, Tab changes edge.
    private func markKey(_ press: KeyPress, shift: Bool) -> KeyPress.Result? {
        if model.skipMark == nil {
            guard press.key == .escape else { return nil }
            model.closeSkipTimes()
            return .handled
        }
        let step = shift ? PlayerTiming.nudgeBig : PlayerTiming.nudge
        switch press.key {
        case .return:
            if model.skipMark?.step == .review { model.saveSkipMark() } else { model.markSkipEdge() }
        case .escape: model.cancelSkipMark()
        case .tab: model.markEdge = model.markEdge == .start ? .end : .start
        case .leftArrow: model.nudgeSkipEdge(model.markEdge, by: -step)
        case .rightArrow: model.nudgeSkipEdge(model.markEdge, by: step)
        default: return nil
        }
        return .handled
    }

    // MARK: The window

    /// The player has the main window: its title bar clear over the video, dark, moved by its
    /// background, and full screen when the player was asked to open that way.
    private func opened(_ window: NSWindow) {
        if saved == nil { saved = SavedWindow(window) }
        // The toolbar gives way to the video; the window's own buttons stay, over it, and fade
        // with the controls.
        window.toolbar?.isVisible = false
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.styleMask.insert(.fullSizeContentView)
        window.isMovableByWindowBackground = true
        window.backgroundColor = .black
        // The player is dark whatever the system's appearance: AppKit's own controls in it, the
        // spinner among them, draw for a dark window.
        window.appearance = NSAppearance(named: .darkAqua)
        topInset = Self.revealStrip(of: window)
        PlayerModel.note(.info, "player in the main window, \(Self.describe(window)), asked for full screen \(model.fullScreen)")
        if model.fullScreen, !window.styleMask.contains(.fullScreen) {
            // Once the window is on screen: a window still ordering in will not go full screen.
            DispatchQueue.main.async { [weak window] in
                guard let window, model.fullScreen, !window.styleMask.contains(.fullScreen) else { return }
                window.toggleFullScreen(nil)
            }
        }
    }

    /// The main window as it was before the player, and out of any full screen it went into
    /// while the player had it, whichever way it went in. Once: Back gives it back before the
    /// player shrinks, and the player going away finds nothing left to do.
    private func restore(_ window: NSWindow) {
        for kind in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
            window.standardWindowButton(kind)?.alphaValue = 1
        }
        if grewBy != 0, !window.styleMask.contains(.fullScreen) {
            var frame = window.frame
            frame.size.width -= grewBy
            frame.origin.x += grewBy / 2
            window.setFrame(frame, display: true, animate: false)
            grewBy = 0
        }
        guard let saved else { return }
        saved.restore(window)
        self.saved = nil
        if !saved.fullScreen, window.styleMask.contains(.fullScreen) { window.toggleFullScreen(nil) }
        PlayerModel.note(.info, "main window back to browsing, \(Self.describe(window))")
    }

    /// Back to where the play started: the video shrinks into the banner or card it grew out of,
    /// and the playback stops with its place saved. The way in reversed, so a full screen the
    /// player went into ends first, the system's way, as it began after the player grew.
    /// Back as the person asks for it (the button, Esc, ⌘[): in a room it asks first, as ⌘W
    /// does. Leave and Keep the room then close through `back()`.
    private func backAsking() {
        if store.room.asksBeforeClosing() { return }
        back()
    }

    private func back() {
        guard !leavingFullScreen, !model.returning else { return }
        PlayerModel.note(.info, "back from the player")
        PlayerPointer.shared.release()
        if let window, window.styleMask.contains(.fullScreen), saved?.fullScreen == false {
            leavingFullScreen = true
            window.toggleFullScreen(nil)
            // Should AppKit never say the window is out, the player goes back from where it is.
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
                if leavingFullScreen { returnToBrowsing() }
            }
            return
        }
        returnToBrowsing()
    }

    /// The browsing comes back as it will stay, its toolbar and title bar with it, and the player
    /// shrinks into its banner (standard) as it fades out over it; under Reduce Motion, where
    /// nothing grows, the two crossfade.
    private func returnToBrowsing() {
        guard !model.returning else { return }
        leavingFullScreen = false
        if let window { restore(window) }
        withAnimation(.standard) {
            model.returning = true
            grown = false
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { model.viewerClosed() }
    }

    /// In full screen, the strip at the top of the screen where macOS keeps the window's title
    /// bar, ready to slide in with the menu bar: a window of AppKit's own, invisible until then,
    /// that takes every click in it, so a control there answers only below it. The top bar starts
    /// under it. None outside full screen, where the bar's controls take their clicks in the
    /// title bar strip themselves (`titleBarControl`).
    static func revealStrip(of window: NSWindow) -> CGFloat {
        guard window.styleMask.contains(.fullScreen),
              let strip = window.standardWindowButton(.closeButton)?.window, strip !== window
        else { return 0 }
        return max(0, strip.frame.intersection(window.frame).height)
    }

    /// "1058×595 pt at (227, 175), screen 1512×945 pt at 2.0×, full screen no", for the log.
    static func describe(_ window: NSWindow) -> String {
        let frame = window.frame
        let screen = window.screen.map {
            "screen \(Int($0.visibleFrame.width))×\(Int($0.visibleFrame.height)) pt at \($0.backingScaleFactor)×"
        } ?? "no screen"
        let content = window.contentView.map { "content \(Int($0.bounds.width))×\(Int($0.bounds.height))" } ?? "no content"
        return "\(Int(frame.width))×\(Int(frame.height)) pt at (\(Int(frame.minX)), \(Int(frame.minY))), \(content), \(screen), full screen \(window.styleMask.contains(.fullScreen) ? "yes" : "no")"
    }

    /// Into or out of full screen as the model asks, on the next turn of the run loop. The
    /// change arrives in SwiftUI's update, inside the hosting view's layout: a transition started
    /// there resizes the window under that layout, which then sizes the window back from the
    /// size it had, and leaves the content view off by the difference (the video in a box at
    /// the window's corner, the title strip in mid-window). By the time it runs, the window may
    /// already be where the model says, or between the two, and AppKit's own notices bring the
    /// model back to what the window does.
    private func fullScreen(_ on: Bool) {
        DispatchQueue.main.async { [weak window, model] in
            guard let window, model.fullScreen == on, window.styleMask.contains(.fullScreen) != on else { return }
            window.toggleFullScreen(nil)
        }
    }

    /// The room's column comes in or goes. The window grows by the column's width, centred,
    /// when the screen has room; otherwise it stays inside the screen and the video shrinks
    /// (decision 9). The frame moves on the system's window animation and the column's contents
    /// fade in from 120 ms. Under Reduce Motion the frame takes its size at once and the room
    /// crossfades in over the player, so the picture never goes empty.
    private func roomColumn(_ shown: Bool) {
        guard let window, !window.styleMask.contains(.fullScreen) else {
            columnIn = shown
            return
        }
        var frame = window.frame
        if shown {
            guard grewBy == 0 else {
                columnIn = true
                return
            }
            let room = window.screen?.visibleFrame ?? frame
            let width = min(frame.width + RoomColumn.width, room.width)
            let grow = width - frame.width
            frame.origin.x = min(max(frame.origin.x - grow / 2, room.minX), room.maxX - width)
            frame.size.width = width
            grewBy = grow
            columnIn = false
            window.setFrame(frame, display: true, animate: !reduceMotion)
            withAnimation(reduceMotion ? .fadeIn : .fadeIn.delay(0.12)) { columnIn = true }
        } else {
            columnIn = false
            guard grewBy != 0 else { return }
            frame.size.width -= grewBy
            frame.origin.x += grewBy / 2
            grewBy = 0
            window.setFrame(frame, display: true, animate: !reduceMotion)
        }
    }

    /// Any change in the room: the strip shows for 8 s.
    private func freshenStrip() {
        guard store.room.inRoom else { return }
        stripTask?.cancel()
        stripFresh = true
        stripTask = Task {
            try? await Task.sleep(for: .seconds(8))
            if !Task.isCancelled { stripFresh = false }
        }
    }

    /// The title bar is transparent and hides with the controls.
    private func titleBar(_ visible: Bool) {
        // On the way back the window's buttons are the browsing's again, and stay.
        guard let window, !model.returning, !leavingFullScreen else { return }
        NSAnimationContext.runAnimationGroup { context in
            context.duration = visible ? 0.2 : 0.3
            for kind in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
                window.standardWindowButton(kind)?.animator().alphaValue = visible ? 1 : 0
            }
        }
    }
}

/// The volume as a 72 pt line, silk over silk at 22%; dragging steps it.
struct VolumeLine: View {
    let model: PlayerModel
    var width: CGFloat = 72

    var body: some View {
        GeometryReader { proxy in
            Capsule()
                .fill(Palette.silk.opacity(0.25))
                .overlay(alignment: .leading) {
                    Capsule().fill(.silk).frame(width: proxy.size.width * min(1, model.shownVolume / 100))
                }
                .frame(height: 4)
                .frame(maxHeight: .infinity)
                .contentShape(.rect)
                // The volume follows the pointer from the press, a step each whole percent.
                .gesture(
                    DragGesture(minimumDistance: 0).onChanged { value in
                        model.setVolume(Self.level(at: value.location.x, width: proxy.size.width))
                    }
                )
        }
        .frame(width: width, height: 28)
        .accessibilityElement()
        .accessibilityLabel(L.playerVolume)
        .accessibilityValue((model.shownVolume / 100).formatted(.percent.locale(AirTime.locale)))
        .accessibilityAdjustableAction { model.stepVolume(by: $0 == .increment ? 5 : -5) }
    }

    /// The volume at `x` along a line `width` wide, from 0 to 100.
    static func level(at x: CGFloat, width: CGFloat) -> Double {
        guard width > 0 else { return 0 }
        return Double(min(100, max(0, x / width * 100)))
    }
}

/// What the player changes about the main window, as it was, to put back.
struct SavedWindow {
    let transparentTitleBar: Bool
    let titleVisibility: NSWindow.TitleVisibility
    let fullSizeContent: Bool
    let movableByBackground: Bool
    let backgroundColor: NSColor
    let appearance: NSAppearance?
    let toolbarVisible: Bool?
    /// The window was full screen before the player: it stays so after.
    let fullScreen: Bool

    @MainActor
    init(_ window: NSWindow) {
        toolbarVisible = window.toolbar?.isVisible
        fullScreen = window.styleMask.contains(.fullScreen)
        transparentTitleBar = window.titlebarAppearsTransparent
        titleVisibility = window.titleVisibility
        fullSizeContent = window.styleMask.contains(.fullSizeContentView)
        movableByBackground = window.isMovableByWindowBackground
        backgroundColor = window.backgroundColor
        appearance = window.appearance
    }

    @MainActor
    func restore(_ window: NSWindow) {
        window.titlebarAppearsTransparent = transparentTitleBar
        window.titleVisibility = titleVisibility
        if fullSizeContent { window.styleMask.insert(.fullSizeContentView) } else { window.styleMask.remove(.fullSizeContentView) }
        window.isMovableByWindowBackground = movableByBackground
        window.backgroundColor = backgroundColor
        window.appearance = appearance
        if let toolbarVisible { window.toolbar?.isVisible = toolbarVisible }
    }
}

/// The player at the banner's frame until it has grown: matched to the banner the play started
/// from while `grown` is false, its own frame once it is. Nothing without a namespace, as under
/// Reduce Motion, where it crossfades instead.
struct GrowFromBanner: ViewModifier {
    let id: AnilistId?
    let zoom: Namespace.ID?
    let grown: Bool

    func body(content: Content) -> some View {
        if let zoom, let id {
            content.matchedGeometryEffect(
                id: grown ? AnyHashable("player") : AnyHashable(id), in: zoom, properties: .frame, isSource: false)
        } else {
            content
        }
    }
}

/// The NSWindow a view is in.
struct WindowReader: NSViewRepresentable {
    let found: (NSWindow?) -> Void

    func makeNSView(context: Context) -> NSView { Reader(found: found) }
    func updateNSView(_ view: NSView, context: Context) {}

    final class Reader: NSView {
        let found: (NSWindow?) -> Void
        init(found: @escaping (NSWindow?) -> Void) {
            self.found = found
            super.init(frame: .zero)
        }
        required init?(coder: NSCoder) { fatalError("not used") }
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            found(window)
        }
    }
}

/// The scroll wheel over the player: vertical scrolls the volume 2% a notch, horizontal two-finger
/// scrolls seek 0.25 s a point, momentum ignored. A scroll over something on the video that
/// scrolls (every menu's list is a scroll view) or that takes the wheel (`takesScrollWheel`, the
/// panels) is left to it. The monitor sees the window's every scroll before any view does, so it
/// hit-tests each one itself rather than leave it to the views under the pointer.
struct ScrollMonitor: NSViewRepresentable {
    let model: PlayerModel
    /// The panels' frames in `space`.
    var stops: [CGRect] = []

    /// The player's own coordinate space, top left at the player's.
    static let space = "player-wheel"

    func makeNSView(context: Context) -> NSView {
        let view = Monitor()
        view.model = model
        view.stops = stops
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        (view as? Monitor)?.stops = stops
    }

    /// Whether a scroll at `point` belongs to what is under it rather than to the player: a
    /// panel's frame among `stops`, or a scroll view between the view `hit` and `player`, the
    /// view that holds the player (what is above that is not over the video).
    static func claimed(at point: CGPoint, stops: [CGRect], hit: NSView?, player: NSView) -> Bool {
        if stops.contains(where: { $0.contains(point) }) { return true }
        var view = hit
        while let current = view, !player.isDescendant(of: current) {
            if current is NSScrollView { return true }
            view = current.superview
        }
        return false
    }

    final class Monitor: NSView {
        weak var model: PlayerModel?
        var stops: [CGRect] = []
        private var monitor: Any?
        private var steps = WheelSteps()

        // Top left first, as the player's coordinate space has it.
        override var isFlipped: Bool { true }

        // Never the target of a click: it only watches.
        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
            guard window != nil else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { [weak self] event in
                guard let self, event.window === self.window else { return event }
                MainActor.assumeIsolated { self.scrolled(event) }
                return event
            }
        }

        private func scrolled(_ event: NSEvent) {
            guard let model, event.momentumPhase.isEmpty else { return }
            let point = convert(event.locationInWindow, from: nil)
            guard bounds.contains(point) else { return }
            let content = window?.contentView
            let hit = content?.hitTest(content?.superview?.convert(event.locationInWindow, from: nil) ?? event.locationInWindow)
            guard !ScrollMonitor.claimed(at: point, stops: stops, hit: hit, player: self) else { return }
            if event.phase == .began { steps = WheelSteps() }
            model.poke()
            if abs(event.scrollingDeltaX) > abs(event.scrollingDeltaY) {
                let ended = event.phase == .ended || event.phase == .cancelled
                if let seconds = steps.seek(Double(event.scrollingDeltaX), ended: ended) {
                    model.seek(by: seconds)
                }
            } else if event.scrollingDeltaY != 0 {
                let points = steps.volume(Double(event.scrollingDeltaY), precise: event.hasPreciseScrollingDeltas)
                if points != 0 { model.stepVolume(by: points) }
            }
        }

        isolated deinit {
            if let monitor { NSEvent.removeMonitor(monitor) }
        }
    }
}

private extension View {
    /// A panel's glass: its fill, its edge and its shadow over the video.
    func menuPanelGlass() -> some View {
        background(.glassFill, in: .rect(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Palette.glassEdge, lineWidth: 1))
            .shadow(color: Color(rgb: 0x0A0C18, opacity: 0.4), radius: 12, y: 8)
    }
}

/// The wheel's deltas as whole steps, with what is left over kept for the next delta: a slow
/// trackpad scroll moves the volume as it goes, rather than each small delta rounding to none.
struct WheelSteps {
    private var volumeLeft: Double = 0
    private var seekGathered: Double = 0

    /// The volume points for a vertical delta: 2 a notch, 10 points of a trackpad's scrolling
    /// counting as one.
    mutating func volume(_ delta: Double, precise: Bool) -> Double {
        volumeLeft += (precise ? delta / 10 : delta) * 2
        let whole = volumeLeft.rounded(.towardZero)
        volumeLeft -= whole
        return whole
    }

    /// The seconds to seek for a horizontal delta, 0.25 s a point, gathered until 8 points or the
    /// gesture's end.
    mutating func seek(_ delta: Double, ended: Bool) -> Double? {
        seekGathered += delta
        guard ended || abs(seekGathered) >= 8 else { return nil }
        defer { seekGathered = 0 }
        return seekGathered == 0 ? nil : -seekGathered * 0.25
    }
}

/// The panels' frames over the video, which take the scroll wheel from the player.
struct WheelStops: PreferenceKey {
    static let defaultValue: [CGRect] = []
    static func reduce(value: inout [CGRect], nextValue: () -> [CGRect]) {
        value += nextValue()
    }
}

extension View {
    /// A panel over the video: the scroll wheel over it never steps the volume or seeks.
    func takesScrollWheel() -> some View {
        background {
            GeometryReader { proxy in
                Color.clear.preference(key: WheelStops.self, value: [proxy.frame(in: .named(ScrollMonitor.space))])
            }
        }
    }
}
#endif
