// Settings rows that hold a text field, on the Mac (as on iPad): the field is the row's one stop.
// Your name in rooms speaks as the row's title, with the privacy line and, while empty, what
// others see as its hint (the 0.6.1 name a11y board); the title and note are not stops of their
// own. Devices' Name keeps its own label rather than the row taking it over.

import AppKit
@testable import KaeriStore
@testable import KaeriUI
import KaeriStrings
import SwiftUI
import Testing

@MainActor
@Suite(.timeLimit(.minutes(1)))
struct RoomNameSettingAccessibilityTests {
    let store = AppStore()
    let navigator = Navigator()

    struct Element {
        let role: String
        let label: String
        let help: String
        let identifier: String
    }

    @Test func theFieldIsTheRowsTitleWithThePrivacyAndEmptyLinesAsItsHint() throws {
        let all = elements(RoomNameSettingRow(), size: NSSize(width: 560, height: 120))
        let fields = all.filter { $0.role == NSAccessibility.Role.textField.rawValue }
        #expect(fields.count == 1)
        let field = try #require(fields.first)
        #expect(field.label == RoomCopy.nameTitle)
        #expect(field.help == RoomCopy.nameHint(empty: true, device: store.room.deviceWord))
        #expect(field.help.hasPrefix(RoomCopy.nameLine))
        #expect(field.identifier == "room-name-setting")
        // The title and the privacy note are said by the field, not as text of their own.
        let texts = all.filter { $0.role == NSAccessibility.Role.staticText.rawValue }
        #expect(!texts.contains { $0.label == RoomCopy.nameTitle || $0.label == RoomCopy.nameLine })
    }

    @Test func devicesNameIsATextFieldCalledName() throws {
        let all = elements(SettingsRow(title: L.devicesName, contains: true) { DeviceNameField() },
                           size: NSSize(width: 560, height: 80))
        let fields = all.filter { $0.role == NSAccessibility.Role.textField.rawValue }
        #expect(fields.count == 1)
        #expect(try #require(fields.first).label == L.devicesName)
        let texts = all.filter { $0.role == NSAccessibility.Role.staticText.rawValue }
        #expect(!texts.contains { $0.label == L.devicesName })
    }

    /// Every element in the accessibility tree of `view`, hosted in a window off the screen.
    private func elements(_ view: some View, size: NSSize) -> [Element] {
        _ = NSApplication.shared
        // SwiftUI builds its accessibility tree only for a client; this asks for it in this
        // process, as VoiceOver's presence would.
        NSApplication.shared.accessibilitySetValue(
            true, forAttribute: NSAccessibility.Attribute(rawValue: "AXEnhancedUserInterface"))
        let window = NSWindow(
            contentRect: NSRect(x: -20_000, y: -20_000, width: size.width, height: size.height), styleMask: [.borderless],
            backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: view
            .frame(width: size.width, height: size.height, alignment: .topLeading)
            .environment(store)
            .environment(navigator))
        window.alphaValue = 0
        window.orderFrontRegardless()
        defer { window.close() }
        runAwake(0.5)
        var found: [Element] = []
        func walk(_ node: Any, depth: Int) {
            // Read by name: the protocol's accessors are optional, and Swift can't pick between
            // their overloads on an element of an unknown class.
            func read(_ key: String) -> Any? {
                guard let node = node as? NSObject, node.responds(to: Selector(key)) else { return nil }
                return node.value(forKey: key)
            }
            guard depth < 40 else { return }
            found.append(Element(
                role: read("accessibilityRole") as? String ?? "",
                label: read("accessibilityLabel") as? String ?? "",
                help: read("accessibilityHelp") as? String ?? "",
                identifier: read("accessibilityIdentifier") as? String ?? ""))
            for child in read("accessibilityChildren") as? [Any] ?? [] { walk(child, depth: depth + 1) }
        }
        walk(window.contentView as Any, depth: 0)
        return found
    }
}
