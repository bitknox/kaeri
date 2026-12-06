// Settings' Your name in rooms row on the Mac (as on iPad): the field speaks as Name, with the
// privacy line as its hint, rather than the row taking both over and leaving the field only its
// placeholder (the room name board's api.md).

import AppKit
@testable import KaeriStore
@testable import KaeriUI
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

    @Test func theFieldIsNameWithThePrivacyLineAsItsHint() throws {
        let fields = elements(RoomNameSettingRow(), size: NSSize(width: 560, height: 120))
            .filter { $0.role == NSAccessibility.Role.textField.rawValue }
        #expect(fields.count == 1)
        let field = try #require(fields.first)
        #expect(field.label == RoomCopy.nameField)
        #expect(field.help == RoomCopy.nameLine)
        #expect(field.identifier == "room-name-setting")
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
