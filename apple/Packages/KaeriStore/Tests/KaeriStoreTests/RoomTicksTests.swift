// The room's reaction ticks on the seek bar, and Watch together's invite card naming its show once.

@testable import KaeriStore
import KaeriKit
import KaeriStrings
import Testing

@MainActor
struct RoomTicksTests {
    private func joined() -> RoomModel {
        let room = RoomModel()
        room.apply(.roomJoined(RoomView(
            roomId: "room-1", name: "Room", connection: .connected, playing: true, beforePlay: false,
            waiting: [], canCarryOn: false, relays: [])))
        return room
    }

    private func reacted(_ room: RoomModel, _ marks: [(Double, String)]) {
        room.apply(.roomChat(RoomConversation(
            lines: [], marks: marks.map { RoomReactionMark(at: $0.0, from: $0.1, reaction: .laugh, clock: RoomModel.clock($0.0)) }, failed: nil)))
    }

    @Test func reactionsCloseTogetherShareATick() {
        let room = joined()
        reacted(room, [(31, "Mika"), (8, "Mika"), (8.3, "Ren"), (47, "Ren")])
        // 60 s on a 600 pt line: 8 s and 8.3 s sit 3 pt apart.
        let ticks = room.ticks(duration: 60, width: 600)
        #expect(ticks.map(\.at) == [8, 31, 47])
        #expect(ticks[0].names == ["Mika", "Ren"])
        #expect(ticks[0].x == 80)
    }

