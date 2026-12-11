// The room this device is in: the video's people, their states, the room's line and its chat
// (the room board, v5). The engine works out every state (the room's FFI: RoomView, RoomMember,
// Command.room); this keeps what it said and words it for the screens, which never hold English
// of their own.

import Foundation
import KaeriKit
import Observation

/// How a face's ring is drawn: solid with the room, an arc while the room waits for them, none
/// (and the face dimmed) when they are not with the room.
public enum RoomRing: Equatable, Sendable {
    /// Water: watching, behind, or ready before play.
    case with
    /// Haze: the room is paused.
    case paused
    /// The room waits for them: the arc fills toward the 20 s cap.
    case waiting(Double)
    case none
}

/// What a face shows for one member.
public struct RoomFaceLook: Equatable, Sendable {
    public var ring: RoomRing
    /// The initials' opacity: 1 with the room, 0.5 not with it, 0.35 gone.
    public var dim: Double
    /// They paused the room.
    public var pauseBadge: Bool
    /// An error on their side: the vermilion dot.
    public var error: Bool

    public init(ring: RoomRing, dim: Double, pauseBadge: Bool, error: Bool) {
        self.ring = ring
        self.dim = dim
        self.pauseBadge = pauseBadge
        self.error = error
    }
}

/// The room's line: what is happening, in words, and the one thing to press when there is one.
public struct RoomStatus: Equatable, Sendable {
    public enum Action: Equatable, Sendable {
        /// Carry on without them, from 20 s: whom it leaves behind.
        case carryOn([String])
        /// Before play, from 20 s.
        case start([String])
        /// An invite opened: Join the room (or Join anyway) and Not now.
        case join(over: Bool)
        /// Someone moved the room and ticked you.
        case goAlong
    }

    public var title: String
    public var detail: String
    public var action: Action?
    /// The room holds for someone: the line is about a wait.
    public var waits: Bool
}

/// What leaving asks about.
public enum RoomLeaveAsk: Equatable, Sendable {
    /// Leave, from the column or More.
    case leave
    /// ⌘W or the window's close: Leave, Keep the room or Cancel.
    case close
    /// ⌘Q on a Mac with the player up: Cancel or Leave, and Leave quits.
    case quit
}

/// A Join or Rejoin pressed in Watch together while in a room: it waits on Leave the room?.
public enum RoomAfterLeaving: Equatable, Sendable {
    case join
    case rejoin(RecentRoom)
}

/// Which of the column's popovers is open.
public enum RoomPopover: Equatable, Sendable {
    case invite
    case details
    case editRelays
}

@Observable @MainActor
public final class RoomModel {
    /// The room, or nil outside one.
    public internal(set) var view: RoomView?
    /// Its members, this device first.
    public internal(set) var members: [RoomMember] = []
    /// The conversation, oldest first, without muted members' lines.
    public internal(set) var lines: [RoomLine] = []
    /// Settings ▸ Relays: the list for new rooms and the spares, once the engine has said.
    public internal(set) var relaySettings: RoomRelaySettings?
    /// Where people reacted in this episode, for the seek bar's ticks (muted members' left out).
    public internal(set) var marks: [RoomReactionMark] = []
    /// The chat is off in Settings: no lines or field over the video.
    public internal(set) var chatHidden = false
    /// Hide chat in rooms: lines, reactions and their ticks stay off the screen and the field is
    /// gone; the people stay. The setting holds until the room says so itself.
    public var chatOff: Bool { chatHidden || hidesChat }
    /// A question or popover is over the player: it has the keys, and nothing plays, seeks or
    /// skips behind it.
    public var holdsKeys: Bool { leaving != nil || moving || popover != nil || naming }
    /// The popover open closes on a click outside: Invite and Details, which have nothing to
    /// lose. Edit relays holds edits not yet saved.
    public var popoverClosesOutside: Bool { popover.map { $0 != .editRelays } ?? false }
    /// The lines the conversation shows: with the chat off, only what the room itself says.
    public var shownLines: [RoomLine] {
        guard chatOff else { return lines }
        return lines.filter { if case .system = $0.kind { true } else { false } }
    }
    /// Your line no relay echoed: the conversation ends "Couldn't send · Try again" until it goes
    /// or a late echo puts it in the conversation after all (F60, F59).
    public internal(set) var unsent: String?
    /// The unsent line's row, not with the chat off.
    public var shownUnsent: String? { chatOff ? nil : unsent }
    /// An invite opened and not joined yet.
    public internal(set) var invitation: RoomInvitation?
    /// Someone moved the room and ticked this member.
    public internal(set) var offer: RoomMoveOffer?
    /// The rooms kept on this device, newest first.
    public internal(set) var recent: [RecentRoom] = []
    /// A pasted link that led nowhere, and why.
    public internal(set) var joinFailed: String?
    public internal(set) var joinFailure: RoomJoinFailure?
    /// That failure again, to say over the player while it covers Watch together's page: set
    /// when a Join or an opened invite fails, and gone once read or when the next one starts.
    public internal(set) var failureNotice: RoomJoinFailure?

    /// The failure said over the player was read (Done), or the player opened after it.
    public func noticeRead() { failureNotice = nil }
    /// How many sources this device looked in for the room's episode.
    public var sourceCount: Int { countSources() }
    /// The room is in the episode's opening: Skip opening shows for everyone, and skips to here.
    public var skipTo: Double?
    public var skipShown: Bool { skipTo != nil }
    /// What this device's sources list for the room's episode, while choosing one.
    public internal(set) var choices: [SourceCandidate] = []
    public var chosen: String?
    /// The episode whose sources Choose a source asked for: its answer can come before the room
    /// says you are choosing.
    private var asked: (id: AnilistId, episode: String)?

