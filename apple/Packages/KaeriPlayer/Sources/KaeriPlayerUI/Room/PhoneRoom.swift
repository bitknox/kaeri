// The room on iPhone (and iPad in a compact width): held upright, the video sits on top and the
// room fills the rest; turned sideways the video fills the screen and the strip holds the room
// (the room board, v5).

#if os(iOS)
import KaeriDesign
import KaeriKit
import KaeriStore
import KaeriStrings
import SwiftUI

/// Whether a room scene of the Fixtures app runs. Scenes exist only in Fixtures builds.
#if FIXTURES
private var roomSceneRuns: Bool { RoomScene.current != nil }
#else
private let roomSceneRuns = false
#endif

/// Under the video, held upright: the title row, the room's line, the faces, the chat and its
/// field.
struct PhoneRoomUpright: View {
    let room: RoomModel
    /// Subtitles and audio, and Episodes: the player's own sheets.
    let tracks: () -> Void
    let episodes: () -> Void
    @State private var everyone = false
    /// The conversation's visible height.
    @State private var talkHeight: CGFloat = 0
    /// What the chat keeps with the keyboard up: three lines under its top fade.
    private static let threeLines = RoomConversation.threeLines(size: 15, gap: 8, top: 10, fade: 16, bottom: 10)
    @FocusState private var fieldFocus: Bool
    /// The keyboard's own motion, as its last notice gave it: the faces go and come back on it.
    /// The notice comes just after the keyboard's room changes, so each move takes the motion the
    /// one before it was given; the keyboard's motion is the same both ways.
    @State private var keyboardMotion = KeyboardMotion()
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// The title row, the room's line and the faces at their full height.
    @State private var topHeight: CGFloat = 0

