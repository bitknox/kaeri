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
/// a line break never gets in), its counter from 20 characters, and Return to save.
struct RoomNameField: View {
    let room: RoomModel
    var size: CGFloat = 13
    var height: CGFloat = 30
    var radius: CGFloat = 7
    @FocusState private var focused: Bool

    var body: some View {
        let count = room.nameDraft.count
        let max = room.nameMax
        HStack(spacing: 6) {
            TextField(
                RoomCopy.nameField,
                text: Binding(get: { room.nameDraft }, set: { typed in
                    let cleaned = RoomModel.cleanName(typed)
                    #if os(macOS)
                    // Typing past the limit beeps; a paste is cut without one.
                    if room.nameDraft.count >= room.nameMax, typed.count == room.nameDraft.count + 1, cleaned.count < typed.count {
                        NSSound.beep()
                    }
                    #endif
                    room.nameDraft = cleaned
                }),
                prompt: Text(room.deviceWord).foregroundStyle(.haze)
            )
            .textFieldStyle(.plain)
            .font(.system(size: size))
            .focused($focused)
            .onSubmit { room.saveName() }
            #if os(iOS)
            .submitLabel(.done)
            .textInputAutocapitalization(.words)
            #endif
            .autocorrectionDisabled()
            .accessibilityLabel(RoomCopy.nameField)
            .accessibilityHint(RoomCopy.nameLine)
            if count >= 20 {
                // Silk at the limit: not an error, so never vermilion.
                Text(RoomCopy.nameCount(count, max))
                    .font(.system(size: size - 1))
                    .foregroundStyle(count >= max ? Palette.silk : Palette.haze)
                    .monospacedDigit()
                    .accessibilityHidden(count < max)
                    .accessibilityLabel(RoomCopy.nameCount(count, max))
            }
        }
        .padding(.horizontal, 10)
        .frame(height: height)
        .background(Palette.silk.opacity(0.06), in: .rect(cornerRadius: radius))
        .overlay(RoundedRectangle(cornerRadius: radius).strokeBorder(Palette.silk.opacity(0.14), lineWidth: 1))
        .overlay(RoundedRectangle(cornerRadius: radius + 2).strokeBorder(Palette.amber.opacity(focused ? 0.55 : 0), lineWidth: 3).padding(-2))
        .onAppear { focused = true }
        .onChange(of: count) { old, new in
            // The counter is announced once the name reaches the limit.
            if new >= max, old < max { AccessibilityNotification.Announcement(RoomCopy.nameCount(new, max)).post() }
        }
    }
}

/// The editor's body: title, field, what empty means, the privacy line, Cancel and Save.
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
                .font(.system(size: touch ? 17 : 13, weight: .semibold))
                .accessibilityAddTraits(.isHeader)
            if centred {
                privacy.multilineTextAlignment(.center).padding(.top, 4)
            }
            RoomNameField(room: room, size: touch ? 17 : 13, height: touch ? 44 : 30, radius: touch ? 12 : 7)
                .padding(.top, centred ? 16 : touch ? 14 : 12)
            if empty {
                Text(RoomCopy.nameEmpty(room.deviceWord))
                    .font(.system(size: touch ? 13 : 12))
                    .foregroundStyle(.haze)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 6)
            }
            if !centred {
                privacy.padding(.top, empty ? 8 : 6)
            }
            HStack(spacing: 8) {
                if !centred { Spacer(minLength: 0) }
                Button(RoomCopy.cancel) { room.cancelName() }
                    .buttonStyle(RoomButtonStyle(kind: .secondary, height: centred ? 48 : touch ? 40 : 28, size: touch ? 17 : 13,
                                                 padding: touch ? 18 : 14, wide: centred))
                    .keyboardShortcut(.cancelAction)
                Button(RoomCopy.save) { room.saveName() }
                    .buttonStyle(RoomButtonStyle(kind: .primary, height: centred ? 48 : touch ? 40 : 28, size: touch ? 17 : 13,
                                                 padding: touch ? 18 : 14, wide: centred))
                    .keyboardShortcut(.defaultAction)
            }
            .padding(.top, centred ? 18 : touch ? 18 : 14)
        }
        .foregroundStyle(.silk)
        .animation(.fadeIn, value: empty)
    }

    private var privacy: some View {
        Text(RoomCopy.nameLine)
            .font(.system(size: touch ? 13 : 12))
            .foregroundStyle(.haze)
            .fixedSize(horizontal: false, vertical: true)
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

    var body: some View {
        ZStack {
            // A tap outside does nothing once typed; before that it closes, as Cancel does.
            Color.black.opacity(0.35).ignoresSafeArea().contentShape(.rect).onTapGesture {
                if room.nameDraft == (room.name?.chosen ?? "") { room.cancelName() }
            }
            RoomNameEditor(room: room, touch: true, centred: true)
                .padding(.top, 22)
                .padding(.horizontal, 18)
                .padding(.bottom, 16)
                .frame(width: 300)
                .roomDialogGlass(radius: 32)
                .accessibilityElement(children: .contain)
                .accessibilityAddTraits(.isModal)
        }
        .transition(.opacity)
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
            Button(RoomCopy.setName) { room.editName() }
                .buttonStyle(RoomButtonStyle(kind: .secondary, height: touch ? 36 : 24, size: size - 1, padding: touch ? 20 : 14))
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
            Button(RoomCopy.invitedAsChange) { room.editName() }
                .buttonStyle(.plain)
                .fontWeight(.semibold)
                .foregroundStyle(Palette.amber)
                .accessibilityLabel(RoomCopy.changeName)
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
