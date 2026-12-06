// Your name in rooms: the editor hands the engine the field's text, the local line shows while
// no name is chosen, and an invite made with no name says "You're invited".

@testable import KaeriStore
import KaeriKit
import KaeriStrings
import Testing

@MainActor
struct RoomNameTests {
    private func listening() -> (RoomModel, () -> [Command]) {
        let room = RoomModel()
        var sent: [Command] = []
        room.send = { sent.append($0) }
        return (room, { sent })
    }

    private func joined(_ room: RoomModel, chosen: Bool) {
        room.apply(.roomJoined(RoomView(
            roomId: "room-1", name: chosen ? "Ada" : "Mac", connection: .connected, playing: true, beforePlay: false,
            waiting: [], canCarryOn: false, relays: [], nameChosen: chosen)))
    }

    @Test func theEngineSaysTheName() {
        let room = RoomModel()
        room.apply(.roomName(RoomNameView(chosen: nil, device: "Mac", max: 24)))
        #expect(room.seenAs == "Mac", "no name chosen: the device's word")
        #expect(room.deviceWord == "Mac")
        #expect(room.nameMax == 24)
        room.apply(.roomName(RoomNameView(chosen: "Ada", device: "Mac", max: 24)))
        #expect(room.seenAs == "Ada")
    }

    @Test func theEditorOpensOnTheNameAndSavesTheField() {
        let (room, sent) = listening()
        room.apply(.roomName(RoomNameView(chosen: "Ada", device: "Mac", max: 24)))
        room.editName()
        #expect(room.naming)
        #expect(room.nameDraft == "Ada")
        #expect(room.holdsKeys, "the editor has the keys while open")
        room.typeName("Mika")
        room.saveName()
        #expect(!room.naming)
        #expect(sent() == [.room(.rename(name: "Mika"))])
    }

    @Test func cancelSendsNothing() {
        let (room, sent) = listening()
        room.apply(.roomName(RoomNameView(chosen: nil, device: "Mac", max: 24)))
        room.editName()
        room.typeName("Ada")
        room.cancelName()
        #expect(!room.naming)
        #expect(sent().isEmpty)
    }

    @Test func theFieldIsCleanedAsItIsTyped() {
        let room = RoomModel()
        room.typeName("Ada\nfrom  the third floor and the fourth")
        #expect(!room.nameDraft.contains("\n"))
        #expect(!room.nameDraft.contains("  "))
        #expect(room.nameDraft.count <= 24, "a paste is cut at the limit")
    }

    @Test func emptyClearsTheName() {
        let (room, sent) = listening()
        room.apply(.roomName(RoomNameView(chosen: "Ada", device: "Mac", max: 24)))
        room.editName()
        room.typeName("")
        room.saveName()
        #expect(sent() == [.room(.rename(name: ""))])
    }

    @Test func theLocalLineShowsUntilANameIsChosen() {
        let room = RoomModel()
        #expect(!room.showsNameHint, "outside a room")
        joined(room, chosen: false)
        #expect(room.showsNameHint)
        joined(room, chosen: true)
        #expect(!room.showsNameHint)
    }

    @Test func anInviteWithNoNameSaysYoureInvited() {
        let room = RoomModel()
        let link = "kaeri://room#invite.example"
        room.open(invite: link)
        room.apply(.roomGlimpse(RoomGlimpse(by: nil, invite: link)))
        #expect(room.invitation != nil, "an invite with no name is still an invitation")
        #expect(room.status(now: 0).title == L.roomInvited)
        room.open(invite: link)
        room.apply(.roomGlimpse(RoomGlimpse(by: "Mika", invite: link)))
        #expect(room.status(now: 0).title == L.roomInvitedBy(name: "Mika"))
    }

    @Test func leavingClosesTheEditor() {
        let room = RoomModel()
        joined(room, chosen: false)
        room.editName()
        room.apply(.roomLeft(why: .left))
        #expect(!room.naming)
    }

    @Test func aMemberNameIsNeverTheShowsTitle() {
        let (room, _) = listening()
        joined(room, chosen: true)
        let view = try! #require(room.view)
        #expect(view.roomEpisode == nil)
        #expect(view.title == "", "a room with no episode yet has no title, not Ada")
    }
}
