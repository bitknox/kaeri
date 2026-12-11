// What a room leaves behind: nothing of one room carries into the next, a relay down never hides
// what the room waits on, and a relay is checked as the room protocol takes it.

@testable import KaeriStore
import KaeriKit
import Testing

@MainActor
struct RoomLeftTests {
    private func view(relays: [RelayHealth] = [], waiting: [PausedFor] = [], canCarryOn: Bool = false) -> RoomView {
        RoomView(
            roomId: "room-1", name: "Room", connection: .connected, playing: true, beforePlay: false,
            waiting: waiting, canCarryOn: canCarryOn, relays: relays)
    }

    @Test func leavingClearsWhatTheRoomLeftBehind() {
        let room = RoomModel()
        room.apply(.roomJoined(view()))
        room.skipTo = 84
        room.draft = "back in two"
        room.chosen = "source-a"
        room.chatHidden = true
        room.apply(.roomLeft(why: .left))
        #expect(room.skipTo == nil, "the old room's opening offers no Skip in the next")
        #expect(room.draft.isEmpty)
        #expect(room.chosen == nil)
        #expect(room.choices.isEmpty)
        #expect(!room.chatHidden)
        #expect(!room.active)
    }

    @Test func anInviteThatFailsLeavesNoInvitation() {
        let room = RoomModel()
        room.open(invite: "kaeri://room#invite.example")
        room.apply(.roomGlimpse(RoomGlimpse(by: "Ren", invite: "kaeri://room#invite.example")))
        #expect(room.invitation != nil)
        room.accept()
        room.apply(.roomLeft(why: .unreachable))
        #expect(room.invitation == nil, "a failed join shows its failure, not an empty room")
        #expect(!room.active)
        #expect(room.joinFailure == .unreachable)
    }

    @Test func aJoinNoOneAnswersSaysWhyAfterJoining() {
        // Joined by an invite into a room no one is in: the engine ends it 20 s later, after
        // RoomJoined, and the place says why with the link back in the field.
        let link = "kaeri://room#invite.example"
        let room = RoomModel()
        room.open(invite: link)
        room.apply(.roomGlimpse(RoomGlimpse(by: "Ren", invite: link)))
        room.accept()
        room.apply(.roomJoined(view()))
        #expect(room.joinFailed == nil)
        room.apply(.roomLeft(why: .failed(reason: .roomLookNoAnswer)))
        #expect(!room.active)
        #expect(room.joinFailed == link)
        #expect(room.joinText == link)
        #expect(room.joinFailure == .noAnswer)
    }

    @Test func joiningLastsUntilTheRoomAnswersOrTheJoinFails() {
        let room = RoomModel()
        room.joinText = "kaeri://room#invite.example"
        room.join()
        #expect(room.joiningNow, "Join says Joining… while it is under way")
        room.apply(.roomLeft(why: .unreachable))
        #expect(!room.joiningNow, "a failed join ends it")
        room.join()
        room.apply(.roomJoined(view()))
        #expect(!room.joiningNow, "joined ends it")
        // Rejoin, from that room: the row says Joining… through the old room's Left, until the
        // look fails.
        room.apply(.roomRecent([RoomRecent(roomId: "room-2", id: 1, title: "Room two", episode: "3", names: ["Ren"], lastAt: 0, coverUrl: nil)]))
        let recent = try! #require(room.recent.first)
        room.rejoin(recent)
        room.apply(.roomLeft(why: .left))
        #expect(room.rejoiningNow("room-2"))
        #expect(!room.rejoiningNow("room-1"))
        room.apply(.roomLeft(why: .unreachable))
        #expect(!room.rejoiningNow("room-2"))
    }