    var body: some View {
        RoomClock { now in
            let status = room.status(now: now)
            // The keyboard's region is the one inset left here (the container's bottom is
            // ignored where the player places the room). Read while laying out, so what changes
            // with the keyboard changes in the same pass as its room.
            GeometryReader { proxy in
                let keyboardUp = proxy.safeAreaInsets.bottom > 0
                VStack(alignment: .leading, spacing: 0) {
                    top(status, now, keyboardUp: keyboardUp)
                    if !room.inRoom {
                        // An invitation: no chat, field or reactions until you join (F84). Its note
                        // sits right under the faces, as on Android.
                        Text(RoomCopy.chatOpensWhenJoin)
                            .font(.system(size: 15))
                            .foregroundStyle(.haze)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.top, 10)
                        Spacer(minLength: 0)
                    } else {
                        ScrollView {
                            RoomConversation(room: room, size: 15, lineHeight: 20, gap: 8, touch: true, minHeight: max(0, talkHeight - 20))
                                .padding(.vertical, 10)
                        }
                        .onScrollGeometryChange(for: CGFloat.self, of: { $0.containerSize.height }) { _, height in talkHeight = height }
                        .modifier(RoomTopFade(ground: Palette.ground, height: 16))
                        .defaultScrollAnchor(.bottom)
                        // The newest line stays in view as the keyboard shortens the chat; with it
                        // down, someone reading older lines stays where they are as new ones come.
                        .defaultScrollAnchor(keyboardUp ? .bottom : nil, for: .sizeChanges)
                        .scrollIndicators(.never)
                        // A swipe down the chat puts the keyboard away, as Messages does.
                        .scrollDismissesKeyboard(.interactively)
                        // With the keyboard up the chat keeps three whole lines; the title row and
                        // the room's line scroll in what is left (F72).
                        .frame(minHeight: keyboardUp ? Self.threeLines : 0, maxHeight: .infinity)
                        if room.chatOff {
                            Color.clear.frame(height: 16)
                        } else {
                            field
                        }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 12)
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { keyboardMotion = KeyboardMotion($0) }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { keyboardMotion = KeyboardMotion($0) }
        .foregroundStyle(.silk)
        .background(Palette.ground)
        .sheet(isPresented: $everyone) { PhoneRoomEveryone(room: room) }
        .modifier(PhoneRoomSheets(room: room))
    }

    /// Reduce Motion, or a recording that asks for it.
    private var motionReduced: Bool {
        #if FIXTURES
        if ProcessInfo.processInfo.environment["KAERI_REDUCE_MOTION"] == "1" { return true }
        #endif
        return reduceMotion
    }

    /// The title row, the room's line and the faces. With the keyboard up the faces are put away
    /// and the rest takes what the field leaves and scrolls, so the field stays above the
    /// keyboard; with it down they stand as they are.
    @ViewBuilder private func top(_ status: RoomStatus, _ now: Int64, keyboardUp: Bool) -> some View {
        let block = VStack(alignment: .leading, spacing: 0) {
            titleRow
            VStack(alignment: .leading, spacing: 0) {
                Text(status.title)
                    .font(.system(size: 22, weight: .bold))
                    .fixedSize(horizontal: false, vertical: true)
                if !status.detail.isEmpty {
                    Text(status.detail)
                        .font(.system(size: 15))
                        .foregroundStyle(.haze)
                        .monospacedDigit()
                        .fixedSize(horizontal: false, vertical: true)
                }
                RoomLineActions(room: room, status: status)
                    .padding(.top, 10)
            }
            .contentTransition(.opacity)
            .animation(.fadeIn, value: status)
            .padding(.top, 14)
            // The keyboard up, the faces are left out whole rather than cut at the block's edge,
            // and the chat takes their height (F72's rule: the top rows show whole or not at all).
            // Their place closes and opens on the keyboard's motion; they fade in the first half of
            // its rise, mostly gone before the closing edge meets them, and back in once their
            // place is open, never cut mid-way. Under Reduce Motion they simply go, and come back
            // whole.
            faces(now)
                .padding(.top, 14)
                .opacity(keyboardUp ? 0 : 1)
                // A step under Reduce Motion: no animation at all here (nil, or none long) would
                // leave the faces to the block's keyboard motion below.
                .animation(keyboardUp ? (motionReduced ? Animation.step : keyboardMotion.half)
                    : (motionReduced ? Animation.step : .fadeIn).delay(keyboardMotion.seconds),
                    value: keyboardUp)
                .frame(height: keyboardUp ? 0 : nil, alignment: .top)
                .clipped()
                .allowsHitTesting(!keyboardUp)
                .accessibilityHidden(keyboardUp)
            Rectangle().fill(Palette.faintRule).frame(height: 1).padding(.top, 14)
        }
        // The keyboard's own change comes with no animation of SwiftUI's (UIKit moves the views
        // it hosts): the faces' place closes and opens on the keyboard's motion all the same.
        .animation(keyboardMotion.animation, value: keyboardUp)
        .onGeometryChange(for: CGFloat.self, of: { $0.size.height }) { topHeight = $0 }
        // One scroll view either way, so nothing in it starts over as the keyboard comes and goes:
        // with the keyboard down it hugs what it holds and stays still.
        ScrollView { block }
            .scrollIndicators(.never)
            .scrollBounceBehavior(.basedOnSize)
            .scrollDisabled(!keyboardUp)
            .fixedSize(horizontal: false, vertical: !keyboardUp)
            .frame(maxHeight: keyboardUp ? topHeight : nil)
            // Measured first: what the field and the chat need comes off what's left.
            .layoutPriority(1)
    }

    /// The episode and how many are in the room.
    private var headerLine: String { room.headerLine }

    private var titleRow: some View {
        // The show and its line wrap with no limit at any text size, so the title is never cut;
        // the buttons stay at the top, and a short title sits centred on them as before.
        HStack(alignment: .top, spacing: 8) {
            VStack(alignment: .leading, spacing: 0) {
                if room.invitation != nil {
                    // The card over the video names the show and episode, once (call 17).
                    Text(RoomCopy.invitation)
                        .font(.system(size: 15, weight: .semibold))
                        .lineLimit(1)
                } else {
                    Text(room.view?.title ?? "")
                        .font(.showTitle(size: 15))
                        .fixedSize(horizontal: false, vertical: true)
                    Text(headerLine)
                        .font(.system(size: 13))
                        .foregroundStyle(.haze)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            if room.inRoom {
                glassCircle("person.badge.plus", RoomCopy.invite) { room.popover = .invite }
                Menu {
                    Button(RoomCopy.leaveTheRoomDots, systemImage: "rectangle.portrait.and.arrow.right") { room.leaving = .leave }
                    Divider()
                    Button(RoomCopy.details, systemImage: "info.circle") { room.popover = .details }
                    Button(RoomCopy.copyInviteLink, systemImage: "doc.on.doc") { RoomPasteboard.copy(room.view?.link ?? "") }
                    Button(RoomCopy.changeName, systemImage: "pencil") { room.editName(from: .more) }
                    Button(RoomCopy.moveToNewDots, systemImage: "person.2") { room.startMove() }
                    Button(L.playerSubtitlesAndAudio, systemImage: "captions.bubble") { tracks() }
                    Button(L.playerEpisodes, systemImage: "list.bullet") { episodes() }
                } label: {
                    Image(systemName: "ellipsis")
                        .font(.system(size: 18, weight: .semibold))
                        .frame(width: 44, height: 44)
                        .glassEffect(.regular.interactive(), in: .circle)
                }
                .returnsNameFocus(room, .more)
                .accessibilityLabel(RoomCopy.more)
                // A room scene's More is named once the scene is staged: a menu opened while
                // the stream still opens closes as its picture comes.
                .accessibilityIdentifier(!roomSceneRuns || room.staged ? "room-more" : "room-more-staging")
            }
        }
    }

    private func glassCircle(_ symbol: String, _ label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 18, weight: .medium))
                .frame(width: 44, height: 44)
                .glassEffect(.regular.interactive(), in: .circle)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }

    private func faces(_ now: Int64) -> some View {
        let (shown, rest) = RoomFaces.capped(room.people)
        return HStack(alignment: .top, spacing: 4) {
            ForEach(shown) { member in
                let face = VStack(spacing: 0) {
                    RoomFace(name: member.name, look: room.look(member, now: now), disc: 48)
                    // A rename crossfades the name in place; your own face reads You.
                    Crossfade(member.you ? RoomCopy.you : member.name, alignment: .center) {
                        Text(member.you ? RoomCopy.you : member.name)
                            .font(.system(size: 13, weight: .semibold))
                            .lineLimit(1)
                    }
                    .padding(.top, 4)
                    Text(room.word(member, now: now))
                        .font(.system(size: 12))
                        .foregroundStyle(.haze)
                        .monospacedDigit()
                        .multilineTextAlignment(.center)
                        .lineLimit(2)
                }
                .frame(width: 86)
                if member.you {
                    // A tap opens the editor; a long press lifts the face over the blurred room,
                    // with your whole name over Change your name…. The preview is drawn, so the
                    // lifted face is the face and the menu hangs under it.
                    Button { room.editName(from: .you) } label: { face.contentShape(.rect) }
                        .buttonStyle(.plain)
                        .contextMenu {
                            Section(member.name) {
                                Button(RoomCopy.changeName, systemImage: "pencil") { room.editName(from: .you) }
                            }
                        } preview: {
                            face
                                .foregroundStyle(.silk)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 12)
                                .background(Color(rgb: 0x2A2F45))
                                .environment(\.colorScheme, .dark)
                        }
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(RoomCopy.ownLabel(member.name, room.word(member, now: now)))
                        .accessibilityHint(RoomCopy.ownHint)
                        .accessibilityAddTraits(.isButton)
                        .accessibilityAction { room.editName(from: .you) }
                        .returnsNameFocus(room, .you)
                } else {
                    face
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel("\(member.name), \(room.word(member, now: now))")
                }
            }
            if !rest.isEmpty {
                Button { everyone = true } label: {
                    VStack(spacing: 0) {
                        RoomMoreFace(label: RoomCopy.moreFaces(rest.count), disc: 48)
                        Text(RoomCopy.more).font(.system(size: 13, weight: .semibold)).padding(.top, 4)
                        Text(RoomFaces.moreWord(rest)).font(.system(size: 12)).foregroundStyle(.haze).multilineTextAlignment(.center)
                    }
                    .frame(width: 86)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
        }
        .animation(.standard, value: room.people.map(\.id))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(RoomCopy.people)
    }

    private var field: some View {
        let waits = room.sendWaitsUntil != nil
        return HStack(spacing: 8) {
            Menu {
                ForEach(Reaction.order, id: \.self) { reaction in
                    Button(reaction.buttonName) { room.react(reaction) }
                }
            } label: {
                ReactionGlyphView(.laugh, size: 22, weight: 1.6)
                    .frame(width: 44, height: 44)
                    .glassEffect(.regular.interactive(), in: .circle)
            }
            .accessibilityLabel(RoomCopy.react)
            HStack(spacing: 6) {
                TextField("", text: Binding(get: { room.draft }, set: { room.draft = $0 }), prompt: Text(RoomCopy.saySomething).foregroundStyle(.haze))
                    .font(.system(size: 16))
                    .focused($fieldFocus)
                    // A hardware keyboard's C, upright: this field takes it.
                    .onChange(of: room.chatWanted, initial: true) { _, wanted in
                        guard wanted else { return }
                        room.chatWanted = false
                        fieldFocus = true
                    }
                    .submitLabel(.send)
                    .onSubmit { room.say() }
                RoomSendWait(room: room, size: 15)
            }
            .padding(.horizontal, 16)
            .frame(height: 44)
            .glassEffect(.regular, in: .capsule)
            Button { room.say() } label: {
                Image(systemName: "arrow.up")
                    .font(.system(size: 17, weight: .bold))
                    .frame(width: 44, height: 44)
                    .background(room.draft.isEmpty || waits ? Palette.silk.opacity(0.10) : Palette.amber, in: .circle)
                    .foregroundStyle(room.draft.isEmpty || waits ? Palette.haze : Palette.ground)
            }
            .buttonStyle(.plain)
            .disabled(room.draft.trimmingCharacters(in: .whitespaces).isEmpty || waits)
            .accessibilityLabel(RoomCopy.send)
        }
        .disabled(!room.inRoom)
        .opacity(room.inRoom ? 1 : 0.5)
        .padding(.top, 8)
        .padding(.bottom, fieldFocus ? 8 : 40)
    }
}

/// Everyone in the room, from the faces' More: the Mac's rows.
struct PhoneRoomEveryone: View {
    let room: RoomModel

    var body: some View {
        RoomClock { now in
            ScrollView {
                VStack(spacing: 2) {
                    ForEach(room.people) { RoomRow(room: room, member: $0, now: now) }
                }
                .padding(20)
                .accessibilityElement(children: .contain)
                .accessibilityLabel(RoomCopy.people)
            }
        }
        .foregroundStyle(.silk)
        .presentationDetents([.medium, .large])
        .presentationBackground(Palette.ground)
    }
}

/// Invite, Details, Edit relays and Move as sheets, and Leave as an alert.
struct PhoneRoomSheets: ViewModifier {
    let room: RoomModel

    func body(content: Content) -> some View {
        content
            .sheet(isPresented: Binding(get: { room.popover != nil }, set: { if !$0 { room.popover = nil } })) {
                Group {
                    switch room.popover {
                    case .invite: PhoneRoomInvite(room: room)
                    case .details: VStack(alignment: .leading, spacing: 0) { RoomDetailsPanel(room: room) }.font(.system(size: 15))
                    case .editRelays: VStack(alignment: .leading, spacing: 0) { RoomRelayEditor(room: room) }.font(.system(size: 15))
                    case nil: EmptyView()
                    }
                }
                .padding(.horizontal, 20)
                .padding(.top, 24)
                .frame(maxHeight: .infinity, alignment: .top)
                .foregroundStyle(.silk)
                .presentationDetents([.medium, .large])
                .presentationBackground(.thinMaterial)
                .preferredColorScheme(.dark)
            }
            .sheet(isPresented: Binding(get: { room.moving }, set: { if !$0 { room.moving = false } })) {
                PhoneRoomMove(room: room)
                    .presentationDetents([.medium, .large])
                    .presentationBackground(.thinMaterial)
                    .preferredColorScheme(.dark)
            }
    }
}

struct PhoneRoomInvite: View {
    let room: RoomModel

    var body: some View {
        let link = room.view?.link ?? ""
        VStack(alignment: .leading, spacing: 0) {
            Text(RoomCopy.invite).font(.system(size: 20, weight: .bold))
            Text(RoomCopy.inviteBodyPhone).font(.system(size: 15)).foregroundStyle(.haze).padding(.top, 4)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 16) {
                RoomQRCode(link: link, size: 112)
                Text(RoomCopy.scanNote).font(.system(size: 13)).foregroundStyle(.haze)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.top, 14)
            Text(roomLinkShown(link))
                .font(.system(size: 13, design: .monospaced))
                .lineLimit(1)
                .truncationMode(.middle)
                .textSelection(.enabled)
                .padding(.horizontal, 14)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .background(Palette.silk.opacity(0.08), in: .rect(cornerRadius: 12))
                .padding(.top, 14)
            HStack(spacing: 10) {
                Button { RoomPasteboard.copy(link) } label: { Label(RoomCopy.copyLink, systemImage: "doc.on.doc") }
                    .buttonStyle(RoomButtonStyle(kind: .primary, height: 50, size: 17, wide: true))
                if let url = URL(string: link) {
                    ShareLink(item: url) { Label(RoomCopy.share, systemImage: "square.and.arrow.up") }
                        .buttonStyle(RoomButtonStyle(kind: .secondary, height: 50, size: 17, wide: true))
                }
            }
            .padding(.top, 12)
            Button { room.newInvite() } label: {
                HStack {
                    Text(RoomCopy.newInvite).font(.system(size: 15))
                    Spacer()
                    Text(RoomCopy.stopsOldLink).font(.system(size: 13)).foregroundStyle(.haze)
                }
                .frame(height: 44)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .overlay(alignment: .top) { Rectangle().fill(Palette.glassEdge).frame(height: 1) }
            .padding(.top, 8)
        }
    }
}

struct PhoneRoomMove: View {
    let room: RoomModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(RoomCopy.moveToNew).font(.system(size: 20, weight: .bold))
            Text(RoomCopy.moveBody).font(.system(size: 15)).foregroundStyle(.haze).padding(.top, 4)
                .fixedSize(horizontal: false, vertical: true)
            RoomMoveList(room: room, phone: true)
                .padding(.horizontal, 14)
                .padding(.vertical, 2)
                .background(Palette.silk.opacity(0.06), in: .rect(cornerRadius: 20))
                .padding(.top, 14)
            Text(RoomCopy.moveFoot(RoomModel.clock(room.position(at: .nowMs))))
                .font(.system(size: 13)).foregroundStyle(.haze).padding(.top, 10)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 10) {
                Button(RoomCopy.cancel) { room.moving = false }
                    .buttonStyle(RoomButtonStyle(kind: .secondary, height: 50, size: 17, wide: true))
                Button(RoomCopy.moveWith(room.moveTicks.count)) { room.move() }
                    .buttonStyle(RoomButtonStyle(kind: .primary, height: 50, size: 17, wide: true))
                    .disabled(room.moveTicks.isEmpty)
            }
            .padding(.top, 14)
        }
        .foregroundStyle(.silk)
        .padding(.horizontal, 20)
        .padding(.top, 24)
        .frame(maxHeight: .infinity, alignment: .top)
    }
}

