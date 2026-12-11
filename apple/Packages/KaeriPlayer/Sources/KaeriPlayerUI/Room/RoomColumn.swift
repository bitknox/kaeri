// The room's column beside the video on Mac (and iPad in a regular width): 336 pt, a floating
// glass sidebar inset 8. The room's line on top, the people under it, then the chat. Invite and
// Details open from the header; Leave always asks (the room board, v5).

import CoreText
import KaeriDesign
import KaeriKit
import KaeriStore
import KaeriStrings
import SwiftUI

struct RoomColumn: View {
    let room: RoomModel
    /// The window's height: under 680 pt the list shows three rows and scrolls.
    var height: CGFloat = 720
    @FocusState private var fieldFocus: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// An iPad's keyboard is up: the column is shorter by it.
    @State private var keyboardUp = false
    /// The room's line and the people at their full height.
    @State private var topHeight: CGFloat = 0
    /// The conversation's visible height.
    @State private var talkHeight: CGFloat = 0

    static let width: CGFloat = 336
    /// The column's own ground, under the conversation's top fade too.
    static let ground = Color(rgb: 0x1C2034)
    /// What the chat keeps with an iPad's keyboard up: three lines under its top fade.
    private static let threeLines = RoomConversation.threeLines(size: 13, gap: 7, top: 12, fade: 14, bottom: 10)