    @Test func aFailureIsTitledByItsReason() {
        // Couldn't reach is only for relays that didn't answer; a replaced invite and a room
        // where no one answered say so.
        #expect(RoomJoinFailure(.failed(reason: .roomLookReplaced)) == .replaced)
        #expect(RoomJoinFailure(.failed(reason: .roomLookNoAnswer)) == .noAnswer)
        #expect(RoomJoinFailure(.unreachable) == .unreachable)
        #expect(RoomJoinFailure(.failed(reason: .roomLookNotAnInvite)) == .failed(Msg.roomLookNotAnInvite.text))
        #expect(RoomJoinFailure(.left) == nil)
    }

    @Test func aFailedJoinIsSaidOverThePlayerUntilRead() {
        // The player covers Watch together's page, so a join's failure is also kept to say over
        // the player: once, gone when read or when the next join starts, while the page keeps it.
        let link = "kaeri://room#invite.example"
        let room = RoomModel()
        room.open(invite: link)
        room.apply(.roomGlimpse(RoomGlimpse(by: "Ren", invite: link)))
        room.accept()
        room.apply(.roomLeft(why: .failed(reason: .roomLookReplaced)))
        #expect(room.failureNotice == .replaced)
        room.noticeRead()
        #expect(room.failureNotice == nil)
        #expect(room.joinFailure == .replaced, "the page still says it")
        room.join()
        room.apply(.roomLeft(why: .failed(reason: .roomLookNoAnswer)))
        #expect(room.failureNotice == .noAnswer)
        room.join()
        #expect(room.failureNotice == nil, "the next join starts clean")
        // An opened invite that finds nothing is said the same way.
        room.apply(.roomLeft(why: .left))
        room.open(invite: link)
        room.apply(.roomLookFailed(roomId: "", reason: .roomLookUnreachable, invite: link, why: .unreachable))
        #expect(room.failureNotice == .unreachable)
        // A screenshot's staged failure is the page's alone.
        let staged = RoomModel()
        staged.stage(recent: [], joinFailed: link)
        #expect(staged.failureNotice == nil)
    }

    @Test func leavingARoomJoinedByInviteShowsNoFailure() {
        let link = "kaeri://room#invite.example"
        let room = RoomModel()
        room.open(invite: link)
        room.apply(.roomGlimpse(RoomGlimpse(by: "Ren", invite: link)))
        room.accept()
        room.apply(.roomJoined(view()))
        room.apply(.roomLeft(why: .left))
        #expect(room.joinFailed == nil)
        // Nor does the next room, started here, take the old invite for its own.
        room.apply(.roomJoined(view()))
        room.apply(.roomLeft(why: .failed(reason: .roomLookNoAnswer)))
        #expect(room.joinFailed == nil)
    }

    @Test(arguments: [false, true])
    func aJoinFromARoomLeavesItAndStillSaysWhyItFailed(failureFirst: Bool) {
        // Asked Leave the room? first, Join leaves the room even for a link that's no room's
        // (the engine refuses those without leaving). The old room's Left and the failure come in
        // either order, and the failure still shows under Join a room.
        let link = "not a room's link"
        let room = RoomModel()
        var sent: [Command] = []
        room.send = { sent.append($0) }
        room.apply(.roomJoined(view()))
        room.joinText = link
        room.join()
        #expect(sent == [.room(.leave), .room(.lobby(invite: link, name: nil, pick: nil, anyway: false))])
        let failed = Event.roomLeft(why: .failed(reason: .roomLookNotAnInvite))
        if failureFirst {
            room.apply(failed)
            room.apply(.roomLeft(why: .left))
        } else {
            room.apply(.roomLeft(why: .left))
            room.apply(failed)
        }
        #expect(!room.inRoom)
        #expect(room.joinFailed == link)
        #expect(room.joinFailure == .failed(Msg.roomLookNotAnInvite.text))
    }

