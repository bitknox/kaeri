// The motion tokens from docs/native-ux.md. Springs for anything spatial, never a bounce;
// opacity on the fades. What the platform animates itself (navigation, sheets, menus, the tab
// bar, windows, full screen) keeps its own animation, and countdowns run linear, written in place.

import SwiftUI

extension Animation {
    /// Selection tint, segmented control, toggles, the row dim after marking watched.
    public static let quick = Animation.spring(duration: 0.2, bounce: 0)

    /// Content changes inside a screen: progress bars, Skip opening and Up Next appearing, list
    /// insert and remove, the Mac banner morph, and every Reduce Motion crossfade.
    public static let standard = Animation.spring(duration: 0.3, bounce: 0)

    /// Player controls appearing, artwork arriving, the first video frame over the poster, the
    /// Mac preview.
    public static let fadeIn = Animation.easeOut(duration: 0.2)

    /// A trailer coming out from under the art, as soon as it plays.
    public static let reveal = Animation.easeOut(duration: 0.3)

    /// Player controls hiding.
    public static let fadeOut = Animation.easeIn(duration: 0.3)
}

/// A crossfade: when `key` changes, the new content fades in (fadeIn, 200 ms) over the old one
/// fading out (fadeOut, 300 ms), both in place. Opacity only, so it stays under Reduce Motion. A
/// room member's name and their face's initial change this way after a rename.
public struct Crossfade<Key: Hashable, Content: View>: View {
    let key: Key
    let alignment: Alignment
    let content: Content

    public init(_ key: Key, alignment: Alignment = .leading, @ViewBuilder content: () -> Content) {
        self.key = key
        self.alignment = alignment
        self.content = content()
    }

    public var body: some View {
        ZStack(alignment: alignment) {
            content
                .id(key)
                .transition(.asymmetric(insertion: .opacity.animation(.fadeIn), removal: .opacity.animation(.fadeOut)))
        }
        .animation(.fadeOut, value: key)
    }
}
