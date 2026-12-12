// Your name in rooms (the room name board): the editor, as a popover from your own row on Mac
// and iPad and as a dialog in the player on iPhone, the one local chat line while no name is
// chosen, and the invite's "Others see you as Mac · Change". The engine cleans, keeps and sends
// the name; these only show it and hand it the field's text.

import KaeriDesign
import KaeriKit
import KaeriStore
import KaeriStrings
import SwiftUI
#if os(macOS)
import AppKit
#endif

/// The editor's field: the name cleaned as it is typed or pasted (a paste is cut at the limit,
/// a line break never gets in), its counter from 20 characters, and Return to save. Its hint is
/// the privacy line and, while empty, what others see instead; the limit and a cut paste are
/// said in words.
struct RoomNameField: View {
    let room: RoomModel
    var size: CGFloat = 13
    var height: CGFloat = 30
    var radius: CGFloat = 7
    /// Grows with Dynamic Type (iPhone and iPad), the field's height with its text.
    var touch = false
    @FocusState private var focused: Bool

    var body: some View {
        let count = room.nameDraft.count
        let max = room.nameMax
        let empty = room.nameDraft.trimmingCharacters(in: .whitespaces).isEmpty
        HStack(spacing: 6) {
            TextField(
                RoomCopy.nameField,
                text: Binding(get: { room.nameDraft }, set: { typed in
                    let cleaned = RoomModel.cleanName(typed)
                    let before = room.nameDraft.count
                    #if os(macOS)
                    // Typing past the limit beeps; a paste is cut without one.
                    if before >= room.nameMax, typed.count == before + 1, cleaned.count < typed.count {
                        NSSound.beep()
                    }
                    #endif
                    // Said in words: a paste cut at the limit, else reaching the limit, once.
                    if typed.count > before + 1, typed.count > room.nameMax, cleaned.count == room.nameMax {
                        AccessibilityNotification.Announcement(RoomCopy.nameCut(room.nameMax)).post()
                    } else if cleaned.count >= room.nameMax, before < room.nameMax {
                        AccessibilityNotification.Announcement(RoomCopy.nameCountSpoken(cleaned.count, room.nameMax)).post()
                    }
                    room.nameDraft = cleaned
                }),
                prompt: Text(room.deviceWord).foregroundStyle(.haze)
            )
            .textFieldStyle(.plain)
            .font(touch ? .ui(size) : .system(size: size))
            .focused($focused)
            .onSubmit { room.saveName() }
            #if os(iOS)
            .submitLabel(.done)
            .textInputAutocapitalization(.words)
            #endif
            .autocorrectionDisabled()
            .accessibilityLabel(RoomCopy.nameField)
            .accessibilityHint(RoomCopy.nameHint(empty: empty, device: room.deviceWord))
            if count >= 20 {
                // Silk at the limit: not an error, so never vermilion.
                Text(RoomCopy.nameCount(count, max))
                    .font(touch ? .ui(size - 1) : .system(size: size - 1))
                    .foregroundStyle(count >= max ? Palette.silk : Palette.haze)
                    .monospacedDigit()
                    .accessibilityHidden(count < max)
                    .accessibilityLabel(RoomCopy.nameCountSpoken(count, max))
            }
        }
        .padding(.horizontal, 10)
        // On touch the field is 44 pt at the default size and grows with its text.
        .padding(.vertical, touch ? 11 : 0)
        .frame(minHeight: touch ? height : nil)
        .frame(height: touch ? nil : height)
        .background(Palette.silk.opacity(0.06), in: .rect(cornerRadius: radius))
        .overlay(RoundedRectangle(cornerRadius: radius).strokeBorder(Palette.silk.opacity(0.14), lineWidth: 1))
        .overlay(RoundedRectangle(cornerRadius: radius + 2).strokeBorder(Palette.amber.opacity(focused ? 0.55 : 0), lineWidth: 3).padding(-2))
        .onAppear { focused = true }
    }
}

/// The editor's body: title, field, what empty means, the privacy line, Cancel and Save. The
/// field says the privacy and empty lines in its hint, so VoiceOver skips them as loose text. On
/// touch it follows Dynamic Type up to AX1 (the room name board).
struct RoomNameEditor: View {
    let room: RoomModel
    /// Touch sizes (iPad's popover, iPhone's dialog).
    var touch = false
    /// Centred, as an alert is (iPhone).
    var centred = false

