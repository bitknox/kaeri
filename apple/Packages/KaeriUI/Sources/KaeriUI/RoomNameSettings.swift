// Settings ▸ Playback ▸ Watch together ▸ Your name in rooms (the room name board): a field on
// the row, with the device's word as its placeholder. It saves on Return (Done) and when it
// loses focus, for every room, and renames this device in a room it is in at once.

import KaeriDesign
import KaeriStore
import SwiftUI

/// Watch together's first row on Mac and iPad. The privacy line is its note, since an invite
/// link carries the name as plain text. The field is called by the row's title, with that line
/// and, while empty, what others see as its hint; the title and note are one stop with it.
struct RoomNameSettingRow: View {
    var body: some View {
        SettingsRow(title: RoomCopy.nameTitle, note: RoomCopy.nameLine, contains: true) { RoomNameSettingField() }
    }
}

struct RoomNameSettingField: View {
    @Environment(AppStore.self) private var store
    /// iPhone's inline row: plain text on the row's trailing side, no box.
    var phone = false
    /// iPhone at accessibility sizes: under the title, full width and leading.
    var leading = false
    var width: CGFloat = 210
    @State private var text = ""
    @FocusState private var focused: Bool

    /// iPad: the box grows with Dynamic Type and wraps a long name onto up to three lines.
    private var wraps: Bool {
        #if os(iOS)
        !phone
        #else
        false
        #endif
    }

    var body: some View {
        let room = store.room
        TextField(
            RoomCopy.nameField,
            text: Binding(
                get: { text },
                set: { typed in
                    text = RoomModel.cleanName(typed)
                    // iPad's box wraps (axis vertical), where Return types a line break: it saves.
                    if typed.contains(where: \.isNewline) { focused = false }
                }),
            prompt: Text(room.deviceWord).foregroundStyle(.haze),
            axis: wraps ? .vertical : .horizontal
        )
        .textFieldStyle(.plain)
        .focused($focused)
        .autocorrectionDisabled()
        #if os(iOS)
        .submitLabel(.done)
        .textInputAutocapitalization(.words)
        #endif
        #if os(macOS)
        // The pane opens with nothing focused: the first responder the window picks is let go,
        // as the device name's field does.
        .task {
            try? await Task.sleep(for: .milliseconds(80))
            if focused { focused = false }
        }
        #endif
        .onSubmit(save)
        .onChange(of: focused) { _, on in if !on { save() } }
        .accessibilityLabel(RoomCopy.nameTitle)
        .accessibilityHint(RoomCopy.nameHint(empty: text.trimmingCharacters(in: .whitespaces).isEmpty, device: room.deviceWord))
        .accessibilityIdentifier("room-name-setting")
        .modifier(Box(phone: phone, leading: leading, width: width, focused: focused))
        .onAppear {
            room.loadName()
            text = room.name?.chosen ?? ""
        }
        // A change made in a room shows here, unless the field is being typed in.
        .onChange(of: room.name?.chosen) { _, chosen in if !focused { text = chosen ?? "" } }
    }

    private func save() {
        let room = store.room
        let cleaned = text.trimmingCharacters(in: .whitespaces)
        guard cleaned != (room.name?.chosen ?? "") else { return }
        room.rename(cleaned)
    }

    private struct Box: ViewModifier {
        let phone: Bool
        let leading: Bool
        let width: CGFloat
        let focused: Bool

        func body(content: Content) -> some View {
            if phone {
                content
                    .font(.ui(17))
                    .multilineTextAlignment(leading ? .leading : .trailing)
            } else {
                content
                    .font(.mac(13))
                    .padding(.horizontal, 8)
                    #if os(iOS)
                    // iPad: the text style grows with Dynamic Type (13 pt is 17 there), so the box
                    // grows with it rather than cutting the name, up to three lines.
                    .lineLimit(1...3)
                    .padding(.vertical, 3)
                    .frame(width: width)
                    .frame(minHeight: 24)
                    #else
                    .frame(width: width, height: 24)
                    #endif
                    .background(Palette.silk.opacity(0.06), in: .rect(cornerRadius: 7))
                    .overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(Palette.silk.opacity(0.14), lineWidth: 1))
                    .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(Palette.amber.opacity(focused ? 0.45 : 0), lineWidth: 3).padding(-2))
                    .animation(.quick, value: focused)
            }
        }
    }
}
