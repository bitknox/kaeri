// The chat field's end while Send waits (three messages in five seconds is the most): "Wait 3 s",
// counting down, said once to VoiceOver as the wait starts. The line stays in the field.

import KaeriDesign
import KaeriStore
import SwiftUI

struct RoomSendWait: View {
    let room: RoomModel
    var size: CGFloat = 13

    var body: some View {
        if let until = room.sendWaitsUntil {
            TimelineView(.periodic(from: .now, by: 1)) { context in
                Text(RoomCopy.sendWait(room.sendWait(at: context.date)))
                    .font(.system(size: size).monospacedDigit())
                    .foregroundStyle(Palette.haze)
                    .lineLimit(1)
                    .fixedSize()
            }
            .accessibilityHidden(true)
            .onAppear { announce(until) }
            .onChange(of: until) { _, new in announce(new) }
        }
    }

    private func announce(_ until: Date) {
        let seconds = max(1, Int(until.timeIntervalSinceNow.rounded(.up)))
        AccessibilityNotification.Announcement(RoomCopy.sendWaitSpoken(seconds)).post()
    }
}