    @Test func aRejoinFromARoomThatNobodyAnswersSaysSo() {
        let room = RoomModel()
        var sent: [Command] = []
        room.send = { sent.append($0) }
        room.apply(.roomRecent([RoomRecent(roomId: "room-2", id: 1, title: "Room two", episode: "3", names: ["Ren"], lastAt: 0, coverUrl: nil)]))
        room.apply(.roomJoined(view()))
        let recent = try! #require(room.recent.first)
        room.rejoin(recent)
        #expect(sent == [.room(.leave), .room(.rejoin(roomId: "room-2"))])
        room.apply(.roomLeft(why: .left))
        room.apply(.roomLeft(why: .unreachable))
        #expect(room.recent.first?.quiet == true, "the row says Nobody answered")
    }

    @Test func joinFromWatchTogetherAsksBeforeLeavingARoom() {
        let link = "kaeri://room#invite.example"
        let room = RoomModel()
        var sent: [Command] = []
        room.send = { sent.append($0) }
        room.joinText = link
        // Out of a room Join goes at once.
        room.leavingFirst(.join)
        #expect(room.afterLeaving == nil)
        #expect(sent.count == 1)
        sent = []
        room.apply(.roomJoined(view()))
        room.joinText = link
        room.leavingFirst(.join)
        #expect(room.afterLeaving == .join)
        #expect(sent.isEmpty, "nothing is left before the answer")
        room.leaveAndGo()
        #expect(room.afterLeaving == nil)
        #expect(sent == [.room(.leave), .room(.lobby(invite: link, name: nil, pick: nil, anyway: false))])
    }

    @Test func cancelledTheRoomStays() {
        let room = RoomModel()
        var sent: [Command] = []
        room.send = { sent.append($0) }
        room.apply(.roomJoined(view()))
        room.joinText = "kaeri://room#invite.example"
        room.leavingFirst(.join)
        room.afterLeaving = nil
        #expect(room.inRoom)
        #expect(sent.isEmpty)
    }

    @Test func anInviteOpenedInARoomWaitsInJoinARoom() {
        let link = "kaeri://room#invite.example"
        let room = RoomModel()
        var sent: [Command] = []
        room.send = { sent.append($0) }
        room.apply(.roomJoined(view()))
        room.open(invite: link)
        #expect(room.joinText == link)
        #expect(room.inRoom, "nothing is left until Join is asked")
        #expect(sent.isEmpty, "no look into it while in a room")
    }

    @Test func leavingWithNoAttemptLeavesNoneBehind() {
        let room = RoomModel()
        room.apply(.roomJoined(view()))
        room.apply(.roomLeft(why: .left))
        // A stray failure after a plain Leave is nobody's.
        room.apply(.roomLeft(why: .unreachable))
        #expect(room.joinFailed == nil)
        #expect(room.joinFailure == nil)
    }

    @Test func aNewRoomAsksBeforeQuittingAgain() {
        let room = RoomModel()
        room.apply(.roomJoined(view()))
        room.leaveToQuit()
        room.apply(.roomLeft(why: .left))
        // The quit was cancelled after all; the next room asks again.
        room.apply(.roomJoined(view()))
        room.playerShown = true
        #expect(!room.leftToQuit)
        #expect(room.asksBeforeQuitting())
    }

    @Test func aRelayDownKeepsCarryOn() {
        let room = RoomModel()
        let ren = PausedFor(id: "m-ren", name: "Ren", reason: .loading, sinceMs: 0)
        room.apply(.roomJoined(view(
            relays: [RelayHealth(url: "wss://one.example", healthy: false), RelayHealth(url: "wss://two.example", healthy: true)],
            waiting: [ren], canCarryOn: true)))
        let status = room.status(now: 25_000)
        #expect(status.action == .carryOn(["Ren"]))
        #expect(status.waits)
    }