/// Over the video held upright: the room before play, its invitation, choosing a source, no
/// source.
struct PhoneRoomVideoPanel: View {
    @Environment(AppStore.self) private var store
    let room: RoomModel
    let panel: RoomVideoPanel

    var body: some View {
        ZStack(alignment: .topLeading) {
            RoomBanner(id: room.episodeId)
            Color(rgb: 0x0B0D18).opacity(panel == .noSource ? 0.8 : 0.5)
            switch panel {
            case .beforePlay(let invited):
                if invited {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(room.invitation?.title ?? "").font(.showTitle(size: 20)).lineLimit(2)
                        Text(episodeLine).font(.system(size: 13))
                    }
                    .overVideoText()
                    .padding(.leading, 16)
                    .padding(.bottom, 14)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                } else {
                    let waiting = room.view?.waiting.isEmpty == false || room.view?.startsAtMs != nil
                    VStack(spacing: 8) {
                        Button { room.play() } label: {
                            Image(systemName: "play.fill")
                                .font(.system(size: 28))
                                .frame(width: 64, height: 64)
                                .glassEffect(.regular.interactive(), in: .circle)
                        }
                        .buttonStyle(.plain)
                        .disabled(waiting)
                        .accessibilityLabel(RoomCopy.playForEveryone)
                        Text(waiting ? RoomCopy.waitingFirstFrames : RoomCopy.playForEveryone)
                            .font(.system(size: 13))
                            .overVideoText()
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            case .noSource:
                VStack(alignment: .leading, spacing: 0) {
                    Text(RoomCopy.noneHas(room.view?.episodeNumber ?? "")).font(.system(size: 17, weight: .semibold))
                    Text(RoomCopy.youStay).font(.system(size: 13)).foregroundStyle(.haze).padding(.top, 4)
                    HStack(spacing: 8) {
                        Button(RoomCopy.openSources) { room.openSources() }
                            .buttonStyle(RoomButtonStyle(kind: .primary, height: 44, size: 15, padding: 18))
                        Button(RoomCopy.searchTitles) { room.searchTitles() }
                            .buttonStyle(RoomButtonStyle(kind: .glass, height: 44, size: 15, padding: 16))
                    }
                    .padding(.top, 14)
                }
                .padding(.horizontal, 16)
                .padding(.top, 52)
            }
        }
        .foregroundStyle(.silk)
        .clipped()
    }

    private var episodeLine: String {
        guard let number = room.invitation?.episode ?? room.view?.episodeNumber, !number.isEmpty else { return "" }
        return RoomCopy.bannerEpisode(
            number, room.invitation == nil ? room.view?.roomEpisode?.name : nil,
            minutes: room.episodeId.flatMap { store.titles[$0]?.duration }.map(Int.init))
    }
}

/// The keyboard's motion as its notice gives it: its duration, and its curve as a SwiftUI
/// animation. The keyboard's own curve (7) has no public shape; measured frame by frame on the
/// Simulator (iOS 26) it is half way in about a sixth of its duration and nine tenths in about two
/// fifths, which this timing curve comes near. Before the first notice (the keyboard's room comes
/// just ahead of it), what that notice says on iOS 26.
struct KeyboardMotion: Equatable {
    var seconds: Double = 0.3833
    var curve: Int = 7

    init() {}

    init(_ notice: Notification) {
        if let seconds = notice.userInfo?[UIResponder.keyboardAnimationDurationUserInfoKey] as? Double, seconds > 0 {
            self.seconds = seconds
        }
        if let curve = notice.userInfo?[UIResponder.keyboardAnimationCurveUserInfoKey] as? Int {
            self.curve = curve
        }
    }

    var animation: Animation { animation(over: seconds) }

    /// The same curve in half the time.
    var half: Animation { animation(over: seconds / 2) }

    private func animation(over seconds: Double) -> Animation {
        switch UIView.AnimationCurve(rawValue: curve) {
        case .easeInOut: .easeInOut(duration: seconds)
        case .easeIn: .easeIn(duration: seconds)
        case .easeOut: .easeOut(duration: seconds)
        case .linear: .linear(duration: seconds)
        default: .timingCurve(0.38, 0.7, 0.125, 1, duration: seconds)
        }
    }
}

private extension Animation {
    /// At once, as an animation, so it takes the place of one around it.
    static let step = Animation.linear(duration: 0.001)
}
#endif