    var body: some View {
        let empty = room.nameDraft.trimmingCharacters(in: .whitespaces).isEmpty
        VStack(alignment: centred ? .center : .leading, spacing: 0) {
            Text(RoomCopy.nameTitle)
                .font(touch ? .ui(17, weight: .semibold) : .system(size: 13, weight: .semibold))
                .multilineTextAlignment(centred ? .center : .leading)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
            if centred {
                privacy.multilineTextAlignment(.center).padding(.top, 4)
            }
            RoomNameField(room: room, size: touch ? 17 : 13, height: touch ? 44 : 30, radius: touch ? 12 : 7, touch: touch)
                .padding(.top, centred ? 16 : touch ? 14 : 12)
            if empty {
                Text(RoomCopy.nameEmpty(room.deviceWord))
                    .font(touch ? .ui(13) : .system(size: 12))
                    .foregroundStyle(.haze)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 6)
                    .accessibilityHidden(true)
            }
            if !centred {
                privacy.padding(.top, empty ? 8 : 6)
            }
            buttons
                .padding(.top, centred ? 18 : touch ? 18 : 14)
        }
        .foregroundStyle(.silk)
        .animation(.fadeIn, value: empty)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    /// Cancel and Save side by side while they fit, else Save over Cancel (the dialog only).
    @ViewBuilder
    private var buttons: some View {
        if centred {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { cancel; save }
                VStack(spacing: 8) { save; cancel }
            }
        } else {
            HStack(spacing: 8) {
                Spacer(minLength: 0)
                cancel
                save
            }
        }
    }

    private var cancel: some View {
        Button(RoomCopy.cancel) { room.cancelName() }
            .buttonStyle(RoomButtonStyle(kind: .secondary, height: centred ? 48 : touch ? 40 : 28, size: touch ? 17 : 13,
                                         padding: touch ? 18 : 14, wide: centred, scales: touch))
            .keyboardShortcut(.cancelAction)
    }

    private var save: some View {
        Button(RoomCopy.save) { room.saveName() }
            .buttonStyle(RoomButtonStyle(kind: .primary, height: centred ? 48 : touch ? 40 : 28, size: touch ? 17 : 13,
                                         padding: touch ? 18 : 14, wide: centred, scales: touch))
            .keyboardShortcut(.defaultAction)
    }

    private var privacy: some View {
        Text(RoomCopy.nameLine)
            .font(touch ? .ui(13) : .system(size: 12))
            .foregroundStyle(.haze)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityHidden(true)
    }
}

extension View {
    /// The name editor as a popover from this view, on the video side (Mac and iPad). Once
    /// something is typed a click outside no longer closes it; Cancel, Esc and Save do.
    func roomNamePopover(_ room: RoomModel, shown: Bool) -> some View {
        modifier(RoomNamePopover(room: room, shown: shown))
    }
}

private struct RoomNamePopover: ViewModifier {
    let room: RoomModel
    let shown: Bool
    @State private var start = ""

    func body(content: Content) -> some View {
        // Over the video, on the row's leading side. iPadOS reads the edge from the popover's
        // side (its arrow on that edge, so it opens after the row and runs off the screen), the
        // Mac from the anchor's.
        #if os(iOS)
        let edge = Edge.trailing
        #else
        let edge = Edge.leading
        #endif
        content.popover(
            isPresented: Binding(get: { shown && room.naming }, set: { if !$0 { room.cancelName() } }),
            attachmentAnchor: .rect(.bounds), arrowEdge: edge
        ) {
            #if os(iOS)
            let (touch, inset, width): (Bool, CGFloat, CGFloat) = (true, 18, 320)
            #else
            let (touch, inset, width): (Bool, CGFloat, CGFloat) = (false, 16, 296)
            #endif
            RoomNameEditor(room: room, touch: touch)
                .padding(inset)
                .frame(width: width)
                .presentationCompactAdaptation(.popover)
                .presentationBackground(Color(rgb: 0x2A2F45))
                .interactiveDismissDisabled(room.nameDraft != start)
                .environment(\.colorScheme, .dark)
                .onAppear { start = room.nameDraft }
        }
    }
}

/// The name editor in the player on iPhone, as the Leave dialog is: glass over the dimmed
/// player, drawn rather than presented, since an alert's presentation takes the player's cover
/// down with it. Done on the keyboard saves.
struct RoomNameDialog: View {
    let room: RoomModel
    /// 300 pt at the default size, growing with the text to 358 at AX1.
    @ScaledMetric(relativeTo: .body) private var scaledWidth: CGFloat = 300
    private var width: CGFloat { min(scaledWidth, 358) }

    var body: some View {
        ZStack {
            Color.black.opacity(0.35).ignoresSafeArea().contentShape(.rect).onTapGesture(perform: tappedOutside)
            // Centred while it fits; at large text it scrolls over the keyboard.
            GeometryReader { space in
                ScrollView {
                    RoomNameEditor(room: room, touch: true, centred: true)
                        .padding(.top, 22)
                        .padding(.horizontal, 18)
                        .padding(.bottom, 16)
                        .frame(width: width)
                        .roomDialogGlass(radius: 32)
                        // A tap on the dialog itself stays in it.
                        .contentShape(.rect)
                        .onTapGesture {}
                        .accessibilityElement(children: .contain)
                        .accessibilityAddTraits(.isModal)
                        .padding(.vertical, 16)
                        .frame(maxWidth: .infinity, minHeight: space.size.height)
                        .contentShape(.rect)
                        .onTapGesture(perform: tappedOutside)
                }
                .scrollBounceBehavior(.basedOnSize)
                .scrollIndicators(.hidden)
            }
        }
        .transition(.opacity)
    }