    var body: some View {
        RoomClock { now in
            VStack(alignment: .leading, spacing: 0) {
                header
                top(now)
                Rectangle().fill(Palette.faintRule).frame(height: 1)
                if !room.inRoom {
                    // An invitation: no chat or field until you join (F84). Its note sits right
                    // under the people, as on Android.
                    Text(RoomCopy.chatOpensWhenJoin)
                        .font(.system(size: 13))
                        .foregroundStyle(.haze)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.top, 12)
                    Spacer(minLength: 0)
                } else {
                    // Scrolls once it is longer than the room left for it, the newest line at
                    // the bottom; the header and the field stay where they are.
                    ScrollView {
                        RoomConversation(room: room, size: 13, lineHeight: 18, gap: 7, minHeight: max(0, talkHeight - 22))
                            .padding(.top, 12)
                            .padding(.bottom, 10)
                    }
                    .onScrollGeometryChange(for: CGFloat.self, of: { $0.containerSize.height }) { _, height in talkHeight = height }
                    .modifier(RoomTopFade(ground: RoomColumn.ground, height: 14))
                    .defaultScrollAnchor(.bottom)
                    // The newest line stays in view as an iPad's keyboard shortens the chat; with it
                    // down, someone reading older lines stays where they are as new ones come (the
                    // Mac too).
                    .defaultScrollAnchor(keyboardUp ? .bottom : nil, for: .sizeChanges)
                    .scrollIndicators(.never)
                    // With an iPad's keyboard up the chat keeps three whole lines; the room's line
                    // and the people scroll in what is left (F72).
                    .frame(minHeight: keyboardUp ? Self.threeLines : 0, maxHeight: .infinity, alignment: .bottom)
                    // Hide chat in rooms: no field; the room's own lines still say what it does.
                    if !room.chatOff { field }
                }
            }
            .padding(.horizontal, 16)
            .frame(maxHeight: .infinity)
            // On an iPad the keyboard's region is the one inset left here (the player ignores
            // the container's); a Mac has none.
            .onGeometryChange(for: Bool.self, of: { $0.safeAreaInsets.bottom > 0 }) { keyboardUp = $0 }
            .background(Self.ground, in: .rect(cornerRadius: 16))
            .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Palette.glassEdge, lineWidth: 1))
            .overlay {
                // Invite and Details have nothing to lose: a click outside closes them. Edit
                // relays holds edits not yet saved, so it stays until Done or Esc.
                if room.popoverClosesOutside {
                    Color.clear.contentShape(.rect).onTapGesture { room.popover = nil }
                }
            }
            .overlay(alignment: .topTrailing) { popover }
            .clipShape(.rect(cornerRadius: 16))
            .padding(8)
        }
        .frame(width: Self.width)
        .background(Color(rgb: 0x0B0D18))
        .foregroundStyle(.silk)
        .animation(.fadeIn, value: room.popover)
    }

    // MARK: Header

    private var header: some View {
        HStack(spacing: 8) {
            // While invited the card over the video names the show and episode (call 17).
            Text(room.invitation == nil ? RoomCopy.columnTitle : RoomCopy.invitation)
                .font(.system(size: 13, weight: .semibold))
                .frame(maxWidth: .infinity, alignment: .leading)
            if room.inRoom {
                headerIcon("person.badge.plus", RoomCopy.invite, on: room.popover == .invite) { toggle(.invite) }
                headerIcon("info.circle", RoomCopy.details, on: room.popover == .details || room.popover == .editRelays) {
                    toggle(.details)
                }
                Button(RoomCopy.leave) { room.leaving = .leave }
                    .buttonStyle(RoomButtonStyle(kind: .secondary, height: 28, size: 12, padding: 12))
            }
        }
        .frame(height: 52)
    }

    private func toggle(_ which: RoomPopover) {
        room.popover = room.popover == which || (which == .details && room.popover == .editRelays) ? nil : which
    }

    private func headerIcon(_ symbol: String, _ label: String, on: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 13, weight: .medium))
                .frame(width: 28, height: 28)
                .background(Palette.silk.opacity(on ? 0.22 : 0.10), in: .circle)
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .help(label)
    }

    /// The room's line and the people. With an iPad's keyboard up they take what the field
    /// leaves and scroll, so the field stays above the keyboard; otherwise they stand as they are.
    @ViewBuilder private func top(_ now: Int64) -> some View {
        let block = VStack(alignment: .leading, spacing: 0) {
            line(now)
            rows(now)
        }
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

    // MARK: The room's line

    private func line(_ now: Int64) -> some View {
        let status = room.status(now: now)
        return VStack(alignment: .leading, spacing: 2) {
            Text(status.title)
                .font(.system(size: 20, weight: .semibold))
                .lineSpacing(2)
                .fixedSize(horizontal: false, vertical: true)
            if !status.detail.isEmpty {
                Text(status.detail)
                    .font(.system(size: 13))
                    .foregroundStyle(.haze)
                    .monospacedDigit()
                    .fixedSize(horizontal: false, vertical: true)
            }
            RoomLineActions(room: room, status: status, mac: true)
                .padding(.top, 8)
        }
        .contentTransition(.opacity)
        .animation(.fadeIn, value: status)
        .padding(.top, 2)
        .padding(.bottom, 12)
        .accessibilityElement(children: .contain)
    }

    // MARK: People

    private func rows(_ now: Int64) -> some View {
        let people = room.people
        let limit = height < 680 ? 3 : 5
        let many = people.count > limit
        return ScrollView {
            VStack(spacing: 2) {
                ForEach(people) { member in
                    RoomRow(room: room, member: member, now: now)
                        .transition(reduceMotion ? .opacity : .opacity.combined(with: .offset(y: -8)))
                }
            }
            .padding(.bottom, 10)
            .animation(.standard, value: people.map(\.id))
            .accessibilityElement(children: .contain)
            .accessibilityLabel(RoomCopy.people)
        }
        .scrollDisabled(!many)
        .scrollIndicators(.never)
        // Your own row's highlight reaches 8 pt past the column's text, as the board draws it.
        .scrollClipDisabled()
        .frame(height: many ? CGFloat(limit) * 48 + 10 : CGFloat(people.count) * 48 + 10)
        .mask {
            if many {
                LinearGradient(stops: [.init(color: .black, location: 0.8), .init(color: .clear, location: 1)], startPoint: .top, endPoint: .bottom)
            } else {
                Color.black
            }
        }
    }

    // MARK: The field

    private var field: some View {
        let waits = room.sendWaitsUntil != nil
        return HStack(spacing: 8) {
            HStack(spacing: 6) {
                TextField(
                    "", text: Binding(get: { room.draft }, set: { room.draft = $0 }),
                    prompt: Text(RoomCopy.saySomething).foregroundStyle(.haze)
                )
                .textFieldStyle(.plain)
                .font(.system(size: 13))
                .focused($fieldFocus)
                .onChange(of: room.chatWanted, initial: true) { _, wanted in
                    guard wanted else { return }
                    room.chatWanted = false
                    fieldFocus = true
                }
                .onSubmit { room.say() }
                RoomSendWait(room: room)
            }
            .padding(.horizontal, 14)
            .frame(height: 32)
            .background(Palette.silk.opacity(0.08), in: .capsule)
            .overlay(Capsule().strokeBorder(Palette.glassEdge, lineWidth: 1))
            .disabled(!room.inRoom)
            Button { room.say() } label: {
                Image(systemName: "arrow.up")
                    .font(.system(size: 13, weight: .bold))
                    .frame(width: 32, height: 32)
                    .background(room.draft.isEmpty || waits ? Palette.silk.opacity(0.10) : Palette.amber, in: .circle)
                    .foregroundStyle(room.draft.isEmpty || waits ? Palette.haze : Palette.ground)
                    .contentShape(.circle)
            }
            .buttonStyle(.plain)
            .disabled(room.draft.trimmingCharacters(in: .whitespaces).isEmpty || waits)
            .accessibilityLabel(RoomCopy.send)
        }
        .padding(.bottom, 14)
    }

    // MARK: Popovers

    @ViewBuilder
    private var popover: some View {
        switch room.popover {
        case .invite: RoomPopBox { RoomInvitePanel(room: room) }
        case .details: RoomPopBox { RoomDetailsPanel(room: room) }
        case .editRelays: RoomPopBox { RoomRelayEditor(room: room) }
        case nil: EmptyView()
        }
    }
}