    /// Your own reaction, once a relay echoes it: "You laughed at 12:04" in your chat, someone
    /// else's in theirs, and a tick for each on the seek bar (call 11).
    @Test func yourOwnReactionIsAYouLineAndATick() {
        let room = joined()
        room.apply(.roomChat(RoomConversation(
            lines: [
                RoomChatLine(id: 1, from: "Ada", you: true,
                             body: .reacted(reaction: .laugh, at: 724, with: []), muted: false, clock: "12:04"),
                RoomChatLine(id: 2, from: "Mika", you: false,
                             body: .reacted(reaction: .gasp, at: 730, with: []), muted: false, clock: "12:10"),
            ],
            marks: [RoomReactionMark(at: 724, from: "Ada", reaction: .laugh, clock: "12:04")], failed: nil)))
        #expect(room.lines.map(\.kind) == [
            .reaction(from: "Ada", reaction: .laugh, at: "12:04", you: true),
            .reaction(from: "Mika", reaction: .gasp, at: "12:10", you: false),
        ])
        #expect(RoomCopy.reacted("Ada", .laugh, "12:04", you: true) == "You laughed at 12:04")
        #expect(RoomCopy.reacted("Mika", .gasp, "12:10") == "Mika gasped at 12:10")
        #expect(room.ticks(duration: 1440, width: 600).map(\.at) == [724])
    }

    /// The same reaction from several people in the same second is one line naming all of them,
    /// as Linux and Android read it (F117): the engine's `with` joins the names.
    @Test func aJoinedReactionNamesEveryoneOnItsLine() throws {
        let room = joined()
        room.apply(.roomChat(RoomConversation(
            lines: [RoomChatLine(id: 1, from: "Android", you: false,
                                 body: .reacted(reaction: .laugh, at: 1155, with: ["Linux"]), muted: false, clock: "19:15")],
            marks: [], failed: nil)))
        let line = try #require(room.lines.first)
        guard case .reaction(let from, let reaction, let at, let you) = line.kind else {
            Issue.record("not a reaction line: \(line.kind)")
            return
        }
        #expect(RoomCopy.reacted(from, reaction, at, you: you) == "Android and Linux laughed at 19:15")
    }

    /// A reaction's moment is the engine's, the same on every platform (F34): the line says it as
    /// given, and `at` only places the tick. The tick's label takes the pointer's time (F55).
    @Test func aReactionsMomentIsTheEnginesOnTheLine() {
        let room = joined()
        room.apply(.roomChat(RoomConversation(
            lines: [RoomChatLine(id: 1, from: "Mika", you: false,
                                 body: .reacted(reaction: .clap, at: 670.9, with: []), muted: false, clock: "11:10")],
            marks: [RoomReactionMark(at: 670.9, from: "Mika", reaction: .clap, clock: "11:10")], failed: nil)))
        #expect(room.lines.map(\.kind) == [.reaction(from: "Mika", reaction: .clap, at: "11:10")])
        let ticks = room.ticks(duration: 1440, width: 1440)
        #expect(ticks.first?.label(at: "11:12").hasPrefix("11:12") == true)
        #expect(ticks.first?.x == 670.9)
    }

    /// Your own reaction's tick names you "You", first, whoever reacted before you in the same
    /// tick (call 19): "12:04 · You", "12:04 · You and Ren".
    @Test func yourOwnTickNamesYouFirst() {
        let room = joined()
        room.apply(.roomChat(RoomConversation(
            lines: [],
            marks: [
                RoomReactionMark(at: 724, from: "Ada", reaction: .laugh, clock: "12:04", you: true),
                RoomReactionMark(at: 900, from: "Ren", reaction: .gasp, clock: "15:00"),
                RoomReactionMark(at: 900.2, from: "Ada", reaction: .clap, clock: "15:00", you: true),
            ],
            failed: nil)))
        let ticks = room.ticks(duration: 1440, width: 1440)
        #expect(ticks.map(\.names) == [[RoomCopy.you], [RoomCopy.you, "Ren"]])
        #expect(ticks[0].label(at: "12:04") == L.roomTickLabel(time: "12:04", names: RoomCopy.you))
        #expect(!ticks[0].label(at: "12:04").contains("Ada"))
        #expect(ticks[1].label(at: "15:00").contains("You") && ticks[1].label(at: "15:00").contains("Ren"))
    }

    @Test func noTicksWithChatHiddenOrOutsideARoom() {
        let room = joined()
        reacted(room, [(8, "Mika")])
        room.chatHidden = true
        #expect(room.ticks(duration: 60, width: 600).isEmpty, "Hide chat takes the ticks off the seek bar")
        room.chatHidden = false
        room.apply(.roomLeft(why: .left))
        #expect(room.marks.isEmpty)
        #expect(room.ticks(duration: 60, width: 600).isEmpty)
    }

    @Test func aMarkPastTheEpisodeHasNoTick() {
        let room = joined()
        reacted(room, [(-1, "Mika"), (70, "Ren")])
        #expect(room.ticks(duration: 60, width: 600).isEmpty)
        #expect(room.ticks(duration: 0, width: 600).isEmpty)
    }

    @Test func theTickLabelNamesWhoReacted() {
        #expect(RoomCopy.reactors(["Ren"]) == "Ren")
        #expect(RoomCopy.reactors(["Ren", "Mika"]).contains("Mika"))
        #expect(RoomCopy.reactors(["Ren", "Mika", "Sora", "Noa"]).contains("2"))
        let tick = ReactionTick(at: 724, x: 0, names: ["Ren", "Mika"])
        #expect(tick.label(at: "12:06").hasPrefix("12:06"))
    }

    @Test func anInviteCardNamesItsShowOnce() {
        let room = RoomModel()
        room.open(invite: "kaeri://room#invite.example")
        room.apply(.roomGlimpse(RoomGlimpse(
            by: "Mika", roomEpisode: RoomEpisodeInfo(id: 900_001, episode: "9", title: "Stardust Wayfarer"),
            invite: "kaeri://room#invite.example")))
        let status = room.status(now: 0)
        #expect(status.title == RoomCopy.invitedBy("Mika"))
        #expect(status.detail.isEmpty, "the card over the video names the show and episode, once (call 17)")
        #expect(RoomCopy.invitation == "Invitation", "the room's heading while invited, in place of the show")
        #expect(room.cardDetail(status) == room.episodeName("9"))
        #expect(!room.cardDetail(status).contains("Stardust Wayfarer"))
    }

    @Test func anInviteToARoomNoOneAnsweredInTakesTheLinksOwnEpisode() {
        // The look heard no one, so it has no episode: the link's show and episode stand in,
        // nobody is listed, and Join ends with No one answered over the player.
        let link = "kaeri://room#v=3&k=key.example&by=Ren&n=Stardust%20Wayfarer&e=7"
        let room = RoomModel()
        room.open(invite: link)
        room.apply(.roomGlimpse(RoomGlimpse(by: "Ren", invite: link)))
        let invitation = try! #require(room.invitation)
        #expect(invitation.title == "Stardust Wayfarer")
        #expect(invitation.episode == "7")
        #expect(invitation.names.isEmpty)
        room.accept()
        room.apply(.roomLeft(why: .failed(reason: .roomLookNoAnswer)))
        #expect(room.failureNotice == .noAnswer)
        // A room that answered tells its own, whatever the link was written with.
        let answered = RoomModel()
        answered.open(invite: link)
        answered.apply(.roomGlimpse(RoomGlimpse(
            by: "Ren", roomEpisode: RoomEpisodeInfo(id: 900_001, episode: "9", title: "Summer Wind"),
            invite: link)))
        #expect(answered.invitation?.title == "Summer Wind")
        #expect(answered.invitation?.episode == "9")
        // A link with neither leaves them empty.
        #expect(RoomModel.linkEpisode("kaeri://room#invite.example") == (nil, nil))
    }

    // MARK: Settings ▸ Relays

    private func relays(
        chosen: [String] = [], spares: [String] = ["wss://spare-1.example", "wss://spare-2.example"]
    ) -> (RoomModel, () -> [Command]) {
        let room = RoomModel()
        var sent: [Command] = []
        room.send = { sent.append($0) }
        room.apply(.roomRelays(RoomRelaySettings(
            defaults: ["wss://one.example", "wss://two.example"], spares: spares,
            defaultSpares: ["wss://spare-1.example", "wss://spare-2.example"], chosen: chosen)))
        return (room, { sent })
    }

    @Test func newRoomsUseTheDefaultsUntilSettingsHasAList() {
        let (room, _) = relays()
        #expect(room.newRoomRelays == ["wss://one.example", "wss://two.example"])
        #expect(room.relaysAreDefault)
        let (own, _) = relays(chosen: ["wss://home.example"])
        #expect(own.newRoomRelays == ["wss://home.example"])
        #expect(!own.relaysAreDefault)
    }

    @Test func addingARelaySendsTheWholeList() {
        let (room, sent) = relays()
        #expect(room.addRelay("relay.home.example"))
        #expect(sent() == [.room(.setRelays(relays: ["wss://one.example", "wss://two.example", "wss://relay.home.example"]))])
        #expect(!room.addRelay("ws://far.example"), "plain ws:// only on this machine or its network")
        #expect(room.addRelay("wss://one.example"))
        #expect(sent().count == 1, "one already listed is left as it is")
    }

    @Test func theLastRelayStaysAndRestoreSendsNoList() {
        let (room, sent) = relays(chosen: ["wss://home.example", "wss://one.example"])
        room.removeRelay("wss://home.example")
        room.removeRelay("wss://one.example")
        #expect(room.newRoomRelays == ["wss://one.example"])
        room.restoreRelays()
        #expect(sent() == [.room(.setRelays(relays: ["wss://one.example"])), .room(.setRelays(relays: []))])
        #expect(room.relaysAreDefault)
    }

    @Test func listingTheDefaultsAgainIsNoListOfItsOwn() {
        let (room, sent) = relays(chosen: ["wss://one.example"])
        #expect(room.addRelay("wss://two.example"))
        #expect(sent() == [.room(.setRelays(relays: []))])
        #expect(room.relaysAreDefault)
    }

    @Test func aSpareComesOffAndRestorePutsTheBuiltInOnesBack() {
        let (room, sent) = relays()
        room.removeSpare("wss://spare-1.example")
        #expect(room.relaySettings?.spares == ["wss://spare-2.example"])
        #expect(!room.relaysAreDefault)
        room.restoreRelays()
        #expect(sent() == [
            .room(.setSpareRelays(relays: ["wss://spare-2.example"])),
            .room(.setSpareRelays(relays: ["wss://spare-1.example", "wss://spare-2.example"])),
        ], "the list for new rooms was already the defaults")
        #expect(room.relaysAreDefault)
    }

    @Test func restoreSetsBothListsBack() {
        let (room, sent) = relays(chosen: ["wss://home.example"], spares: [])
        room.restoreRelays()
        #expect(sent() == [
            .room(.setRelays(relays: [])),
            .room(.setSpareRelays(relays: ["wss://spare-1.example", "wss://spare-2.example"])),
        ])
    }

    // MARK: Looks

    private let invite = "kaeri://room#invite.example"

    @Test func onlyTheInviteLookedIntoBecomesAnInvitation() {
        let room = RoomModel()
        room.open(invite: invite)
        room.apply(.roomGlimpse(RoomGlimpse(by: "Mika", invite: "kaeri://room#other.example")))
        #expect(room.invitation == nil, "another look's glimpse")
        room.apply(.roomGlimpse(RoomGlimpse(by: "Mika")))
        #expect(room.invitation == nil, "a recent room's glimpse")
        room.apply(.roomGlimpse(RoomGlimpse(by: "Mika", invite: invite)))
        #expect(room.invitation?.by == "Mika")
        #expect(room.invitation?.link == invite)
    }

    @Test func anInvitationNeverShowsOverARoomSoItsPageHasNoLeave() {
        // The header's Invite, Details and Leave stand on `inRoom` (PhoneRoom's title row,
        // RoomColumn's header), so the invite page offers none of them (F39) as long as no
        // invitation shows over a joined room, and a join puts the invitation away.
        let invited = RoomModel()
        invited.open(invite: invite)
        invited.apply(.roomGlimpse(RoomGlimpse(by: "Mika", invite: invite)))
        #expect(invited.invitation != nil)
        #expect(!invited.inRoom, "the invite page: no Leave")

        let room = joined()
        room.open(invite: invite)
        room.apply(.roomGlimpse(RoomGlimpse(by: "Mika", invite: invite)))
        #expect(room.invitation == nil, "no invite page over the room this device is in")
        #expect(room.inRoom)

        invited.apply(.roomJoined(room.view!))
        #expect(invited.invitation == nil, "joined: the room's page, with its Leave")
    }

    @Test func anInviteLookThatFailsSaysWhy() {
        let room = RoomModel()
        room.open(invite: invite)
        room.apply(.roomLookFailed(roomId: "", reason: .roomLookOldInvite, invite: "kaeri://room#other.example", why: .oldInvite))
        #expect(room.joinFailed == nil, "another look's failure")
        room.apply(.roomLookFailed(roomId: "", reason: .roomLookOldInvite, invite: invite, why: .oldInvite))
        #expect(room.joinFailed == invite)
        #expect(room.joinFailure == .oldInvite)
        #expect(room.invitation == nil)
    }

    @Test func aLookFailingNeverLeavesTheRoomYouAreIn() {
        let room = joined()
        room.open(invite: invite)
        room.apply(.roomLookFailed(roomId: "", reason: .roomLookUnreachable, invite: invite, why: .unreachable))
        room.apply(.roomLookFailed(roomId: "r9", reason: .roomLookNotKept, invite: nil, why: nil))
        #expect(room.inRoom)
    }

    @Test func aLeaveWithNoRoomKeepsTheInvitation() {
        let room = RoomModel()
        room.open(invite: invite)
        room.apply(.roomGlimpse(RoomGlimpse(by: "Mika", invite: invite)))
        room.apply(.roomLeft(why: .unreachable))
        #expect(room.invitation != nil, "nothing was joined, so nothing is left")
    }

    // MARK: Neon's second pass

    @Test func noRelayIsAddedBeforeTheEngineHasSaidTheList() {
        let room = RoomModel()
        var sent: [Command] = []
        room.send = { sent.append($0) }
        #expect(!room.addRelay("wss://home.example"), "the defaults aren't known yet")
        #expect(sent.isEmpty)
    }

    @Test func relayAddressesAreKeptInLowerCase() {
        #expect(RoomRelays.address("WSS://Relay.Home.Example") == "wss://relay.home.example")
        #expect(RoomRelays.address("Relay.Home.Example/Path") == "wss://relay.home.example/Path")
        #expect(RoomRelays.shown(RoomRelays.address("WSS://one.example")!) == "one.example")
        let (room, sent) = relays()
        #expect(room.addRelay("wss://ONE.example"))
        #expect(sent().isEmpty, "the same relay in other letters is already listed")
    }

    @Test func questionsOverThePlayerHoldTheKeys() {
        let room = joined()
        #expect(!room.holdsKeys)
        room.moving = true
        #expect(room.holdsKeys)
        room.moving = false
        room.popover = .editRelays
        #expect(room.holdsKeys)
        #expect(!room.popoverClosesOutside, "Edit relays keeps its edits")
        room.popover = .details
        #expect(room.popoverClosesOutside)
    }

    @Test func aRoomsEpisodeNeverOpensAtThisDevicesResumePoint() {
        let room = joined()
        var sent: [Command] = []
        room.send = { sent.append($0) }
        for kind in [RoomStartKind.start, .moveOn, .rejoin] {
            room.apply(.roomStarted(id: 900_001, episode: "9", kind: kind, at: kind == .rejoin ? 724 : nil))
        }
        #expect(sent == Array(repeating: .play(id: 900_001, episode: "9", fromStart: true), count: 3),
                "from the start; the room's seat moves the player to its place")
    }
}
