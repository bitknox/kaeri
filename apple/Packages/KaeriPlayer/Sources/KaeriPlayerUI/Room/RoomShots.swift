// The room's states for screenshots (apple/scripts/shots.sh, room=<scene>): one scene per frame
// of the room board (v5). The engine's fake room (`startFakeRoom`) stages each one with scripted
// members on fake relays, and the app plays the room's episode as it would in any room; the
// dialogs, popovers and Move are the app's own, opened over Watching. Testing only: the release
// app has none of this.

#if FIXTURES
import Foundation
import KaeriDesign
import KaeriKit
import KaeriStore
#if os(iOS)
import UIKit
#endif

/// A room's state a screenshot shows: `-KaeriRoom wait`.
public enum RoomScene: String, CaseIterable, Sendable {
    // Before play
    /// Mika and you ready, Ren's player still opening; Play for everyone.
    case before
    /// Play pressed, waiting for Ren (6 s).
    case beforewait
    /// 20 s before play: Start without Ren.
    case beforecap
    /// Everyone ready: "Starting in 3".
    case count
    /// Opened from an invite link: Join the room / Not now.
    case invited
    /// Past 10 people: Join anyway.
    case invitedover
    // Watching
    case watching
    /// Mika paused the room.
    case pausedby
    /// Mika paused, then Ren moved the place (0.6.1 E10).
    case pausedmoved
    /// Paused for Ren, loading 6 s.
    case wait
    /// 20 s: Carry on without Ren.
    case cap
    /// Mika carried on without Ren.
    case carried
    /// Ren's own window: the starting screen says the room waits; Don't wait for me.
    case ownwait
    /// Ren buffering in a room of three (the room waits).
    case buffering
    /// Paused for Ren, who the room can't hear (0.6.1 E13).
    case waitreconnecting
    /// Sora buffering in a room of six (no wait).
    case bufferingsix
    // Ren's states
    case renchoosing
    case rennosource
    case renclosed
    case renreconnecting
    case renbehind
    case renepisode
    // Your own states
    case youchoosing
    case younosource
    case youbehind
    case youreconnecting
    // Invite and Details
    case invite
    case details
    /// A relay down: the line says so.
    case relaytrouble
    case detailstrouble
    case editrelays
    // Leaving
    case leave
    case cmdw
    /// ⌘Q with the player up.
    case quit
    // Up next and Skip
    case upnext
    /// Watching, with Mika and Ren at their Up next point: the clip plays to its end, the room
    /// counts and moves on to episode 10 in the same player (the F119 recording).
    case upnextend
    case skip
    // Move to a new room
    case movestart
    case movepick
    case moveoffer
    case moved
    // Full screen and the strip
    case full
    case fullcap
    /// Six people: three rows that scroll on a short window.
    case six
    /// The column hidden: the strip over the windowed video.
    case hidden
    // iPhone only
    /// The room folded to the bar over the tabs.
    case folded
    /// The More menu open.
    case menu
    /// The Invite sheet.
    case invitesheet
    /// Sideways, writing a line.
    case sidewayswrite
    /// For a recording: the room starts from the player (the morph), 1.5 s after the scene is up.
    case morph
    /// For a recording: into full screen and out again.
    case fullloop
    /// For a menu check: watching, then Mika seeks 12 s after the scene is up.
    case menuseek
    /// For a menu check: watching, then Mika says a line 12 s after the scene is up.
    case menusay
    /// Watch together with no room: Join a room and recent rooms.
    case place
    /// Watch together in a room whose player is closed (Keep the room): the room's card on top.
    case placeroom
    /// The pasted link's relays never answered.
    case placejoinfail
    /// Rejoin found nobody answering in the first recent room.
    case placerecentfail
    /// An invite opened on Watch together's page: Join the room and Not now.
    case placeinvite
    /// Watching with Hide chat in rooms on: Mika's line stays off the video, no field.
    case chatoff
    /// Reactions as ticks on the seek bar, the pointer over Mika's and Ren's shared one.
    case ticks
    /// Your line no relay echoed in 5 s: the conversation ends "Couldn't send · Try again" (the
    /// echo comes a minute late).
    case unsent
    /// The same line's echo come 8 s late: the row gone and the line in the conversation once.
    case unsentechoed
    /// The row up, then Mika's lines 4 s and 7 s after the scene is up: each fades in above the
    /// row once the lines above have opened its place (recorded, not shot).
    case unsentarrives
    /// A longer talk with the field focused, so the keyboard is up where there is one.
    case talkwrite
    /// The talk, then the keyboard up, put away 4 s later and up again 4 s after that, on iPhone
    /// (recorded, not shot): the faces go and come back with it.
    case talkkeys
    /// A talk longer than the room under the video or the iPad's column holds: the conversation
    /// scrolls, its top line under the edge.
    case talklong