/// One person: face, name, their word. Your own row is a button that opens the name editor, a
/// popover on the video side; its menu has Change your name… (the room name board).
struct RoomRow: View {
    let room: RoomModel
    let member: RoomMember
    let now: Int64
    @State private var hovered = false

    var body: some View {
        if member.you {
            Button { room.editName() } label: { content.contentShape(.rect) }
                .buttonStyle(.plain)
                .background {
                    RoundedRectangle(cornerRadius: 10)
                        .fill(Palette.silk.opacity(hovered || room.naming ? 0.08 : 0))
                        .padding(.horizontal, -8)
                }
                .onHover { hovered = $0 }
                .animation(.quick, value: hovered || room.naming)
                .roomNamePopover(room, shown: true)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(RoomCopy.ownLabel(member.name, room.word(member, now: now)))
                .accessibilityHint(RoomCopy.ownHint)
                .accessibilityAddTraits(.isButton)
                .accessibilityAction { room.editName() }
                .contextMenu {
                    Button(RoomCopy.changeName) { room.editName() }
                }
        } else {
            content
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("\(member.name), \(room.word(member, now: now))")
                .contextMenu {
                    Button(member.muted ? L.roomUnmute(name: member.name) : L.roomMute(name: member.name)) { room.mute(member, !member.muted) }
                }
        }
    }