    /// A tap outside does nothing once typed; before that it closes, as Cancel does.
    private func tappedOutside() {
        if room.nameDraft == (room.name?.chosen ?? "") { room.cancelName() }
    }
}

/// The one local chat line while no name is chosen: "Others in the room see you as Mac." with
/// Set a name, under it on iPhone and beside it on Mac and iPad when it fits. Only this device
/// shows it; it fades out once a name is set.
struct RoomNameHint: View {
    let room: RoomModel
    var size: CGFloat = 13
    var lineHeight: CGFloat = 18
    var touch = false

    var body: some View {
        // The device's word: the line is there only while no name is chosen, and a new name
        // reaches the room's rows before the room says one is chosen, as the line fades out.
        let name = room.name?.device ?? room.seenAs
        var line = AttributedString(RoomCopy.seenAs(name))
        if let range = line.range(of: name) { line[range].foregroundColor = Palette.silk }
        return FlowLine(spacing: 10, stacked: touch) {
            Text(line)
                .font(.system(size: size - 1))
                .foregroundStyle(.haze)
                .lineSpacing(lineHeight - size - 3)
                .fixedSize(horizontal: false, vertical: true)
            Button(RoomCopy.setName) { room.editName(from: .seenAs) }
                .buttonStyle(RoomButtonStyle(kind: .secondary, height: touch ? 36 : 24, size: size - 1, padding: touch ? 20 : 14))
                .returnsNameFocus(room, .seenAs)
        }
    }
}

/// The text, then its button on the same line when it fits, else under it; `stacked` always
/// under it (iPhone, the room board's iph-0).
private struct FlowLine<Content: View>: View {
    var spacing: CGFloat = 10
    var stacked = false
    @ViewBuilder let content: Content

    var body: some View {
        if stacked {
            VStack(alignment: .leading, spacing: 8) { content }
        } else {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: spacing) { content }
                VStack(alignment: .leading, spacing: 6) { content }
            }
        }
    }
}

/// Under an invite's Join the room and Not now: "Others see you as Mac · Change". Nobody waits
/// on it; Change opens the editor.
struct RoomInvitedAs: View {
    let room: RoomModel
    var size: CGFloat = 13
    /// The Mac and iPad popover hangs off this line.
    var popover = false
    /// "·" between the line and Change (Mac and iPad); iPhone spaces them.
    var dot = true

    var body: some View {
        let name = room.seenAs
        var line = AttributedString(RoomCopy.invitedAs(name))
        line.foregroundColor = Palette.haze
        if let range = line.range(of: name) {
            line[range].foregroundColor = Palette.silk
            line[range].font = .system(size: size, weight: .semibold)
        }
        return HStack(spacing: 0) {
            Text(line)
            Text(verbatim: dot ? " · " : "  ").foregroundStyle(.haze).accessibilityHidden(true)
            Button(RoomCopy.invitedAsChange) { room.editName(from: .invited) }
                .buttonStyle(.plain)
                .fontWeight(.semibold)
                .foregroundStyle(Palette.amber)
                .accessibilityLabel(RoomCopy.changeName)
                .returnsNameFocus(room, .invited)
        }
        .font(.system(size: size))
        .lineLimit(1)
        .minimumScaleFactor(0.85)
        .roomNamePopoverIf(popover, room)
        .onAppear { if room.name == nil { room.loadName() } }
    }
}

extension View {
    @ViewBuilder
    func roomNamePopoverIf(_ on: Bool, _ room: RoomModel) -> some View {
        if on { roomNamePopover(room, shown: true) } else { self }
    }
}

/// VoiceOver focus back on what opened the name editor once it closes (the room name board:
/// "Closing the editor puts focus back on what opened it"). iPhone's editor is a dialog of the
/// room's own, which the system doesn't return focus from; a popover's return lands here too.
private struct ReturnsNameFocus: ViewModifier {
    let room: RoomModel
    let opener: RoomModel.NameOpener
    @AccessibilityFocusState private var focused: Bool

    func body(content: Content) -> some View {
        content
            .accessibilityFocused($focused)
            .onChange(of: room.naming) { _, naming in
                guard !naming, room.nameOpener == opener else { return }
                Task { @MainActor in
                    // After the dialog has left the tree, or VoiceOver drops focus to the top.
                    try? await Task.sleep(for: .milliseconds(150))
                    focused = true
                }
            }
    }
}

extension View {
    func returnsNameFocus(_ room: RoomModel, _ opener: RoomModel.NameOpener) -> some View {
        modifier(ReturnsNameFocus(room: room, opener: opener))
    }
}