    // Your name in rooms (the room name board). These start with no name chosen: this device
    // goes by its word (Mac, iPhone, iPad) and the room shows the local line with Set a name.
    /// The first room: "Others in the room see you as Mac." with Set a name under the room's first line.
    case namefirst
    /// The editor open from your row (Mac, iPad) or face (iPhone), "Ada" typed.
    case nameedit
    /// The editor empty: the placeholder is the device's word, and the line says so.
    case nameempty
    /// The editor at 24 characters, the counter in silk.
    case namelong
    /// Saved as Ada: the row and face crossfaded, "You're now Ada", the local line gone.
    case namesaved
    /// Opened from an invite, Change pressed: the editor over the invite, "Ada" typed.
    case invitedname
    /// An invite made with no name chosen: "You're invited".
    case invitednoname
    /// Mika renamed in the room: "Mika is now Ada" on rows, faces and in the chat.
    case namedby
    /// As namedby, then a line from Mika 1.2 s later: the local line keeps its place under the
    /// first line, the new one arrives below it and the lines above move up (a recording's scene).
    case namedbysays

    public static let argument = "-KaeriRoom"
    /// `-KaeriRoomName Ada`: the name chosen before anything is staged (Settings' set state).
    public static let nameArgument = "-KaeriRoomName"

    /// The name a run chooses at launch, if it asks for one.
    public static func chosenName(in arguments: [String] = ProcessInfo.processInfo.arguments) -> String? {
        guard let index = arguments.firstIndex(of: nameArgument), arguments.indices.contains(index + 1) else { return nil }
        return arguments[index + 1]
    }
    /// The scene this run stages, if any.
    public static let current = named()

    public static func named(in arguments: [String] = ProcessInfo.processInfo.arguments) -> RoomScene? {
        guard let index = arguments.firstIndex(of: argument), arguments.indices.contains(index + 1) else { return nil }
        return RoomScene(rawValue: arguments[index + 1])
    }

    /// The scene goes full screen, which only an app in the Dock can.
    public var fullScreen: Bool { self == .full || self == .fullcap || self == .fullloop }

    /// The scene is Watch together's page, not the player.
    var place: Bool { rawValue.hasPrefix("place") }

    /// The scene covers the video with the room's own panel: the episode needn't play.
    var panelOnly: Bool {
        switch self {
        case .before, .beforewait, .beforecap, .count, .invited, .invitedover, .youchoosing, .younosource, .invitedname, .invitednoname: true
        default: false
        }
    }

    /// The scene opens from an invite link.
    /// Staged with no name chosen (the fake joins unnamed); the other scenes keep Ada.
    var unnamed: Bool {
        switch self {
        case .namefirst, .nameedit, .nameempty, .namelong, .namesaved, .invitedname, .invitednoname, .namedby, .namedbysays: true
        default: false
        }
    }
    var invited: Bool { self == .invited || self == .invitedover || self == .invitedname || self == .invitednoname }
}

/// `-KaeriRoomName Ada`: the name chosen before a run's shot, as Settings would choose it.
@MainActor
public enum RoomNameStage {
    public static func apply(_ store: AppStore) async {
        guard let name = RoomScene.chosenName() else { return }
        store.room.rename(name)
        for _ in 0..<50 where store.room.name?.chosen != name {
            try? await Task.sleep(for: .milliseconds(100))
        }
    }
}

/// The engine's fake room, kept for the run.
@MainActor
enum RoomStage {
    static var fake: FfiFakeRoom?
    static var ticker: Task<Void, Never>?

    /// The fake members' rooms follow the clock only when ticked (the count before play, Up
    /// next): tick them through the run, off the main thread.
    /// A staging step on the console at once, with the time: a scene that never gets ready says
    /// where it was.
    static func note(_ what: String) {
        print("KaeriDev: \(Date.now.formatted(.dateTime.hour().minute().second())) \(what)")
        fflush(stdout)
    }