    private var content: some View {
        HStack(spacing: 12) {
            RoomFace(name: member.name, look: room.look(member, now: now), disc: 30)
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 4) {
                    // A rename crossfades the name in place.
                    Crossfade(member.name) { Text(member.name).fontWeight(.semibold) }
                    if member.you { Text(RoomCopy.youMark).foregroundStyle(.haze) }
                }
                .font(.system(size: 13))
                .lineLimit(1)
                Text(room.word(member, now: now))
                    .font(.system(size: 12))
                    .foregroundStyle(member.state == .watching ? Palette.haze : Palette.silk)
                    .monospacedDigit()
                    .lineLimit(1)
                    .contentTransition(.opacity)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if member.state == .behind, !member.you, room.view != nil {
                Text(RoomModel.clock(room.position(at: now) - Double(member.behindS ?? 0)))
                    .font(.system(size: 12))
                    .foregroundStyle(.haze)
                    .monospacedDigit()
            }
        }
        .frame(height: 46)
        .opacity(member.state == .left ? 0.8 : 1)
    }
}

/// The room line's buttons: Carry on, Start, Join, Go along.
struct RoomLineActions: View {
    let room: RoomModel
    let status: RoomStatus
    var mac = false

    var body: some View {
        let height: CGFloat = mac ? 32 : 44
        let size: CGFloat = mac ? 13 : 15
        let padding: CGFloat = mac ? 14 : 20
        Group {
            switch status.action {
            case .carryOn(let who):
                Button(RoomCopy.carryOnWithout(who)) { room.carryOn() }
                    .buttonStyle(RoomButtonStyle(kind: .primary, height: height, size: size, padding: padding))
            case .start(let who):
                Button(RoomCopy.startWithout(who)) { room.carryOn() }
                    .buttonStyle(RoomButtonStyle(kind: .primary, height: height, size: size, padding: padding))
            case .join(let over):
                VStack(alignment: .leading, spacing: mac ? 12 : 14) {
                    HStack(spacing: 8) {
                        Button(over ? RoomCopy.joinAnyway : RoomCopy.joinTheRoom) { room.accept() }
                            .buttonStyle(RoomButtonStyle(kind: .primary, height: height, size: size, padding: padding))
                        Button(RoomCopy.notNow) { room.notNow() }
                            .buttonStyle(RoomButtonStyle(kind: .secondary, height: height, size: size, padding: padding))
                    }
                    // What others will see, with Change; nobody waits on it.
                    RoomInvitedAs(room: room, size: mac ? 13 : 15, popover: mac, dot: mac)
                }
            case .goAlong:
                HStack(spacing: 8) {
                    Button(RoomCopy.goAlong) { room.answer(go: true) }
                        .buttonStyle(RoomButtonStyle(kind: .primary, height: height, size: size, padding: padding))
                    Button(RoomCopy.stayHere) { room.answer(go: false) }
                        .buttonStyle(RoomButtonStyle(kind: .secondary, height: height, size: size, padding: padding))
                }
            case nil:
                // On a phone the starting screen has no room for it under the video: the room
                // waits for you, so the line offers to let it go on.
                if !mac, room.view?.canDontWait == true {
                    Button(RoomCopy.dontWait) { room.dontWait() }
                        .buttonStyle(RoomButtonStyle(kind: .secondary, height: height, size: size, padding: padding))
                }
            }
        }
        .transition(.opacity)
    }
}

/// A short fade at a scrolling conversation's top edge, in the ground under it, while a line is
/// scrolled up under that edge: a cut line fades out rather than showing sliced. It stands still,
/// and shows only while something is above, so the first line is never dimmed.
struct RoomTopFade: ViewModifier {
    let ground: Color
    /// Under a line's height.
    let height: CGFloat
    @State private var under = false