    // MARK: What the screens have open

    /// Watch together's page, pushed on Home on iPhone and in a narrow window.
    public var placeShown = false
    /// Settings › Hide chat, kept on this device and handed to every room it joins.
    public var hidesChat: Bool = UserDefaults.standard.bool(forKey: RoomModel.hidesChatKey) {
        didSet {
            UserDefaults.standard.set(hidesChat, forKey: Self.hidesChatKey)
            if inRoom { act(.hideChat(hidden: hidesChat)) }
        }
    }
    static let hidesChatKey = "kaeri.hideChat"

    /// The column beside the video on Mac (and iPad in a regular width).
    public var shown = true
    /// Fixtures: a room scene is staged as it should look (its player up with a picture). UI
    /// tests wait for it before they touch the room.
    public var staged = false
    public var popover: RoomPopover?
    public var leaving: RoomLeaveAsk?
    /// Watch together's Join or Rejoin, asked Leave the room? first.
    public var afterLeaving: RoomAfterLeaving?
    public var moving = false
    /// Who Move to a new room takes, by member id.
    public var moveTicks: Set<String> = []
    /// The phone's room folded into the bar over the tabs.
    public var folded = false
    public var draft = ""
    /// Send waits until then: three messages in five seconds is the most, and the line stays in
    /// the field meanwhile. Nil once Send may go again.
    public private(set) var sendWaitsUntil: Date?
    /// The line Send gave the engine, until the engine says what became of it: a refusal puts it
    /// back in the field.
    public private(set) var sending: String?
    @ObservationIgnored private var sendWaitEnds: Task<Void, Never>?
    /// Say something (the menus, or C): the room's field takes the keyboard once it is on screen.
    /// The field that takes it clears it, so a column that appears with the ask still gets it.
    public var chatWanted = false
    /// Sideways on iPhone: the chat field is open over the video.
    public var writing = false
    /// The Join field on the place.
    public var joinText = ""
    /// The last change anyone made, for the full screen strip's 8 s.
    public private(set) var changedAt: Date = .distantPast

    // MARK: Your name in rooms

    /// The name this device goes by in every room, once the engine has said (`Event.roomName`).
    public internal(set) var name: RoomNameView?
    /// The name editor is open: from your own row or face, its menu, More, Set a name or the
    /// invite's Change.
    public var naming = false
    /// The editor's field, cleaned as it is typed.
    public var nameDraft = ""

    /// Rooms Rejoin found quiet, by room id.
    private var quiet: Set<String> = []
    private var kept: [KaeriKit.RoomRecent] = []
    /// What a Join or a Rejoin is waiting on: a failure is about it.
    private var joining: String?
    private var rejoining: String?

    /// A Join from Watch together is under way: its button says Joining… until the room answers.
    public var joiningNow: Bool { joining != nil }

    /// A Rejoin of `roomId` is under way: its row's button says Joining… until the room answers.
    public func rejoiningNow(_ roomId: String) -> Bool { rejoining == roomId }
    /// The invite this room was joined by: a join no one answered ends after RoomJoined, and
    /// says why where a failed join does.
    private var joinedBy: String?
    /// A recent room looked into from Watch together: its glimpse isn't an invitation.
    private var lookingIn: String?
    /// The invite looked into: only its glimpse or failure is answered.
    private var peeked: String?

    @ObservationIgnored public var send: @MainActor (Command) -> Void = { _ in }
    @ObservationIgnored public var countSources: @MainActor () -> Int = { 0 }
    /// The player shows the room: ⌘W asks there.
    @ObservationIgnored public var playerShown = false {
        didSet {
            guard !playerShown, let next = afterPlayer else { return }
            afterPlayer = nil
            next()
        }
    }
    /// Where Open sources or Search titles goes once the player is gone: a page opened under a
    /// player closing would be lost under it, or refused while a phone's cover still goes.
    @ObservationIgnored private var afterPlayer: (@MainActor () -> Void)?
    /// Closes the player, for Leave and Keep the room from ⌘W.
    @ObservationIgnored public var closesPlayer: @MainActor () -> Void = {}
    /// Quits the app once the room is left on the way out (⌘Q's Leave).
    @ObservationIgnored public var quits: @MainActor () -> Void = {}
    /// The room was left to quit: the quit that follows asks nothing more.
    @ObservationIgnored public private(set) var leftToQuit = false
    /// Open sources and Search titles, from no source: the app's own places.
    @ObservationIgnored public var showSources: @MainActor () -> Void = {}
    @ObservationIgnored public var showSearch: @MainActor (String) -> Void = { _ in }

    public init() {}

    public var inRoom: Bool { view != nil }
    /// The room or its invitation is on screen.
    public var active: Bool { view != nil || invitation != nil }
    public var you: RoomMember? { members.first(where: \.you) }

    /// The members, you first, the rest in join order. Someone who left stays for the few seconds
    /// the engine keeps them, for their dimmed Left row.
    public var people: [RoomMember] {
        members.filter(\.you) + members.filter { !$0.you }
    }

    /// How many are in the room: someone who left no longer counts, while their Left row still
    /// shows (F95).
    public var here: Int { members.count { $0.state != .left } }

    /// The phone's header: the episode and how many are in the room.
    public var headerLine: String { RoomCopy.inTheRoom(view?.episodeNumber ?? "", here) }

    // MARK: Words