    static func tick(_ fake: FfiFakeRoom) {
        ticker?.cancel()
        ticker = Task.detached {
            while !Task.isCancelled {
                fake.tick()
                try? await Task.sleep(for: .milliseconds(250))
            }
        }
    }

    /// Before play: the room hasn't started, and a tick would start the count.
    static func beforePlay(_ scene: RoomScene) -> Bool {
        switch scene {
        case .before, .beforewait, .beforecap, .count, .invited, .invitedover, .invitedname, .invitednoname: true
        default: false
        }
    }

    /// The engine's scene for a board frame; the app's own panels open over Watching.
    static func scene(_ scene: RoomScene) -> FfiRoomScene {
        switch scene {
        case .before: .beforePlay
        case .beforewait: .beforePlayWait
        case .beforecap: .beforePlayCap
        case .count: .starting
        case .invited, .invitedname, .invitednoname: .invited
        case .invitedover: .invitedFull
        case .pausedby: .paused
        case .pausedmoved: .pausedMoved
        case .waitreconnecting: .waitReconnecting
        case .wait, .folded: .waitLoading
        case .cap, .fullcap: .waitCap
        case .carried: .carriedOn
        case .ownwait: .youLoading
        case .buffering: .buffering
        case .bufferingsix: .bufferingSix
        case .renchoosing: .choosing
        case .rennosource: .noSource
        case .renclosed: .playerClosed
        case .renreconnecting: .reconnecting
        case .renbehind: .behind
        case .renepisode: .otherEpisode
        case .youchoosing: .youChoosing
        case .younosource: .youNoSource
        case .youbehind: .youBehind
        case .youreconnecting: .youReconnecting
        case .six: .six
        case .relaytrouble, .detailstrouble: .relayTrouble
        case .upnext: .upNext
        case .moveoffer: .moveOffer
        case .moved: .movedAway
        case .placejoinfail: .unreachable
        case .placeinvite: .invited
        case .watching, .upnextend, .invite, .details, .editrelays, .leave, .cmdw, .quit, .skip, .movestart, .movepick, .full, .hidden,
             .menu, .menuseek, .menusay, .invitesheet, .sidewayswrite, .morph, .fullloop, .place, .placeroom, .placerecentfail, .chatoff, .ticks,
             .unsent, .unsentechoed, .unsentarrives, .talkwrite, .talkkeys, .talklong, .namefirst, .nameedit, .nameempty, .namelong, .namesaved, .namedby, .namedbysays:
            .watching
        }
    }
}