    func body(content: Content) -> some View {
        content
            .onScrollGeometryChange(for: Bool.self, of: { $0.contentOffset.y + $0.contentInsets.top > 0.5 }) { _, now in
                under = now
            }
            .overlay(alignment: .top) {
                if under {
                    LinearGradient(colors: [ground, ground.opacity(0)], startPoint: .top, endPoint: .bottom)
                        .frame(height: height)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
    }
}

/// What the room's conversation shows, in order: the room's first line, then the one local line
/// while no name is chosen (first while the room has said nothing), then the rest. The local
/// line is one slot with one identity wherever it sits, so a line arriving above it moves it
/// down rather than a second copy fading in under the first.
enum ConversationSlot: Identifiable, Equatable {
    case line(RoomLine)
    case nameHint

    enum ID: Hashable {
        case line(UInt64)
        case nameHint
    }

    var id: ID {
        switch self {
        case .line(let line): .line(line.id)
        case .nameHint: .nameHint
        }
    }

    /// How many slots at the end of `ids` are new since `before`: the lines that arrived at the
    /// bottom in one pass, which rise together. When every line is new, nothing above moves, so
    /// only the last rises, a row, and the rest fade in where they land; one alone fades.
    static func newAtEnd(_ ids: [ID], after before: [ID]) -> Int {
        let old = Set(before)
        let new = ids.reversed().prefix { !old.contains($0) }.count
        return new < ids.count ? new : min(new - 1, 1)
    }

    static func of(_ lines: [RoomLine], nameHint: Bool) -> [ConversationSlot] {
        var slots = lines.map(ConversationSlot.line)
        if nameHint { slots.insert(.nameHint, at: min(1, slots.count)) }
        return slots
    }
}

/// The room's conversation: what the room says in haze, chat lines with the speaker's name, and
/// at the end "Couldn't send · Try again" for your line no relay echoed.
struct RoomConversation: View {
    let room: RoomModel
    var size: CGFloat = 13
    var lineHeight: CGFloat = 18
    var gap: CGFloat = 7
    /// Touch sizes for Set a name (iPhone).
    var touch = false
    /// The height it has to fill while shorter, its lines at the bottom: the lines move inside
    /// its own frame, so a line arriving moves them in one pass instead of the scroll view
    /// lifting them all at once while they still settle.
    var minHeight: CGFloat = 0
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// Held while the local line shows and for its fade-out after a name is chosen: it fades out
    /// in its own slot, keeping its room, so the line that says so fades in above it rather than
    /// over it; the slot goes after. Already held when the name comes, so no pass drops it.
    @State private var hintHeld = false
    /// "Couldn't send" showed in the last pass: the pass a late echo clears it in, a line still
    /// fades in where it lands, as one does while the row shows.
    @State private var unsentWasShown = false
    /// The slots the last pass showed: the lines new at the end of this one rise together.
    @State private var shownIds: [ConversationSlot.ID] = []

    /// The height that shows a conversation's three newest lines whole with the keyboard up
    /// (F72), its top fade over the gap above them: a one-line row stands as tall as its font's
    /// line (`lineHeight` spaces only a wrapped line's rows), the tallest row a chat line.
    static func threeLines(size: CGFloat, gap: CGFloat, top: CGFloat, fade: CGFloat, bottom: CGFloat) -> CGFloat {
        let font = CTFontCreateUIFontForLanguage(.system, size, nil)
        let row = font.map { (CTFontGetAscent($0) + CTFontGetDescent($0) + CTFontGetLeading($0)).rounded(.up) } ?? size * 1.2
        return 3 * row + 2 * gap + max(top, fade) + bottom
    }

    var body: some View {
        let shown = room.showsNameHint
        let slots = ConversationSlot.of(room.shownLines, nameHint: shown || hintHeld)
        let ids = slots.map(\.id)
        let rising = ConversationSlot.newAtEnd(ids, after: shownIds)
        VStack(alignment: .leading, spacing: gap) {
            ForEach(slots) { slot in
                Group {
                    switch slot {
                    case .line(let line): lineView(line)
                    case .nameHint:
                        RoomNameHint(room: room, size: size, lineHeight: lineHeight, touch: touch)
                            .opacity(shown ? 1 : 0)
                            .animation(.fadeOut, value: shown)
                            .accessibilityHidden(!shown)
                    }
                }
                .transition(arrival(rising: ids.suffix(rising).contains(slot.id) ? rising : 0))
            }
            if room.shownUnsent != nil {
                unsentRow.transition(.opacity)
            }
        }
        .frame(maxWidth: .infinity, minHeight: minHeight, alignment: .bottomLeading)
        // The lines already there move on the standard spring as one arrives or leaves, at once
        // under Reduce Motion.
        .animation(motionReduced ? nil : .standard, value: ids)
        .onChange(of: ids, initial: true) { _, now in shownIds = now }
        .animation(.fadeIn, value: room.shownUnsent)
        .onChange(of: room.shownUnsent != nil, initial: true) { _, shows in unsentWasShown = shows }
        .onChange(of: shown, initial: true) { _, now in
            if now {
                hintHeld = true
                return
            }
            Task {
                try? await Task.sleep(for: .milliseconds(300))
                if !room.showsNameHint { hintHeld = false }
            }
        }
    }

    /// Reduce Motion, or a screenshot run that asks for it.
    private var motionReduced: Bool {
        #if FIXTURES
        if ProcessInfo.processInfo.environment["KAERI_REDUCE_MOTION"] == "1" { return true }
        #endif
        return reduceMotion
    }

    /// Lines arriving at the bottom rise into place with the lines above them, on their spring,
    /// so none fades in over one still on its way up: several in one pass rise together by all
    /// their rows, as one block. With "Couldn't send · Try again" under them, they never rise
    /// through the row: they wait a moment while the lines above open their place, then fade in
    /// there. The pass a late echo clears the row in, nothing moves, so its line fades in where
    /// the row was going. Any other line fades in where it lands (the first lines, over the local
    /// one, and every line under Reduce Motion). One leaving fades out.
    /// `rising` is how many lines arrived at the end in this pass, for one of them; 0 otherwise.
    private func arrival(rising: Int) -> AnyTransition {
        let leaving = AnyTransition.opacity.animation(.fadeOut)
        let fading = AnyTransition.asymmetric(insertion: .opacity.animation(.fadeIn), removal: leaving)
        guard rising > 0, !motionReduced else { return fading }
        if room.shownUnsent != nil {
            return .asymmetric(insertion: .opacity.animation(.fadeIn.delay(0.15)), removal: leaving)
        }
        if unsentWasShown { return fading }
        return .asymmetric(insertion: .opacity.combined(with: .offset(y: CGFloat(rising) * (lineHeight + gap))), removal: leaving)
    }

    /// "Couldn't send · Try again": the line goes again as it was.
    private var unsentRow: some View {
        HStack(spacing: 5) {
            Text(RoomCopy.notSent).foregroundStyle(.haze)
            Text(verbatim: "·").foregroundStyle(.haze)
            Button(RoomCopy.tryAgain) { room.sayAgain() }
                .buttonStyle(.plain)
                .foregroundStyle(.silk)
                .contentShape(.rect)
        }
        .font(.system(size: size))
    }

    @ViewBuilder
    private func lineView(_ line: RoomLine) -> some View {
        switch line.kind {
        case .system(let text):
            Text(text)
                .font(.system(size: size - 1))
                .foregroundStyle(.haze)
                .monospacedDigit()
                .lineSpacing(lineHeight - size - 3)
        case .chat(let from, let text, let you):
            Text("\(Text(from).fontWeight(.semibold).foregroundColor(you ? Palette.haze : Palette.silk))  \(text)")
                .font(.system(size: size))
                .lineSpacing(lineHeight - size - 3)
                .fixedSize(horizontal: false, vertical: true)
        case .reaction(let from, let reaction, let at, let you):
            HStack(spacing: 6) {
                ReactionGlyphView(ReactionGlyphKind(reaction), size: size + 3, weight: 1.6)
                Text(RoomCopy.reacted(from, reaction, at, you: you))
            }
            .font(.system(size: size - 1))
            .foregroundStyle(.haze)
        }
    }
}