    /// The room's position now, in seconds.
    public func position(at nowMs: Int64) -> Double {
        guard let view else { return 0 }
        let position = view.position ?? 0
        guard view.playing, view.positionAtMs > 0 else { return position }
        return position + Double(nowMs - view.positionAtMs) / 1000
    }

    /// How long someone has been in their state, whole seconds.
    public static func seconds(since: Int64?, now: Int64) -> Int {
        guard let since else { return 0 }
        return max(0, Int((now - since) / 1000))
    }

    /// Whom the room waits for.
    public var waitingFor: [String] { view?.waiting.map(\.name) ?? [] }

    private func waitSeconds(_ now: Int64) -> Int {
        // From the first waited person's start, as their row counts (the engine lists them oldest
        // first); waitShownAtMs only says when the wait showed.
        Self.seconds(since: view?.waiting.first?.sinceMs, now: now)
    }

    /// The room's line.
    public func status(now: Int64) -> RoomStatus {
        if let invitation {
            // An invite made with no name chosen carries none: "You're invited".
            let title = invitation.by.map(RoomCopy.invitedBy) ?? RoomCopy.invited
            return invitation.over
                ? RoomStatus(
                    title: title, detail: RoomCopy.overCap(invitation.names.count),
                    action: .join(over: true), waits: false)
                // The show and episode are the card's to say, once (call 17): no line under it.
                : RoomStatus(title: title, detail: "", action: .join(over: false), waits: false)
        }
        guard let view else { return RoomStatus(title: "", detail: "", action: nil, waits: false) }
        if let offer {
            return RoomStatus(
                title: RoomCopy.movedTheRoom(offer.by),
                detail: RoomCopy.goAlongAsk(offer.names, Self.clock(position(at: now))), action: .goAlong, waits: false)
        }
        if let moved = view.moved {
            return RoomStatus(title: RoomCopy.movedToNew(moved.by), detail: RoomCopy.wentAlong(moved.went), action: nil, waits: false)
        }
        if case .reconnecting = view.connection {
            return RoomStatus(title: RoomCopy.reconnectingToRoom, detail: RoomCopy.noRelay, action: nil, waits: false)
        }
        if let me = you, me.state == .behind {
            let detail = Self.behindSeconds(me.behindS).map(RoomCopy.youreBehind) ?? RoomCopy.catchingUp
            return RoomStatus(title: RoomCopy.watchingTogether, detail: detail, action: nil, waits: false)
        }
        let waiting = waitingFor
        let secs = waitSeconds(now)
        if let yours = view.waiting.first(where: \.you) {
            let others = members.filter { !$0.you && $0.state != .left }.map(\.name)
            // Alone in the room nobody waits on you: the second line is why it waits.
            let detail = others.isEmpty ? Self.reason(yours.reason, secs) : RoomCopy.areWaiting(others, secs)
            return RoomStatus(title: RoomCopy.pausedForYou, detail: detail, action: nil, waits: true)
        }
        if !view.started {
            if let n = view.startingIn(now: now) {
                return RoomStatus(title: RoomCopy.startingIn(n), detail: RoomCopy.everyoneReady, action: nil, waits: false)
            }
            if waiting.isEmpty {
                return RoomStatus(title: RoomCopy.notStarted, detail: RoomCopy.playStartsIt, action: nil, waits: false)
            }
            if view.canCarryOn {
                return RoomStatus(title: Self.still(view, waiting), detail: RoomCopy.waited(secs), action: .start(waiting), waits: true)
            }
            return RoomStatus(
                title: RoomCopy.startingWhen(waiting), detail: RoomCopy.loading(secs), action: nil, waits: true)
        }
        if let up = view.upNext, up.cancelledBy == nil, let ends = up.endsAtMs {
            let left = max(0, Int((Double(ends - now) / 1000).rounded(.up)))
            return RoomStatus(title: RoomCopy.upNextIn(left), detail: RoomCopy.playsForEveryone(up.episode.episode), action: nil, waits: false)
        }
        if !waiting.isEmpty {
            if view.canCarryOn {
                return RoomStatus(title: Self.still(view, waiting), detail: RoomCopy.waited(secs), action: .carryOn(waiting), waits: true)
            }
            // The people waited for say what they're doing when they share it; else they're loading.
            let detail = Self.reason(Self.sharedReason(view) ?? .loading, secs)
            return RoomStatus(title: RoomCopy.pausedFor(waiting), detail: detail, action: nil, waits: true)
        }
        if let carried = view.carriedOn, !carried.past.isEmpty {
            return RoomStatus(
                title: RoomCopy.watchingTogether, detail: RoomCopy.carriedOn(carried.byYou ? RoomCopy.you : carried.by, carried.past),
                action: nil, waits: false)
        }
        if !view.playing, view.pausedBy != nil || view.pausedByYou {
            // Moved while paused by someone other than whoever paused it: that person is named.
            let at = Self.clock(view.position ?? 0)
            let detail = view.movedByYou ? RoomCopy.movedTo(by: nil, at) : view.movedBy.map { RoomCopy.movedTo(by: $0, at) } ?? RoomCopy.at(at)
            return RoomStatus(
                title: RoomCopy.paused(by: view.pausedByYou ? nil : view.pausedBy), detail: detail,
                action: nil, waits: false)
        }
        // A relay down is said only when nothing else is: the room works on one of three.
        let down = view.relays.filter { !$0.healthy }.count
        if down > 0 {
            return RoomStatus(title: RoomCopy.watchingTogether, detail: RoomCopy.relaysDown(down, view.relays.count), action: nil, waits: false)
        }
        return RoomStatus(
            title: RoomCopy.watchingTogether, detail: RoomCopy.episodeAt(view.episodeNumber, Self.clock(position(at: now))),
            action: nil, waits: false)
    }