extension PlayerModel {
    /// Stages a room scene: the engine's fake room in the scene's state, the room's episode
    /// playing in the main window, and the app's own panels the scene opens. True once the room
    /// is on screen as the scene has it.
    public func stage(_ scene: RoomScene, store: AppStore) async -> Bool {
        let room = store.room
        if scene.place { return await stagePlace(scene, store: store) }
        #if os(iOS)
        // A room opens upright; a sideways shot (shots.sh --landscape) stays as the phone is held.
        if ProcessInfo.processInfo.arguments.contains("-KaeriLandscape") { PhoneOrientation.opensUpright = false }
        #endif
        guard let fake = store.startFakeRoom() else { return false }
        RoomStage.fake = fake
        if scene.unnamed { fake.unnamed(on: true) }
        RoomStage.note("staging \(scene.rawValue)")
        if scene == .morph {
            // For the recording: the plain player first, then Watch together from it.
            guard let item = store.continuing.queue(store.titles).all.first else { return false }
            store.send(.play(id: item.id, episode: String(item.episode)))
            guard await roomWaited(30, { self.isPresented && self.hasPicture }) else { return false }
            hideControls()
            try? await Task.sleep(for: .milliseconds(1500))
            room.start(id: item.id, episode: String(item.episode))
            guard await roomWaited(15, { room.inRoom }) else { return false }
            try? await Task.sleep(for: .milliseconds(900))
            return true
        }
        var peek: String?
        if scene.invited {
            // An invite looks into the room without joining it: its banner covers the room's
            // episode, opened here and held, which nobody in the room sees. Made with no name
            // chosen, the link carries none.
            store.send(.play(id: 900_001, episode: "9"))
            guard await roomWaited(30, { self.isPresented && self.hasPicture }) else { return false }
            if !paused { togglePause() }
            let link = fake.invite(by: scene == .invitednoname ? "" : "Mika") // i18n-skip
            room.stage(peeking: link)
            peek = link
            room.loadName()
        }
        let engineScene = RoomStage.scene(scene)
        // The fake blocks while its members act: off the main thread.
        let staged = await Task.detached { fake.stage(scene: engineScene) }.value
        RoomStage.note("the fake staged \(scene.rawValue): \(staged)")
        // The fake looks in with Mika's link; the one with no name is looked into here.
        if scene == .invitednoname, let link = peek { store.send(.room(.peekInvite(invite: link))) }
        if !staged {
            print("KaeriDev: the fake room did not stage \(scene.rawValue)")
            fflush(stdout)
        }
        guard staged, await roomWaited(15, { room.active }) else { return false }
        if !RoomStage.beforePlay(scene) {
            RoomStage.tick(fake)
            guard await roomWaited(15, { room.view?.started == true }) else { return false }
        }
        if !scene.panelOnly {
            guard await roomWaited(30, { self.isPresented && self.hasPicture }) else { return false }
        }
        if scene == .upnextend {
            _ = await Task.detached {
                fake.memberReachesUpNext(name: "Mika") // i18n-skip
                fake.memberReachesUpNext(name: "Ren") // i18n-skip
            }.value
        }
        if scene == .ownwait { holdsCurtain = true }
        hideControls()
        // Let the members' states settle, then hold the room's clocks there: not for a
        // recording, whose count runs on the wall clock.
        try? await Task.sleep(for: .milliseconds(600))
        if scene != .upnextend { RoomModel.stillAt = Int64((Date.now.timeIntervalSince1970 * 1000).rounded()) }
        room.shown = scene != .hidden && scene != .folded

        switch scene {
        case .invite, .movestart, .invitesheet: room.popover = .invite
        case .details, .detailstrouble: room.popover = .details
        case .editrelays: room.popover = .editRelays
        case .leave: room.leaving = .leave
        case .cmdw: room.leaving = .close
        case .quit: room.leaving = .quit
        case .movepick:
            // Ren muted: Move leaves a muted member unticked.
            if let ren = room.members.first(where: { $0.name == "Ren" }) { room.mute(ren, true) } // i18n-skip
            _ = await roomWaited(5) { room.members.contains { $0.muted } }
            room.startMove()
        case .skip:
            room.stage(skipTo: 20)
        case .nameedit, .nameempty, .namelong, .invitedname:
            room.loadName()
            _ = await roomWaited(5) { room.name != nil }
            room.editName()
            let typed = ["nameempty": "", "namelong": "Ada from the third floor"][scene.rawValue] ?? "Ada" // i18n-skip
            room.typeName(typed)
        case .namesaved:
            room.rename("Ada") // i18n-skip
            guard await roomWaited(10, { room.you?.name == "Ada" && room.view?.nameChosen == true }) else { return false } // i18n-skip
            // The crossfade and the chat line's fade-in settle first.
            try? await Task.sleep(for: .milliseconds(600))
        case .namedby, .namedbysays:
            _ = await Task.detached { fake.memberRenames(name: "Mika", to: "Ada") }.value // i18n-skip
            guard await roomWaited(10, { room.members.contains { $0.name == "Ada" } }) else { return false } // i18n-skip
            if scene == .namedbysays {
                try? await Task.sleep(for: .milliseconds(1200))
                _ = await Task.detached { fake.memberSays(name: "Ada", message: "that bridge again") }.value // i18n-skip
            }
            try? await Task.sleep(for: .milliseconds(600))
        case .folded:
            // Paused for Ren, folded into the bar over the tabs with the chevron.
            room.keepRoom()
            guard await roomWaited(10, { room.you?.state == .playerClosed && !self.isPresented }) else { return false }
        case .chatoff:
            // The engine's Hide chat for this run only (the setting would outlive it), then a
            // line from Mika, which the engine keeps off the video.
            store.send(.room(.hideChat(hidden: true)))
            guard await roomWaited(10, { room.chatHidden }) else { return false }
            _ = await Task.detached { fake.memberSays(name: "Mika", message: "that bridge again") }.value // i18n-skip
            try? await Task.sleep(for: .milliseconds(600))
        case .ticks:
            // Two reactions close together share a tick; each member reacts once per 2 s.
            _ = await Task.detached {
                fake.memberReacts(name: "Mika", reaction: .laugh, at: 8)
                fake.memberReacts(name: "Ren", reaction: .gasp, at: 8.3)
                try? await Task.sleep(for: .milliseconds(2200))
                fake.memberReacts(name: "Mika", reaction: .clap, at: 31)
                fake.memberReacts(name: "Ren", reaction: .laugh, at: 47)
            }.value
            guard await roomWaited(10, { room.marks.count >= 4 }) else { return false }
            hold("room-shot", true)
            hover(at: 8.2)
            try? await Task.sleep(for: .milliseconds(600))
        case .unsent, .unsentechoed, .unsentarrives:
            // Mika's line, then yours, echoed late: past 5 s the engine gives it up, and the late
            // echo puts it in the conversation after all (F59, F60). The row's shot has its echo a
            // minute off, so the row is still up when the shot is taken.
            _ = await Task.detached { fake.memberSays(name: "Mika", message: "that bridge again") }.value // i18n-skip
            guard await roomWaited(10, { !room.lines.isEmpty }) else { return false }
            let late: Double = scene == .unsentechoed ? 8 : 60
            _ = await Task.detached { fake.ownEchoesLate(seconds: late) }.value
            room.draft = "save me a seat by the window" // i18n-skip
            guard room.say() else { return false }
            guard await roomWaited(10, { room.unsent != nil }) else { return false }
            if scene == .unsentechoed {
                guard await roomWaited(10, { room.unsent == nil && room.lines.count == 2 }) else { return false }
            }
            if scene == .unsentarrives {
                Task.detached {
                    try? await Task.sleep(for: .seconds(4))
                    fake.memberSays(name: "Mika", message: "is the window seat still free") // i18n-skip
                    try? await Task.sleep(for: .seconds(3))
                    fake.memberSays(name: "Mika", message: "never mind, found one") // i18n-skip
                }
            }
            try? await Task.sleep(for: .milliseconds(600))
        case .youchoosing:
            // The app's player plays the room's episode, which the fake's pose can't hold: choose
            // a source as a viewer would.
            room.chooseSource()
            _ = await roomWaited(10) { room.you?.state == .choosing }
            // Choosing is the player's Episodes and Sources panel's, open on Sources over the
            // room's panel, with the controls that opened it.
            pinnedControls = true
            try? await Task.sleep(for: .milliseconds(300))
            panelShot = PanelShot(tab: .sources)
            requestMenu(.episodes)
            try? await Task.sleep(for: .seconds(2))
        case .younosource where ProcessInfo.processInfo.environment["KAERI_START_CONTROLS"] != nil:
            // The room's panel with the controls a tap brings up: Episodes and Sources in the
            // header, and with `panel` that panel open on Sources.
            pinnedControls = true
            try? await Task.sleep(for: .milliseconds(600))
            if ProcessInfo.processInfo.environment["KAERI_START_CONTROLS"] == "panel" {
                panelShot = PanelShot(tab: .sources)
                requestMenu(.episodes)
                try? await Task.sleep(for: .seconds(3))
            }
        case .talkwrite, .talkkeys, .talklong:
            var talk = [
                ("Mika", "that bridge again"), ("Ren", "every single episode"), ("Mika", "it's the good bridge though"), // i18n-skip
                ("Ren", "the lanterns are new"), ("Mika", "wait, who lit them"), ("Ren", "no idea, keep watching"), // i18n-skip
                ("Mika", "okay this part is lovely"), ("Ren", "told you"), // i18n-skip
            ]
            if scene == .talklong {
                talk += [
                    ("Mika", "the music here though"), ("Ren", "same composer as the first season"), // i18n-skip
                    ("Mika", "how do you know that"), ("Ren", "I read the credits, like a normal person"), // i18n-skip
                    ("Mika", "nobody reads the credits"), ("Ren", "and yet here we are"), // i18n-skip
                ]
                // Three times over: longer than an iPad's column holds too.
                talk += talk + talk
            }
            for (name, message) in talk {
                _ = await Task.detached { fake.memberSays(name: name, message: message) }.value
            }
            guard await roomWaited(10, { room.lines.count >= talk.count }) else { return false }
            if scene == .talkwrite || scene == .talkkeys {
                // The lines settle first: the keyboard rises on its own.
                try? await Task.sleep(for: .milliseconds(1000))
                room.chatWanted = true
            }
            #if os(iOS)
            if scene == .talkkeys {
                Task { @MainActor in
                    try? await Task.sleep(for: .seconds(4))
                    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
                    try? await Task.sleep(for: .seconds(4))
                    room.chatWanted = true
                }
            }
            #endif
            try? await Task.sleep(for: .milliseconds(1200))
        case .sidewayswrite:
            room.draft = "that bridge again" // i18n-skip
            room.writing = true
        case .full, .fullcap:
            fullScreen = true
            try? await Task.sleep(for: .milliseconds(1800))
        case .menuseek, .menusay:
            let seek = scene == .menuseek
            Task.detached {
                try? await Task.sleep(for: .seconds(12))
                if seek { fake.memberSeeks(name: "Mika", to: 30) } else { fake.memberSays(name: "Mika", message: "that bridge again") } // i18n-skip
            }
        case .fullloop:
            Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(1500))
                self.fullScreen = true
                try? await Task.sleep(for: .milliseconds(4000))
                self.fullScreen = false
            }
        default: break
        }
        // The column's contents fade in after the window grows.
        try? await Task.sleep(for: .milliseconds(900))
        RoomStage.note("staged \(scene.rawValue)")
        room.staged = room.active
        return room.active
    }

    /// Watch together's page: three recent rooms on Fixtures titles, and the room or failure
    /// named. The engine keeps no recent rooms yet (LoadRecent answers none), so the page's list
    /// is staged.
    private func stagePlace(_ scene: RoomScene, store: AppStore) async -> Bool {
        let room = store.room
        guard await roomWaited(30, { store.titles.entries.count >= 3 }) else { return false }
        let kept = store.titles.entries.values.sorted { $0.title < $1.title }.prefix(3).map { $0 }
        let recent = [
            RecentRoom(roomId: "r1", title: kept[0].title, id: kept[0].id, episode: "8",
                       others: ["Mika", "Ren"], lastAt: "19:25", quiet: scene == .placerecentfail), // i18n-skip
            RecentRoom(roomId: "r2", title: kept[1].title, id: kept[1].id, episode: "3",
                       others: ["Mika"], lastAt: "Tuesday"), // i18n-skip
            RecentRoom(roomId: "r3", title: kept[2].title, id: kept[2].id, episode: "1",
                       others: [], lastAt: "18 November"), // i18n-skip
        ]
        room.stage(recent: recent, joinFailed: nil)
        switch scene {
        case .placejoinfail:
            // The engine's link whose relays never answer.
            guard let fake = store.startFakeRoom() else { return false }
            RoomStage.fake = fake
            room.stage(joining: fake.invite(by: "Mika"))
            _ = await Task.detached { fake.stage(scene: .unreachable) }.value
            guard await roomWaited(40, { room.joinFailure != nil }) else { return false }
            room.stage(recent: recent, joinFailed: room.joinFailed)
        case .placeinvite:
            // The link opened looks into the room without joining it.
            guard let fake = store.startFakeRoom() else { return false }
            RoomStage.fake = fake
            room.stage(peeking: fake.invite(by: "Mika")) // i18n-skip
            _ = await Task.detached { fake.stage(scene: .invited) }.value
            guard await roomWaited(30, { room.invitation != nil }) else { return false }
        case .placeroom:
            // In a room whose player was closed with Keep the room.
            guard let fake = store.startFakeRoom() else { return false }
            RoomStage.fake = fake
            _ = await Task.detached { fake.stage(scene: .watching) }.value
            RoomStage.tick(fake)
            guard await roomWaited(30, { room.inRoom && self.isPresented && room.view?.started == true }) else { return false }
            room.keepRoom()
            guard await roomWaited(10, { room.you?.state == .playerClosed }) else { return false }
            room.shown = false
        default:
            break
        }
        RoomModel.stillAt = Int64((Date.now.timeIntervalSince1970 * 1000).rounded())
        try? await Task.sleep(for: .milliseconds(900))
        return scene != .placeroom || room.active
    }

    private func roomWaited(_ seconds: Int, line: Int = #line, _ condition: @MainActor () -> Bool) async -> Bool {
        let deadline = ContinuousClock.now + .seconds(seconds)
        if !condition() { RoomStage.note("waits at RoomShots.swift:\(line)") }
        while !condition() {
            guard ContinuousClock.now < deadline else {
                // Flushed: the console is a file, and a shot that never gets ready is killed.
                print("KaeriDev: the room's wait at RoomShots.swift:\(line) ran out")
                fflush(stdout)
                return false
            }
            try? await Task.sleep(for: .milliseconds(50))
        }
        return true
    }
}
#endif