    @Test func aloneTheWaitForYouSaysWhyNotWhoWaits() {
        let room = RoomModel()
        let you = PausedFor(id: "m-ada", name: "Ada", you: true, reason: .loading, sinceMs: 0)
        room.apply(.roomJoined(view(waiting: [you])))
        room.apply(.roomMembers([RoomMember(id: "m-ada", name: "Ada", you: true, state: .loading, sinceMs: 0)]))
        let alone = room.status(now: 3_000)
        #expect(alone.title == RoomCopy.pausedForYou)
        #expect(alone.detail == RoomCopy.loading(3), "no empty list of who waits")
        // Seeking says so; with someone else there, it names them.
        room.apply(.roomJoined(view(waiting: [PausedFor(id: "m-ada", name: "Ada", you: true, reason: .seeking, sinceMs: 0)])))
        #expect(room.status(now: 2_000).detail == RoomCopy.seeking(2))
        room.apply(.roomMembers([
            RoomMember(id: "m-ada", name: "Ada", you: true, state: .loading, sinceMs: 0),
            RoomMember(id: "m-mika", name: "Mika", you: false, state: .watching),
        ]))
        #expect(room.status(now: 2_000).detail == RoomCopy.areWaiting(["Mika"], 2))
    }

    @Test func yourFaceOnTheFoldedBarIsWithTheRoom() {
        // The room board's bar: folding closes your player, which the others see; your own bar
        // still shows you with the room, and the others as they are.
        let room = RoomModel()
        let you = RoomMember(id: "m-ada", name: "Ada", you: true, state: .playerClosed, sinceMs: 0)
        let ren = RoomMember(id: "m-ren", name: "Ren", you: false, state: .playerClosed, sinceMs: 0)
        room.apply(.roomMembers([you, RoomMember(id: "m-mika", name: "Mika", you: false, state: .watching), ren]))
        #expect(room.barLook(you, now: 0) == RoomFaceLook(ring: .with, dim: 1, pauseBadge: false, error: false))
        #expect(room.barLook(ren, now: 0) == room.look(ren, now: 0), "only your own face")
        #expect(room.look(you, now: 0).dim == 0.5, "the room's list keeps Player closed")
        room.apply(.roomMembers([you, RoomMember(id: "m-mika", name: "Mika", you: false, state: .paused)]))
        #expect(room.barLook(you, now: 0).ring == .paused)
    }

    @Test func theEditorKeepsWhatOpenedItForFocusToGoBack() {
        // The room name board: closing the editor puts focus back on what opened it.
        let room = RoomModel()
        room.editName(from: .more)
        #expect(room.naming && room.nameOpener == .more)
        room.cancelName()
        #expect(!room.naming && room.nameOpener == .more, "still known as the editor closes")
        room.editName()
        #expect(room.nameOpener == nil)
    }

    @Test func someoneWhoLeftNoLongerCountsWhileTheirRowShows() {
        // F95: the engine keeps a Left member for a few seconds, for the dimmed row; the header's
        // count drops at once.
        let room = RoomModel()
        room.apply(.roomJoined(view()))
        room.apply(.roomMembers([
            RoomMember(id: "m-ada", name: "Ada", you: true, state: .watching),
            RoomMember(id: "m-mika", name: "Mika", you: false, state: .watching),
            RoomMember(id: "m-ren", name: "Ren", you: false, state: .watching),
        ]))
        #expect(room.here == 3)
        room.apply(.roomMembers([
            RoomMember(id: "m-ada", name: "Ada", you: true, state: .watching),
            RoomMember(id: "m-mika", name: "Mika", you: false, state: .watching),
            RoomMember(id: "m-ren", name: "Ren", you: false, state: .left),
        ]))
        #expect(room.people.map(\.name) == ["Ada", "Mika", "Ren"], "the Left row still shows")
        #expect(room.here == 2)
        #expect(room.headerLine == RoomCopy.inTheRoom("", 2))
    }

    @Test func aRelayDownIsSaidWhenNothingElseIs() {
        let room = RoomModel()
        room.apply(.roomJoined(view(relays: [
            RelayHealth(url: "wss://one.example", healthy: false), RelayHealth(url: "wss://two.example", healthy: true),
        ])))
        #expect(room.status(now: 0).detail == RoomCopy.relaysDown(1, 2))
    }