    /// Why the room waits, with how long: "Loading · 4 s". Reconnecting has no count.
    private static func reason(_ reason: WaitReason, _ secs: Int) -> String {
        switch reason {
        case .buffering: RoomCopy.buffering(secs)
        case .seeking: RoomCopy.seeking(secs)
        case .loading: RoomCopy.loading(secs)
        case .reconnecting: RoomCopy.reconnecting
        }
    }

    /// The reason everyone the room waits for shares (others than you), if they share one.
    private static func sharedReason(_ view: RoomView) -> WaitReason? {
        let others = view.waiting.filter { !$0.you }
        guard let first = others.first, others.allSatisfy({ $0.reason == first.reason }) else { return nil }
        return first.reason
    }

    /// The first line at the wait's cap: still seeking, buffering or reconnecting when everyone
    /// waited for is, else still loading.
    private static func still(_ view: RoomView, _ names: [String]) -> String {
        switch sharedReason(view) {
        case .seeking: RoomCopy.stillSeeking(names)
        case .buffering: RoomCopy.stillBuffering(names)
        case .reconnecting: RoomCopy.stillReconnecting(names)
        case .loading, nil: RoomCopy.stillLoading(names)
        }
    }

    /// Whether the room waits for this member.
    public func waits(for member: RoomMember) -> Bool {
        view?.waiting.contains { $0.id == member.id } ?? false
    }

    /// Whole seconds behind the room, or nil under a second or with none said: then the row and
    /// your own second line say "Catching up", never "0 s" (F114).
    static func behindSeconds(_ behind: Float?) -> Int? {
        guard let behind, behind >= 1 else { return nil }
        return Int(behind.rounded())
    }

    /// The word under a member's name.
    public func word(_ member: RoomMember, now: Int64) -> String {
        let secs = Self.seconds(since: member.sinceMs, now: now)
        let word: String
        switch member.state {
        case .watching: word = view?.started == false ? RoomCopy.ready : RoomCopy.watching
        case .ready: word = RoomCopy.ready
        case .paused: word = member.pausedRoom ? RoomCopy.pausedIt : RoomCopy.paused
        case .loading:
            // Loading the room's new place after someone sought: the room says why it waits.
            let seeking = view?.waiting.contains { $0.id == member.id && $0.reason == .seeking } ?? false
            word = seeking ? RoomCopy.seeking(secs) : RoomCopy.loading(secs)
        case .buffering: word = RoomCopy.buffering(secs)
        case .behind: word = Self.behindSeconds(member.behindS).map(RoomCopy.behind) ?? RoomCopy.catchingUp
        case .otherEpisode: word = RoomCopy.onEpisode(member.episode?.episode ?? "")
        case .choosing: word = RoomCopy.choosing
        case .noSource: word = RoomCopy.noSourceFor(view?.episodeNumber ?? "")
        case .playerClosed: word = RoomCopy.playerClosed
        case .reconnecting: word = RoomCopy.reconnecting
        case .left: word = RoomCopy.left
        }
        return member.muted ? RoomCopy.andMuted(word) : word
    }

    /// A member's face.
    public func look(_ member: RoomMember, now: Int64) -> RoomFaceLook {
        let secs = Double(Self.seconds(since: member.sinceMs, now: now))
        switch member.state {
        case .watching, .ready, .behind:
            return RoomFaceLook(ring: .with, dim: 1, pauseBadge: false, error: false)
        case .paused:
            return RoomFaceLook(ring: .paused, dim: 1, pauseBadge: member.pausedRoom, error: false)
        case .loading, .buffering:
            return RoomFaceLook(ring: .waiting(min(1, max(0.04, secs / 20))), dim: 1, pauseBadge: false, error: false)
        case .noSource:
            return RoomFaceLook(ring: .none, dim: 0.5, pauseBadge: false, error: true)
        case .left:
            return RoomFaceLook(ring: .none, dim: 0.35, pauseBadge: false, error: false)
        case .otherEpisode, .choosing, .playerClosed, .reconnecting:
            return RoomFaceLook(ring: .none, dim: 0.5, pauseBadge: false, error: false)
        }
    }

    /// A face on the folded bar (the room board's bar). Folding closes your player, so the others
    /// see you as Player closed; on your own bar you are still with the room, so your face takes
    /// the room's ring at full strength: haze while the room is paused, water otherwise.
    public func barLook(_ member: RoomMember, now: Int64) -> RoomFaceLook {
        guard member.you, member.state == .playerClosed else { return look(member, now: now) }
        let paused = members.contains { !$0.you && $0.state == .paused }
        return RoomFaceLook(ring: paused ? .paused : .with, dim: 1, pauseBadge: false, error: false)
    }

    /// Whether the member is with the room: watching (or ready before play).
    public static func isWatching(_ member: RoomMember) -> Bool {
        member.state == .watching || member.state == .ready
    }

    /// The full screen strip stays while anyone isn't watching (decision 8).
    public var anyoneNotWatching: Bool {
        members.contains { !Self.isWatching($0) && $0.state != .paused }
    }

