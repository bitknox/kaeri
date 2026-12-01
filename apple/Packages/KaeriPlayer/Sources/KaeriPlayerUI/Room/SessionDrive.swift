// The cross-device room session's driver inside the Fixtures app (`-KaeriDrive <folder>`): it
// takes one verb at a time from a file `apple/scripts/session-drive.sh` writes in the folder and
// carries it out through the same room and player actions the app's buttons call, then writes
// one answer line. Testing only: the release app has none of this.

#if FIXTURES
import Foundation
import KaeriDesign
import KaeriKit
import KaeriStore
#if os(macOS)
import AppKit
#endif
#if os(iOS)
import UIKit
#endif

/// Verbs from `<folder>/cmd-<id>` (one line: verb and arguments), each answered in
/// `<folder>/out-<id>`: `OK <verb> <epoch ms> [detail]` or `FAIL <verb> <reason>`.
@MainActor
public final class SessionDrive {
    public static let argument = "-KaeriDrive"
    /// `-KaeriMuted 1`: every player starts muted inside itself; the audio output keeps running,
    /// as the player's clock and the audio device are part of the session.
    public static let mutedArgument = "-KaeriMuted"
    /// The room's episode the starter opens: the brief's episode 7 of the finished title.
    static let episode = (id: AnilistId(900_001), number: "7")

    private let folder: URL
    private let store: AppStore
    private let player: PlayerModel
    private let home: URL?

    private init(folder: URL, store: AppStore, player: PlayerModel, home: URL?) {
        self.folder = folder
        self.store = store
        self.player = player
        self.home = home
    }