    @Test func openSourcesClosesThePlayerFirstAndKeepsTheRoom() {
        let room = RoomModel()
        var sent: [Command] = []
        var opened = 0
        var searched: [String] = []
        room.send = { sent.append($0) }
        room.showSources = { opened += 1 }
        room.showSearch = { searched.append($0) }
        room.closesPlayer = {}
        var watching = view()
        watching.roomEpisode = RoomEpisodeInfo(id: 900_001, episode: "9", title: "Stardust Wayfarer")
        room.apply(.roomJoined(watching))
        room.playerShown = true
        room.openSources()
        #expect(sent == [.room(.closePlayer)], "the room is kept, not left")
        #expect(opened == 0, "nothing opens under a player still going")
        room.playerShown = false
        #expect(opened == 1)
        room.searchTitles()
        #expect(searched == ["Stardust Wayfarer"], "the show's title, never a member's name")
        #expect(sent.count == 1, "with the player gone, Search titles opens at once")
    }

    @Test func hiddenChatKeepsOnlyTheRoomsOwnLines() {
        let room = RoomModel()
        room.lines = [
            RoomLine(id: 1, kind: .system("Ren paused at 3:10")),
            RoomLine(id: 2, kind: .chat(from: "Mika", text: "that bridge again", you: false)),
            RoomLine(id: 3, kind: .reaction(from: "Ren", reaction: .laugh, at: "3:12")),
        ]
        #expect(room.shownLines.count == 3)
        room.chatHidden = true
        #expect(room.shownLines.map(\.id) == [1], "people's lines and reactions stay off the screen")
    }

    @Test(arguments: [
        ("relay.example", "wss://relay.example"),
        ("wss://relay.example/path", "wss://relay.example/path"),
        ("  wss://relay.example  ", "wss://relay.example"),
        ("ws://localhost:8080", "ws://localhost:8080"),
        ("ws://box.local", "ws://box.local"),
        ("localhost:7777", "wss://localhost:7777"),
    ])
    func relaysTheProtocolTakes(_ typed: String, _ sent: String) {
        #expect(RoomRelays.address(typed) == sent)
    }

    @Test(arguments: ["", "not-a-url", "ws://relay.example", "https://relay.example", "wss://", "wss://a b.example", "wss://user@relay.example"])
    func relaysItRefuses(_ typed: String) {
        #expect(RoomRelays.address(typed) == nil)
    }

    @Test func theListShowsAddressesWithoutWss() {
        #expect(RoomRelays.shown("wss://relay.example") == "relay.example")
        #expect(RoomRelays.shown("ws://localhost:8080") == "ws://localhost:8080")
    }

    @Test func underASecondBehindIsCatchingUpNeverZeroSeconds() {
        // F114: the engine's raw behind under 1 s rounded to "Behind · 0 s" on the row and
        // "You're 0 s behind" in the heading. Under a second (or none said) is "Catching up".
        let room = RoomModel()
        room.apply(.roomJoined(view()))
        func behind(_ you: Float?, _ mika: Float?) {
            room.apply(.roomMembers([
                RoomMember(id: "m-ada", name: "Ada", you: true, state: .behind, behindS: you),
                RoomMember(id: "m-mika", name: "Mika", you: false, state: .behind, behindS: mika),
            ]))
        }
        behind(0.4, 0.49)
        #expect(room.status(now: 0).detail == RoomCopy.catchingUp)
        #expect(room.word(room.people[1], now: 0) == RoomCopy.catchingUp)
        behind(nil, nil)
        #expect(room.status(now: 0).detail == RoomCopy.catchingUp)
        #expect(room.word(room.people[1], now: 0) == RoomCopy.catchingUp)
        behind(0.999, 0.999)
        #expect(room.word(room.people[1], now: 0) == RoomCopy.catchingUp)
        // From 1 s the seconds show.
        behind(1.0, 2.6)
        #expect(room.status(now: 0).detail == RoomCopy.youreBehind(1))
        #expect(room.word(room.people[1], now: 0) == RoomCopy.behind(3))
        #expect(RoomCopy.catchingUp == "Catching up")
    }
}