    /// "Episode 9"
    /// The show and episode an invite link was written with (`n` and `e` after its `#`), for a
    /// room whose look found no one to say them.
    static func linkEpisode(_ link: String) -> (title: String?, episode: String?) {
        guard let hash = link.firstIndex(of: "#") else { return (nil, nil) }
        var parts = URLComponents()
        parts.percentEncodedQuery = String(link[link.index(after: hash)...])
        let items = parts.queryItems ?? []
        func value(_ name: String) -> String? {
            items.first { $0.name == name }?.value.flatMap { $0.isEmpty ? nil : $0 }
        }
        return (value("n"), value("e"))
    }

    public func episodeName(_ episode: String) -> String { RoomCopy.upNextEpisode(episode, nil) }

    /// The detail line on Watch together's room card, whose title already names the show: an
    /// invite says its episode there, not the show again.
    public func cardDetail(_ status: RoomStatus) -> String {
        guard let invitation, !invitation.over else { return status.detail }
        return episodeName(invitation.episode)
    }

    /// 12:04, 1:02:09. Whole seconds cut down, as the player's clock and the engine's room lines
    /// write them: 12.6 s is 0:12 in the header as in "Mika paused at 0:12".
    nonisolated public static func clock(_ seconds: Double) -> String {
        let s = Int(max(0, seconds.isFinite ? seconds : 0).rounded(.down))
        let (h, m, sec) = (s / 3600, s / 60 % 60, s % 60)
        return h > 0 ? "\(h):" + String(format: "%02d:%02d", m, sec) : "\(m):" + String(format: "%02d", sec)
    }

    // MARK: Actions

    public func carryOn() { act(.carryOn) }
    public func dontWait() { act(.dontWait) }
    public func skipOpening() {
        guard let skipTo else { return }
        act(.skipOpening(to: skipTo))
    }
    public func cancelUpNext() { act(.cancelUpNext) }
    public func playNextNow() { act(.playNextNow) }
    /// Play for everyone before play (and Carry on during a wait).
    public func play() { act(.play(play: true)) }
    /// Play or pause the room, from the bar over the tabs.
    public func setPlaying(_ playing: Bool) { act(.play(play: playing)) }
    public func newInvite() { act(.newInvite) }

    /// Join the room, from an invite opened. `name` is the name shown in the room this time, the
    /// settings' name when nil (the cross-device session names each device).
    public func accept(name: String? = nil) {
        guard let invitation else { return }
        joining = invitation.link
        act(.lobby(invite: invitation.link, name: name, pick: nil, anyway: invitation.full))
    }

    /// Not now, from an invite opened: nothing was joined, so nothing is left.
    public func notNow() {
        invitation = nil
        peeked = nil
    }

    public func answer(go: Bool) {
        guard let offer else { return }
        act(.answerMove(offer: offer.id, go: go))
        self.offer = nil
    }

    /// Send the field's line: false, and the line kept, when there is nothing to send or Send
    /// waits.
    @discardableResult
    public func say(at now: Date = .now) -> Bool {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, sendWait(at: now) == 0 else { return false }
        draft = ""
        sending = text
        act(.say(text: text))
        return true
    }

    /// Try again on the line no relay echoed: it goes again as it was. The row stays until the
    /// engine says how it went; a refusal to wait brings the line back to the field, as Send's.
    public func sayAgain() {
        guard let unsent else { return }
        sending = unsent
        act(.say(text: unsent))
    }

    /// Whole seconds before Send may go again, 0 when it may: the field's "Wait 3 s".
    public func sendWait(at now: Date = .now) -> Int {
        guard let until = sendWaitsUntil else { return 0 }
        return max(0, Int(until.timeIntervalSince(now).rounded(.up)))
    }