    /// Start taking verbs when the arguments name a folder. `home` is the engine's home, for `log`.
    public static func start(store: AppStore, player: PlayerModel, home: URL?) {
        let arguments = ProcessInfo.processInfo.arguments
        if let muted = arguments.firstIndex(of: mutedArgument), arguments.indices.contains(muted + 1),
           arguments[muted + 1] == "1" {
            player.startsMuted = true
        }
        guard let index = arguments.firstIndex(of: argument), arguments.indices.contains(index + 1) else { return }
        let folder = URL(filePath: arguments[index + 1], directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let drive = SessionDrive(folder: folder, store: store, player: player, home: home)
        drive.answer("ready", "OK ready \(now()) \(home?.path(percentEncoded: false) ?? "")")
        Task { @MainActor in await drive.loop() }
    }

    private func loop() async {
        while true {
            let files = (try? FileManager.default.contentsOfDirectory(atPath: folder.path(percentEncoded: false))) ?? []
            for name in files.filter({ $0.hasPrefix("cmd-") }).sorted() {
                let file = folder.appending(path: name)
                guard let line = try? String(contentsOf: file, encoding: .utf8) else { continue }
                try? FileManager.default.removeItem(at: file)
                let id = String(name.dropFirst(4))
                let words = line.trimmingCharacters(in: .whitespacesAndNewlines)
                    .split(separator: " ", maxSplits: 1).map(String.init)
                guard let verb = words.first else { continue }
                let rest = words.count > 1 ? words[1] : ""
                answer(id, await run(verb, rest))
            }
            try? await Task.sleep(for: .milliseconds(100))
        }
    }

    private func answer(_ id: String, _ line: String) {
        let out = folder.appending(path: "out-\(id)")
        let partial = folder.appending(path: ".out-\(id)")
        try? Data((line + "\n").utf8).write(to: partial)
        try? FileManager.default.moveItem(at: partial, to: out)
    }

    static func now() -> Int64 { Int64((Date.now.timeIntervalSince1970 * 1000).rounded()) }

    /// A failed join as one line: the engine's own words for a failure it explains.
    static func words(_ failure: RoomJoinFailure) -> String {
        switch failure {
        case .unreachable: "unreachable"
        case .full: "full"
        case .oldInvite: "old invite"
        case .replaced: "replaced"
        case .noAnswer: "no answer"
        case .failed(let reason): "\"\(reason)\""
        }
    }

    private func waited(_ seconds: Double, _ condition: () -> Bool) async -> Bool {
        let deadline = Date.now.addingTimeInterval(seconds)
        while !condition() {
            if Date.now > deadline { return false }
            try? await Task.sleep(for: .milliseconds(100))
        }
        return true
    }

    private var room: RoomModel { store.room }
    /// Each panel verb a new state, so the same tab can be asked for again.
    private var panelSerial = 100

    private func run(_ verb: String, _ rest: String) async -> String {
        func ok(_ detail: String = "") -> String { "OK \(verb) \(Self.now())" + (detail.isEmpty ? "" : " \(detail)") }
        func fail(_ reason: String) -> String { "FAIL \(verb) \(reason)" }
        switch verb {
        case "start":
            guard !room.inRoom else { return fail("already in a room") }
            if !player.isPresented {
                store.send(.play(id: Self.episode.id, episode: Self.episode.number))
                guard await waited(15, { player.isPresented && player.hasPicture }) else {
                    return fail("the episode did not open")
                }
            }
            let id = player.staged?.id ?? Self.episode.id
            let number = player.staged?.episode ?? Self.episode.number
            room.start(id: id, episode: number, name: rest.isEmpty ? nil : rest)
            guard await waited(15, { !(room.view?.link ?? "").isEmpty }) else { return fail("no room after 15 s") }
            return ok(room.view?.link ?? "")
        case "start-closed":
            // A room started from the title, before the player opens: the player then loads
            // under the room, which waits for this device while it does.
            guard !room.inRoom else { return fail("already in a room") }
            guard !player.isPresented else { return fail("the player is open") }
            room.start(id: Self.episode.id, episode: Self.episode.number, name: rest.isEmpty ? nil : rest)
            guard await waited(15, { !(room.view?.link ?? "").isEmpty }) else { return fail("no room after 15 s") }
            return ok(room.view?.link ?? "")
        case "open-link":
            // An invite opened from outside, as the window's link handler does it: the invite
            // looked into, and Watch together brought up. Nothing is joined.
            room.open(invite: rest)
            room.placeShown = true
            guard await waited(18, { room.invitation != nil || room.joinFailed != nil || room.inRoom }) else {
                return fail("the invite showed nothing in 18 s")
            }
            if let failure = room.joinFailure { return ok("failed: \(Self.words(failure))") }
            return ok(room.invitation != nil ? "invited" : "in-room")
        case "accept":
            // Join the room, on the invitation an opened link showed.
            guard room.invitation != nil else { return fail("no invitation") }
            room.accept()
            guard await waited(25, { room.inRoom || room.joinFailure != nil }) else {
                return fail("not in the room 25 s after Join the room")
            }
            if let failure = room.joinFailure { return ok("failed: \(Self.words(failure))") }
            return ok("in-room")
        case "join":
            let parts = rest.split(separator: " ", maxSplits: 1).map(String.init)
            guard let link = parts.first, !link.isEmpty else { return fail("no invite") }
            let name = parts.count > 1 ? parts[1] : nil
            guard !room.inRoom else { return fail("already in a room") }
            // As an opened link: the room's place comes up, where a join that fails says why.
            room.placeShown = true
            room.open(invite: link)
            guard await waited(18, { room.invitation != nil || room.joinFailed != nil }) else {
                return fail("the invite showed nothing in 18 s")
            }
            if let failure = room.joinFailure { return fail("the invite failed: \(Self.words(failure))") }
            room.accept(name: name)
            // A join no one answers ends by itself, with why, within 20 s.
            guard await waited(25, { room.inRoom || room.joinFailure != nil }) else {
                return fail("not in the room 25 s after Join")
            }
            if let failure = room.joinFailure { return fail("the join failed: \(Self.words(failure))") }
            let joinedLink = room.view?.link ?? ""
            // In a room already under way, the join is done once this player's picture is up
            // within 2 s of the room's place: a seek before that lands in its catch-up.
            guard room.view?.started == true else { return ok("\(joinedLink) picture=- (not started)") }
            let joined = Self.now()
            let caughtUp = await waited(20, {
                player.isPresented && player.hasPicture && abs(player.position - room.position(at: Self.now())) <= 2
            })
            let took = Self.now() - joined
            let off = player.position - room.position(at: Self.now())
            guard caughtUp else {
                return fail(String(format: "in the room, but no picture within 2 s of the room's place after %lld ms (player %@, %.3f s off)",
                                   took, player.isPresented ? (player.hasPicture ? "up" : "no picture") : "closed", off))
            }
            return ok(String(format: "%@ picture=%lld off=%.3f", joinedLink, took, off))
        case "play":
            guard room.inRoom else { return fail("not in a room") }
            if room.view?.started == false {
                room.play()
            } else if player.isPresented, player.paused {
                player.togglePause()
            } else if !player.isPresented {
                room.setPlaying(true)
            }
            return ok()
        case "pause":
            guard room.inRoom else { return fail("not in a room") }
            if player.isPresented {
                if !player.paused { player.togglePause() }
            } else {
                room.setPlaying(false)
            }
            return ok()
        case "seek":
            guard let to = Double(rest) else { return fail("seek needs seconds") }
            guard player.isPresented else { return fail("no player") }
            player.seek(to: to)
            return ok(String(format: "%.1f", to))
        case "dont-wait":
            guard room.inRoom else { return fail("not in a room") }
            // Only what the buttons can say: Don't wait is for me, shown while the room waits
            // for this device; Carry on, for the others, once the wait has run long enough.
            guard room.view?.canDontWait == true else { return fail("no Don't wait: the room isn't waiting for this device") }
            room.dontWait()
            return ok()
        case "carry-on":
            guard room.inRoom else { return fail("not in a room") }
            guard room.view?.canCarryOn == true else { return fail("no Carry on: nobody is waited for long enough yet") }
            room.carryOn()
            return ok()
        case "chat":
            guard room.inRoom else { return fail("not in a room") }
            guard !rest.isEmpty else { return fail("nothing to say") }
            room.draft = rest
            // As a person's Send: while it waits the line stays in the field and nothing goes.
            guard room.say() else { return fail("Send waits \(room.sendWait()) s, the line stays in the field") }
            // The engine answers every Say with the chat's state, a refusal first when it refused.
            guard await waited(2, { room.sending == nil }) else { return fail("no answer from the room in 2 s") }
            if room.draft.hasPrefix(rest.trimmingCharacters(in: .whitespacesAndNewlines)) {
                return fail("refused, Send waits \(room.sendWait()) s, the line is back in the field")
            }
            return ok()
        case "react":
            // laugh, gasp, clap or cry: as the reaction buttons, then the line your own gets
            // once a relay echoes it ("You laughed at 12:04").
            guard room.inRoom else { return fail("not in a room") }
            guard let reaction: Reaction = ["laugh": .laugh, "gasp": .gasp, "clap": .clap, "cry": .cry][rest] else {
                return fail("laugh, gasp, clap or cry")
            }
            let before = room.lines.count
            room.react(reaction)
            func own() -> String? {
                for line in room.lines.dropFirst(before) {
                    if case .reaction(let from, let kind, let at, true) = line.kind { return RoomCopy.reacted(from, kind, at, you: true) }
                }
                return nil
            }
            guard await waited(5, { own() != nil }), let said = own() else { return fail("no line of your own in 5 s") }
            return ok("\(said) · ticks \(room.marks.count)")
        case "next":
            guard room.inRoom else { return fail("not in a room") }
            if room.view?.upNext != nil {
                room.playNextNow()
                return ok("up next")
            }
            guard player.isPresented, let number = player.staged?.episode, let n = Int(number) else {
                return fail("no Up next and no episode playing")
            }
            // No Up next yet: the next episode from the player's Episodes, as a viewer would pick it.
            player.playEpisode(String(n + 1), fromStart: true)
            guard await waited(15, { player.staged?.episode == String(n + 1) }) else {
                return fail("no Up next, and episode \(n + 1) from Episodes did not play in 15 s")
            }
            return ok("episode \(n + 1)")
        case "new-invite":
            guard room.inRoom else { return fail("not in a room") }
            let old = room.view?.link
            room.newInvite()
            guard await waited(15, { room.view?.link != old && !(room.view?.link ?? "").isEmpty }) else {
                return fail("no new link in 15 s")
            }
            return ok(room.view?.link ?? "")
        case "leave":
            guard room.inRoom else { return fail("not in a room") }
            room.leaving = nil
            room.leave()
            guard await waited(10, { !room.inRoom }) else { return fail("still in the room 10 s after Leave") }
            return ok()
        case "place-join":
            // Watch together's Join with `rest` in its field, as its button: from a room it asks
            // Leave the room? first.
            room.placeShown = true
            room.joinText = rest
            room.leavingFirst(.join)
            return ok(room.afterLeaving == nil ? "asked=no" : "asked=yes")
        case "answer-leave":
            // Leave, answered to that question.
            guard room.afterLeaving != nil else { return fail("nothing asked") }
            // The room being left still counts as in a room until its Left lands: wait for another.
            let old = room.view?.roomId
            room.leaveAndGo()
            guard await waited(25, { (room.inRoom && room.view?.roomId != old) || room.joinFailure != nil }) else {
                return fail("no new room and no failure 25 s after Leave")
            }
            if let failure = room.joinFailure { return ok("failed: \(Self.words(failure))") }
            return ok(room.view?.link ?? "")
        case "close-player":
            // The player's chevron in a room: the player folds into the bar, the room stays.
            guard room.inRoom else { return fail("not in a room") }
            room.keepRoom()
            guard await waited(8, { !room.playerShown }) else { return fail("the player still up 8 s on") }
            return ok()
        case "open-invite":
            // An invite link opened from outside, as the window's URL handler takes it (the
            // Fixtures app registers no scheme): the room's place, and the link in the room.
            guard !rest.isEmpty else { return fail("no invite") }
            room.open(invite: rest)
            // A change the place's watcher sees, even when the place was shown before.
            room.placeShown = false
            await Task.yield()
            room.placeShown = true
            return ok("in=\(room.inRoom ? "yes" : "no") field=\(room.joinText)")
        case "move":
            // Invite ▸ Move to a new room…
            guard room.inRoom else { return fail("not in a room") }
            room.startMove()
            return ok()
        case "turn":
            // sideways or upright: what the room's full screen buttons ask for (iPhone).
            #if os(iOS)
            guard rest == "sideways" || rest == "upright" else { return fail("sideways or upright") }
            if rest == "sideways" { PhoneOrientation.turnSideways() } else { PhoneOrientation.turnUpright() }
            try? await Task.sleep(for: .seconds(1))
            return ok(rest)
            #else
            return fail("turn is for the iPhone")
            #endif
        case "controls":
            // The player's controls held up (`off` lets them hide again), as Fixtures pins them.
            guard player.isPresented else { return fail("no player") }
            player.pinnedControls = rest != "off"
            return ok()
        case "scrub":
            // A finger held on the seek line at `rest` seconds, as a press-and-drag stops there:
            // the preview shows the frame there once it settles. `end` lifts the finger.
            guard player.isPresented else { return fail("no player") }
            if rest == "end" { player.endScrub(); return ok() }
            guard let seconds = Double(rest) else { return fail("scrub <seconds>|end") }
            player.pinnedControls = true
            player.scrub(to: seconds)
            await player.preview.settled()
            return ok(String(format: "%.3f preview=%@", seconds, player.preview.ready ? "ready" : "waiting"))
        case "hover":
            // The pointer resting over the seek line at `rest` seconds (Mac, iPad): the time and
            // the preview's frame show, the playback and the room stay where they are. `off`
            // takes the pointer away.
            guard player.isPresented else { return fail("no player") }
            if rest == "off" { player.hover(at: nil); return ok() }
            guard let seconds = Double(rest) else { return fail("hover <seconds>|off") }
            player.pinnedControls = true
            player.hover(at: seconds)
            await player.preview.settled()
            return ok(String(format: "%.3f preview=%@", seconds, player.preview.ready ? "ready" : "waiting"))
        case "speed-watch":
            // Up to `rest` seconds (60 by default), the first moment mpv plays at another rate
            // than the speed control reads: a room's nudge. Prints both, or that none came.
            guard player.isPresented else { return fail("no player") }
            let limit = Double(rest) ?? 60
            let start = ContinuousClock.now
            while ContinuousClock.now - start < .seconds(limit) {
                if abs(player.rate - player.speed) > 0.001 {
                    return ok("nudge speed=\(speedLabel(player.speed)) rate=\(player.rate) at=\(Self.now())")
                }
                try? await Task.sleep(for: .milliseconds(100))
            }
            return ok("none in \(Int(limit)) s speed=\(speedLabel(player.speed)) rate=\(player.rate)")
        case "hover-tick":
            // The pointer over the seek line at the room's newest reaction, as a person hovers a
            // tick, with the controls held up; prints the bubble's label as the line draws it,
            // ticks merged at its width. `off` takes the pointer away.
            guard player.isPresented else { return fail("no player") }
            if rest == "off" { player.hover(at: nil); return ok() }
            guard let mark = room.marks.last else { return fail("no reaction on the seek line") }
            player.pinnedControls = true
            player.hover(at: mark.at)
            await player.preview.settled()
            try? await Task.sleep(for: .milliseconds(300))
            guard let duration = player.duration, player.seekLineWidth > 0 else { return fail("no seek line drawn") }
            let label = SeekLine.tickLabel(room, at: mark.at, duration: duration, width: player.seekLineWidth)
            return ok(String(format: "%.3f width=%.0f ", mark.at, player.seekLineWidth) + (label ?? "no tick"))
        case "panel":
            // sources or episodes: the player's Episodes and Sources panel on that tab.
            guard player.isPresented else { return fail("no player") }
            guard rest == "sources" || rest == "episodes" else { return fail("sources or episodes") }
            panelSerial += 1
            player.panelShot = PanelShot(tab: rest == "sources" ? .sources : .episodes, serial: panelSerial)
            player.requestMenu(.episodes)
            return ok(rest)
        case "place-rejoin":
            // Rejoin on the first recent room, as place-join presses Join.
            // Watch together's page loads its recent rooms as it opens.
            room.placeShown = true
            if room.recent.isEmpty { room.loadRecent() }
            for _ in 0..<50 where room.recent.isEmpty { try? await Task.sleep(for: .milliseconds(100)) }
            guard let recent = room.recent.first else { return fail("no recent room") }
            room.leavingFirst(.rejoin(recent))
            return ok("asked=\(room.afterLeaving != nil ? "yes" : "no") \(recent.roomId)")
        case "place-fill":
            // Watch together with `rest` in Join a room's field, not pressed.
            room.placeShown = true
            room.joinText = rest
            return ok()
        case "type":
            // `rest` typed where the keys go now, as a key press would insert it: the room's
            // draft says whether that was the room's field.
            #if os(macOS)
            let window = NSApp.keyWindow ?? NSApp.mainWindow ?? NSApp.windows.first { $0.isVisible }
            guard let editor = window?.firstResponder as? NSTextView else {
                return fail("no text field has the keys (\(window?.firstResponder.map { String(describing: type(of: $0)) } ?? "none"))")
            }
            editor.insertText(rest, replacementRange: editor.selectedRange())
            #else
            UIApplication.shared.sendAction(#selector(UIKeyInput.insertText(_:)), to: nil, from: rest as NSString, for: nil)
            #endif
            try? await Task.sleep(for: .milliseconds(200))
            return ok("draft=\(room.draft)")
        case "say-key":
            // C, or Playback ▸ Say Something…
            guard room.inRoom else { return fail("not in a room") }
            player.requestChat()
            return ok()
        case "popover":
            // invite, details, relays or none: what the column's buttons open.
            guard room.inRoom else { return fail("not in a room") }
            switch rest {
            case "invite": room.popover = .invite
            case "details": room.popover = .details
            case "relays": room.popover = .editRelays
            case "none": room.popover = nil
            default: return fail("invite, details, relays or none")
            }
            return ok(rest)
        case "column":
            // on or off: the bar's room button, the column shown or hidden.
            guard room.active else { return fail("not in a room") }
            guard rest == "on" || rest == "off" else { return fail("on or off") }
            room.shown = rest == "on"
            // The player's watcher of the column's place runs on the next update.
            try? await Task.sleep(for: .milliseconds(400))
            return ok("popover=\(room.popover.map { "\($0)" } ?? "none") holdsKeys=\(room.holdsKeys)")
        case "pos":
            guard player.isPresented else { return fail("no player") }
            let state = player.paused ? "paused" : "playing"
            return ok(String(format: "%.3f %@ picture=%@ room=%@ episode=%@ muted=%@", player.position, state,
                             player.hasPicture ? "yes" : "no", room.inRoom ? "in" : "out", player.staged?.episode ?? "-",
                             player.muted ? "yes" : "no")
                + " speed=\(speedLabel(player.speed)) rate=\(player.rate)")
        case "upscaling":
            // The Simulators' emulated GPU can't run the upscaling shaders in real time.
            guard ["off", "natural", "sharp"].contains(rest) else { return fail("off, natural or sharp") }
            store.setSetting(.upscaling, to: .str(rest))
            return ok(rest)
        case "status":
            let you = room.you.map { "\($0.name) \($0.state)" } ?? "-"
            return ok("room=\(room.inRoom ? "in" : "out") started=\(room.view?.started ?? false) "
                + "playing=\(room.view?.playing ?? false) members=\(room.members.count) you=\(you) "
                + "player=\(player.isPresented ? "up" : "closed") "
                + "line=\(room.status(now: Self.now()).title) / \(room.status(now: Self.now()).detail)")
        case "home":
            return ok(home?.path(percentEncoded: false) ?? "")
        #if os(macOS)
        case "window":
            // `<id> <x>,<y>,<w>,<h> space=active|other mini=yes|no covered=yes|no`: the bounds in
            // points from the main display's top left, as `screencapture -R` takes them, and
            // whether another window lies over any of it (a region capture would show that one).
            let window = NSApp.windows.first { ($0.isVisible || $0.isMiniaturized) && $0.canBecomeMain }
            guard let window else { return fail("no window") }
            let top = NSScreen.screens.first?.frame.height ?? 0
            let frame = window.frame
            let bounds = CGRect(x: frame.minX, y: top - frame.maxY, width: frame.width, height: frame.height)
            let above = (CGWindowListCopyWindowInfo([.optionOnScreenAboveWindow], CGWindowID(window.windowNumber))
                as? [[String: Any]]) ?? []
            let covered = above.contains { info in
                guard (info[kCGWindowLayer as String] as? Int) == 0,
                      let rect = info[kCGWindowBounds as String] as? NSDictionary,
                      let other = CGRect(dictionaryRepresentation: rect as CFDictionary) else { return false }
                return other.intersects(bounds)
            }
            return ok("\(window.windowNumber) \(Int(bounds.minX)),\(Int(bounds.minY)),\(Int(bounds.width)),\(Int(bounds.height))"
                + " space=\(window.isOnActiveSpace ? "active" : "other") mini=\(window.isMiniaturized ? "yes" : "no")"
                + " covered=\(covered ? "yes" : "no")")
        case "size":
            // `size 900x600`: the window's content, so a run on a shared Mac stays small.
            let parts = rest.split(separator: "x").compactMap { Double($0) }
            guard parts.count == 2 else { return fail("size needs WxH") }
            guard let window = NSApp.windows.first(where: { $0.isVisible && $0.canBecomeMain }) else { return fail("no window") }
            window.setContentSize(NSSize(width: parts[0], height: parts[1]))
            return ok("\(Int(parts[0]))x\(Int(parts[1]))")
        case "background":
            NSApp.hide(nil)
            return ok()
        case "foreground":
            NSApp.unhide(nil)
            NSApp.activate()
            return ok()
        #endif
        default:
            return fail("unknown verb")
        }
    }
}
#endif