    /// The engine counts the wait in whole seconds from now; the field counts it down itself.
    private func sendWaits(_ seconds: UInt32) {
        sendWaitEnds?.cancel()
        guard seconds > 0 else {
            sendWaitsUntil = nil
            return
        }
        let until = Date.now.addingTimeInterval(TimeInterval(seconds))
        sendWaitsUntil = until
        sendWaitEnds = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .seconds(Double(seconds)))
            guard !Task.isCancelled, let self, self.sendWaitsUntil == until else { return }
            self.sendWaitsUntil = nil
        }
    }

    public func react(_ reaction: Reaction) { act(.react(reaction: reaction)) }

    /// Watch together: a room starts from the episode playing, never empty.
    public func start(id: AnilistId, episode: String, name: String? = nil) {
        shown = true
        act(.lobby(invite: nil, name: name, pick: RoomEpisode(id: id, episode: episode), anyway: false))
    }

    public func mute(_ member: RoomMember, _ on: Bool) {
        act(.mute(id: member.id, muted: on))
    }

    /// Open Move to a new room: everyone present ticked, except muted people.
    public func startMove() {
        popover = nil
        moveTicks = Set(members.filter { !$0.you && $0.state != .left && !$0.muted }.map(\.id))
        moving = true
    }

    public func move() {
        guard !moveTicks.isEmpty else { return }
        moving = false
        act(.moveRoom(take: Array(moveTicks).sorted()))
    }

    public func leave() {
        let closing = leaving == .close
        let quitting = leaving == .quit
        leaving = nil
        if quitting {
            leaveToQuit()
            quits()
            return
        }
        act(.leave)
        if closing { closesPlayer() }
    }

    /// Leave on the way out of the app: the quit that follows asks nothing more.
    public func leaveToQuit() {
        leftToQuit = true
        act(.leave)
    }

    /// Keep the room: the player closes and this device stays in.
    public func keepRoom() {
        leaving = nil
        act(.closePlayer)
        closesPlayer()
    }

    /// The red button or ⌘W on the player's window while in a room: Leave, Keep the room or
    /// Cancel, asked over the player. Nothing is asked without the player.
    public func asksBeforeClosing() -> Bool {
        guard inRoom, playerShown else { return false }
        leaving = .close
        return true
    }

    /// ⌘Q in a room with the player up: Cancel or Leave, asked over the player as ⌘W is. Without
    /// the player the app asks in an alert of its own (`asksInAlertBeforeQuitting`).
    public func asksBeforeQuitting() -> Bool {
        guard inRoom, playerShown, !leftToQuit else { return false }
        leaving = .quit
        return true
    }

    /// ⌘Q in a room kept with the player closed: nothing of the room is on screen to ask in.
    public var asksInAlertBeforeQuitting: Bool { inRoom && !playerShown && !leftToQuit }

    /// Join or Rejoin from Watch together: in a room, Leave the room? is asked first.
    public func leavingFirst(_ then: RoomAfterLeaving) {
        guard inRoom else { return go(then) }
        afterLeaving = then
    }

    /// Leave, answered to Leave the room? before a Join or Rejoin: the room is left, and the
    /// other tried.
    public func leaveAndGo() {
        guard let then = afterLeaving else { return }
        afterLeaving = nil
        go(then)
    }

    private func go(_ then: RoomAfterLeaving) {
        switch then {
        case .join: join()
        case .rejoin(let recent): rejoin(recent)
        }
    }

    /// Join, on Watch together's page: the pasted link.
    public func join() {
        let link = joinText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !link.isEmpty else { return }
        joinFailed = nil
        joinFailure = nil
        failureNotice = nil
        // Asked first (Leave the room?): the room is left even when the link turns out to be
        // no room's, so the engine and the screen agree.
        if inRoom { act(.leave) }
        joining = link
        act(.lobby(invite: link, name: nil, pick: nil, anyway: false))
    }

    /// An invite link opened from outside the app: the room shows behind its banner first.
    public func open(invite link: String) {
        // In a room, the link waits in Join a room's field, where Join asks to leave first.
        if inRoom {
            joinText = link
            joinFailed = nil
            joinFailure = nil
            failureNotice = nil
            return
        }
        peeked = link
        joinFailed = nil
        joinFailure = nil
        failureNotice = nil
        send(.room(.peekInvite(invite: link)))
    }

    // MARK: Your name in rooms

    /// The name others see this device as: in a room, the room's own (a clash there gives "Ren
    /// 2"); elsewhere the chosen name, or the device's word ("Mac") while none is chosen.
    public var seenAs: String {
        if let me = you, inRoom { return me.name }
        return name?.chosen ?? name?.device ?? ""
    }

    /// The device's word, which others see while no name is chosen.
    public var deviceWord: String { name?.device ?? "" }
    /// The longest a name can be, in characters as people see them.
    public var nameMax: Int { Int(name?.max ?? 24) }

    /// The one local chat line, "Others in the room see you as Mac." with Set a name: in a room
    /// while no name is chosen. It never reaches the others.
    public var showsNameHint: Bool { view?.nameChosen == false }

    /// Asks the engine for the name: Settings and the invite screen opening.
    public func loadName() { send(.room(.loadName)) }

    /// What opened the name editor: VoiceOver focus goes back to it when the editor closes (the
    /// room name board's focus order).
    public enum NameOpener: Sendable {
        case more, you, seenAs, invited
    }

    public private(set) var nameOpener: NameOpener?

    /// Opens the editor on the name as it is.
    public func editName(from opener: NameOpener? = nil) {
        if name == nil { loadName() }
        nameDraft = name?.chosen ?? ""
        nameOpener = opener
        naming = true
    }

    /// The editor's field took `text`: cleaned and clamped as the engine will, so a paste is cut
    /// at the limit and a line break never gets in. A trailing space stays while typing.
    public func typeName(_ text: String) {
        nameDraft = Self.cleanName(text)
    }

    /// Save: the field's text, which the engine trims. Empty clears the name.
    public func saveName() {
        naming = false
        rename(nameDraft)
    }

    public func cancelName() { naming = false }

    /// Sets the name for every room, and for the room this device is in at once.
    public func rename(_ text: String) {
        let cleaned = Self.cleanName(text)
        send(.room(.rename(name: cleaned)))
    }

    /// The engine's cleaning (`room_name_clean`).
    nonisolated public static func cleanName(_ text: String) -> String { roomNameClean(name: text) }

    /// A face's letter: the name's first character, upper-cased where the script has case.
    nonisolated public static func initial(_ name: String) -> String { roomNameInitial(name: name) }

    // MARK: Settings ▸ Relays

    /// The relays new rooms use: Settings' own list, or the defaults while it has none.
    public var newRoomRelays: [String] {
        guard let relaySettings else { return [] }
        return relaySettings.chosen.isEmpty ? relaySettings.defaults : relaySettings.chosen
    }

    /// The list for new rooms and the spares are the defaults.
    public var relaysAreDefault: Bool {
        guard let relaySettings else { return true }
        return relaySettings.chosen.isEmpty && relaySettings.spares == relaySettings.defaultSpares
    }

    /// Asks the engine for Settings ▸ Relays.
    public func loadRelays() { send(.room(.loadRelays)) }

    /// Adds a relay to the list for new rooms when the room protocol takes the address; false
    /// when it doesn't, or before the engine has said what the list is. One already listed is
    /// left as it is.
    @discardableResult
    public func addRelay(_ typed: String) -> Bool {
        guard relaySettings != nil, let address = RoomRelays.address(typed) else { return false }
        if !newRoomRelays.contains(address) { chooseRelays(newRoomRelays + [address]) }
        return true
    }

    /// Takes a relay off the list for new rooms; the last one stays, so a room always has one.
    public func removeRelay(_ address: String) {
        let left = newRoomRelays.filter { $0 != address }
        guard !left.isEmpty, left.count < newRoomRelays.count else { return }
        chooseRelays(left)
    }

    /// Takes a spare off; the engine keeps the rest in order.
    public func removeSpare(_ address: String) {
        guard let spares = relaySettings?.spares, spares.contains(address) else { return }
        let left = spares.filter { $0 != address }
        relaySettings?.spares = left
        send(.room(.setSpareRelays(relays: left)))
    }

    /// Restore the defaults: the list for new rooms and the spares go back to the built-in ones.
    public func restoreRelays() {
        if relaySettings?.chosen.isEmpty == false { chooseRelays([]) }
        guard let relaySettings, relaySettings.spares != relaySettings.defaultSpares else { return }
        self.relaySettings?.spares = relaySettings.defaultSpares
        send(.room(.setSpareRelays(relays: relaySettings.defaultSpares)))
    }

    private func chooseRelays(_ list: [String]) {
        // The defaults again are no list of Settings' own.
        let chosen = list == relaySettings?.defaults ? [] : list
        relaySettings?.chosen = chosen
        send(.room(.setRelays(relays: chosen)))
    }

    /// No source's Open sources and Search titles: the player closes, you keep the room, and
    /// the app's own page opens.
    public func openSources() { closingPlayer { [weak self] in self?.showSources() } }
    public func searchTitles() {
        let title = view?.title ?? ""
        closingPlayer { [weak self] in self?.showSearch(title) }
    }

    private func closingPlayer(then go: @escaping @MainActor () -> Void) {
        guard playerShown else { return go() }
        afterPlayer = go
        if inRoom { act(.closePlayer) }
        closesPlayer()
    }

    /// Edit relays, for this room and everyone in it.
    public func setRelays(_ relays: [String]) { act(.editRelays(relays: relays)) }

    /// Choosing a source for the room's episode: what each source lists, loading in place.
    public func chooseSource() {
        guard let view, let id = view.episodeId else { return }
        choices = []
        chosen = nil
        asked = (id, view.episodeNumber)
        act(.choosingSource(open: true))
        send(.loadSources(id: id, episode: view.episodeNumber))
    }

    /// Play in the room: the source picked plays at the room's place.
    public func playChosen() {
        guard let view, let id = view.episodeId, let chosen, let choice = choices.first(where: { $0.roomKey == chosen }) else { return }
        asked = nil
        send(.playSource(id: id, episode: view.episodeNumber, providerId: choice.providerId, sourceId: choice.id))
    }

    /// The player's Episodes and Sources panel, opened (true) or closed (false) with no source
    /// playing in the room: the others see this device choosing a source meanwhile.
    public func choosingSource(_ open: Bool) {
        act(.choosingSource(open: open))
    }

    /// A release picked in the player's Sources tab, with no source playing in the room: it
    /// plays at the room's place.
    public func playSource(_ candidate: SourceCandidate) {
        guard let view, let id = view.episodeId else { return }
        asked = nil
        send(.playSource(id: id, episode: view.episodeNumber, providerId: candidate.providerId, sourceId: candidate.id))
    }

    /// No source plays for this device in the room: it found none, or is choosing one.
    public var needsSource: Bool { inRoom && (you?.state == .noSource || you?.state == .choosing) }

    /// Not now, from choosing a source: back to before.
    public func stopChoosing() {
        asked = nil
        act(.choosingSource(open: false))
    }

    public func rejoin(_ room: RecentRoom) {
        quiet.remove(room.roomId)
        rejoining = room.roomId
        recent = rows()
        // Asked first, as Join is: the room this device is in is left before the other is tried.
        if inRoom { act(.leave) }
        act(.rejoin(roomId: room.roomId))
    }

    /// Watch together's page opened: the rooms kept on this device.
    public func loadRecent() { send(.room(.loadRecent)) }

    /// Open the player at the room's place, from Watch together.
    public func openPlayer() {
        shown = true
        act(.openPlayer)
    }

    private func act(_ command: RoomCommand) {
        changedAt = .now
        send(.room(command))
    }

    /// Something in the room changed: the strip shows for 8 s.
    public func changed() { changedAt = .now }

    /// A screenshot's still moment: the room's clocks read it instead of the time, so a shot's
    /// seconds are the scene's. Only a Fixtures run sets it.
    public static var stillAt: Int64?

    // MARK: The engine

    func apply(_ event: Event) {
        switch event {
        case .roomJoined(let view):
            self.view = view
            if hidesChat { act(.hideChat(hidden: true)) }
            invitation = nil
            peeked = nil
            leftToQuit = false
            if let joining { joinedBy = joining }
            joining = nil
            rejoining = nil
            joinFailed = nil
            joinFailure = nil
            failureNotice = nil
            joinText = ""
            changed()
        case .roomState(let view):
            self.view = view
        case .roomMembers(let members):
            self.members = members
            changed()
        case .roomMessage:
            changed()
        case .roomRelays(let settings):
            relaySettings = settings
        case .roomName(let name):
            self.name = name
        case .roomChat(let conversation):
            lines = conversation.lines.compactMap(RoomLine.init)
            marks = conversation.marks
            unsent = conversation.failed
        case .roomChatState(let state):
            chatHidden = state.hidden
            sendWaits(state.waitSeconds)
            // Every Say ends with the chat's state: the line went, or its refusal came first.
            sending = nil
        case .roomChatRefused(.wait(let seconds)):
            // Sent before the last wait reached this device: the line goes back in the field,
            // ahead of anything typed since, and Send waits. A reaction's refusal (its own
            // two-second gap) leaves Send alone; the state after it says Send's wait.
            guard let sending else { return }
            draft = draft.isEmpty ? sending : sending + " " + draft
            self.sending = nil
            sendWaits(seconds)
        case .roomLeft(let why):
            // Only the room this device is in, or the one it is joining, is left: a stray
            // leave keeps an invite on screen.
            guard view != nil || joining != nil || rejoining != nil else { return }
            left(why)
        case .roomStarted(let id, let episode, _, _):
            // The room plays: the player opens its episode from the start, never this device's
            // own resume point, and the room's seat moves it to the room's place.
            shown = true
            send(.play(id: id, episode: episode, fromStart: true))
        case .roomGlimpse(let glimpse):
            if glimpse.invite == nil, let room = glimpse.roomId, room == lookingIn {
                lookingIn = nil
                return
            }
            // Only the invite this device is looking into becomes an invitation.
            // An invite made with no name chosen has no `by`: "You're invited".
            guard let link = glimpse.invite, link == peeked, view == nil else { return }
            let episode = glimpse.roomEpisode
            // A room no one answered in has no episode to tell: the link's own show and episode
            // stand in, as written when it was made.
            let written = Self.linkEpisode(link)
            invitation = RoomInvitation(
                by: glimpse.by, title: episode?.title ?? written.title ?? "", id: episode?.id,
                episode: episode?.episode ?? written.episode ?? "",
                names: glimpse.members.map(\.name), full: glimpse.full, link: link)
            members = glimpse.members
            lines = []
            unsent = nil
        case .roomLookFailed(let roomId, _, let invite, let why):
            if let invite {
                // The invite looked into found nothing: Watch together says why, as a join
                // failing would. Any other look's failure is not this device's.
                guard invite == peeked else { return }
                peeked = nil
                invitation = nil
                joinFailed = invite
                joinText = invite
                joinFailure = why.flatMap(RoomJoinFailure.init) ?? .unreachable
                failureNotice = joinFailure
            } else {
                guard roomId == rejoining || roomId == lookingIn else { return }
                quiet.insert(roomId)
                if rejoining == roomId { rejoining = nil }
                if lookingIn == roomId { lookingIn = nil }
                recent = rows()
            }
        case .roomRecent(let rooms):
            #if FIXTURES
            if stagedRecent { return }
            #endif
            kept = rooms
            recent = rows()
        case .roomMoveOffer(let offer):
            self.offer = offer
            changed()
        case .roomMoveOfferGone(let id):
            if offer?.id == id { offer = nil }
        case .sources(let id, let episode, let candidates, _):
            let wanted = asked.map { $0.id == id && $0.episode == episode } ?? false
            if wanted || (view?.episodeId == id && view?.episodeNumber == episode && you?.state == .choosing) {
                choices = candidates
                chosen = chosen ?? candidates.first?.roomKey
            }
        default:
            break
        }
    }

    private func left(_ why: RoomLeftWhy) {
        let failed = RoomJoinFailure(why)
        // The room left for a Join or Rejoin from it: the attempt goes on, and its failure still
        // has a place to show.
        var attempt: (String?, String?) = (nil, nil)
        if view != nil, case .left = why { attempt = (joining, rejoining) }
        if let rejoining, failed != nil {
            quiet.insert(rejoining)
        } else if let link = joining ?? joinedBy, let failed {
            joinFailed = link
            joinFailure = failed
            failureNotice = failed
            joinText = link
        }
        joining = attempt.0
        rejoining = attempt.1
        joinedBy = nil
        view = nil
        members = []
        lines = []
        unsent = nil
        marks = []
        offer = nil
        popover = nil
        leaving = nil
        afterLeaving = nil
        moving = false
        writing = false
        naming = false
        // Nothing of this room carries into the next: its opening, its invitation, the sources
        // listed for its episode, a line not sent, its chat setting.
        invitation = nil
        peeked = nil
        skipTo = nil
        choices = []
        chosen = nil
        asked = nil
        draft = ""
        sending = nil
        sendWaits(0)
        chatHidden = false
        recent = rows()
    }

    private func rows() -> [RecentRoom] {
        #if FIXTURES
        if stagedRecent { return recent }
        #endif
        return kept.map { room in
            RecentRoom(
                roomId: room.roomId, title: room.title, id: room.id, episode: room.episode, others: room.names,
                lastAt: RecentRoom.when(room.lastAt), quiet: quiet.contains(room.roomId))
        }
    }

    #if FIXTURES
    private var stagedRecent = false

    /// A screenshot run's look into the invite `link`, which the fake room sends itself.
    public func stage(peeking link: String) { peeked = link }

    /// A screenshot run's join of `link`, which the fake room sends itself.
    public func stage(joining link: String) {
        joinText = link
        joining = link
    }

    /// A screenshot run's recent rooms and Join failure, for Watch together's page.
    public func stage(recent: [RecentRoom], joinFailed: String?) {
        stagedRecent = true
        self.recent = recent
        self.joinFailed = joinFailed
        joinFailure = joinFailed == nil ? nil : .unreachable
        if let joinFailed { joinText = joinFailed }
    }

    /// The player's skip mark, for a screenshot of Skip opening.
    public func stage(skipTo: Double?) { self.skipTo = skipTo }
    #endif
}
