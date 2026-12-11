// What the video area shows when your own player has nothing to show, or before play: the
// episode's banner with the room's words over it (the room board, v5). The room carries on in the
// column beside it.

import KaeriDesign
import KaeriKit
import KaeriStore
import SwiftUI

/// The room's episode as a full-bleed banner, by the hero-art rule.
struct RoomBanner: View {
    let id: AnilistId?
    @Environment(AppStore.self) private var store

    var body: some View {
        let entry = id.flatMap { store.titles[$0] }
        let url = entry.map { store.heroArt($0).url } ?? nil
        let image = url.flatMap { store.artwork.image($0) }
        ZStack {
            Palette.ground
            if let image {
                FilledArt(image: image).transition(.opacity)
            }
        }
        .animation(.fadeIn, value: image != nil)
        .clipped()
        .task(id: url) {
            if let url { await store.artwork.show(url, maxPixelSize: ScreenPixels.longSide) }
        }
    }
}

/// Which panel covers the video.
enum RoomVideoPanel: Equatable {
    /// Before play, or opened from an invite and not joined yet.
    case beforePlay(invited: Bool)
    case noSource
}

extension PlayerModel {
    /// The room's no-source state, so the Episodes and Sources panel chooses for the room.
    func followSources(of room: RoomModel) {
        let needs = room.needsSource
        roomNeedsSource = needs
        if let view = room.view, let id = view.episodeId {
            roomEpisode = (id: id, episode: view.episodeNumber)
        } else {
            roomEpisode = nil
        }
        guard needs else {
            roomChoosing = nil
            roomPlays = nil
            return
        }
        roomChoosing = { [weak room] (open: Bool) in room?.choosingSource(open) }
        roomPlays = { [weak room] (candidate: SourceCandidate) in room?.playSource(candidate) }
    }
}

extension RoomModel {
    /// The panel over the video, when one covers it.
    var videoPanel: RoomVideoPanel? {
        if invitation != nil { return .beforePlay(invited: true) }
        guard let view else { return nil }
        // Choosing a source is the player's Episodes and Sources panel's, over the video.
        if you?.state == .noSource { return .noSource }
        if !view.started { return .beforePlay(invited: false) }
        return nil
    }

    var episodeId: AnilistId? { invitation?.id ?? view?.episodeId }

    /// What the player follows of the room's no-source state, as one value to watch.
    var sourceKey: String { "\(needsSource) \(view?.episodeId.map { "\($0)" } ?? "") \(view?.episodeNumber ?? "")" }

    /// Play for everyone, before play: nobody waited for and no start counting down.
    var offersPlay: Bool { view?.waiting.isEmpty == true && view?.startsAtMs == nil }
}

/// The Mac's panel: the banner under a dusk gradient, the words at the bottom leading corner.
struct RoomMacVideoPanel: View {
    @Environment(AppStore.self) private var store
    let room: RoomModel
    let panel: RoomVideoPanel

    var body: some View {
        GeometryReader { proxy in
            ZStack(alignment: .topLeading) {
                RoomBanner(id: room.episodeId)
                LinearGradient(
                    stops: [
                        .init(color: Color(rgb: 0x0B0D18).opacity(0.92), location: 0),
                        .init(color: Color(rgb: 0x0B0D18).opacity(0.55), location: 0.6),
                        .init(color: Color(rgb: 0x0B0D18).opacity(0.35), location: 1),
                    ], startPoint: .bottom, endPoint: .top)
                content
                    .padding(.leading, 56)
                    // A narrow video (an iPad upright, beside the room's column) narrows the words.
                    .padding(.trailing, 32)
                    .padding(.top, max(60, proxy.size.height - 236))
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
        }
        .foregroundStyle(.silk)
    }

    private var number: String { room.invitation?.episode ?? room.view?.episodeNumber ?? "" }
    private var title: String { room.invitation?.title ?? room.view?.title ?? "" }

    @ViewBuilder
    private var content: some View {
        switch panel {
        case .beforePlay(let invited):
            VStack(alignment: .leading, spacing: 0) {
                Text(invited ? RoomCopy.roomIsWatching : RoomCopy.upInTheRoom)
                    .font(.system(size: 13, weight: .semibold)).foregroundStyle(.haze)
                // The show wraps rather than cuts, at any text size and in a narrow window.
                Text(title).font(.macShowTitle(size: 40)).fixedSize(horizontal: false, vertical: true).padding(.top, 6)
                Text(episodeLine).font(.system(size: 17)).padding(.top, 4)
                HStack(spacing: 8) {
                    Circle().fill(Palette.water).frame(width: 7, height: 7)
                    Text(RoomCopy.playsFromYourSources)
                }
                .font(.system(size: 14)).foregroundStyle(.haze).padding(.top, 10)
                if !invited, room.offersPlay {
                    HStack(spacing: 12) {
                        Button { room.play() } label: {
                            Label(RoomCopy.playForEveryone, systemImage: "play.fill")
                        }
                        .buttonStyle(RoomButtonStyle(kind: .glass, height: 44, size: 15, padding: 22))
                        Text(RoomCopy.anyoneCanStart).font(.system(size: 13)).foregroundStyle(.haze)
                    }
                    .padding(.top, 22)
                }
            }
            .frame(maxWidth: 640, alignment: .leading)
        case .noSource:
            VStack(alignment: .leading, spacing: 0) {
                Text(title).font(.macShowTitle(size: 28)).fixedSize(horizontal: false, vertical: true)
                Text(RoomCopy.noneHas(number)).font(.system(size: 17, weight: .semibold)).padding(.top, 6)
                Text(RoomCopy.lookedIn(room.sourceCount)).font(.system(size: 14)).foregroundStyle(.haze)
                    .fixedSize(horizontal: false, vertical: true).padding(.top, 4)
                HStack(spacing: 10) {
                    Button(RoomCopy.openSources) { room.openSources() }
                        .buttonStyle(RoomButtonStyle(kind: .primary, height: 36, size: 14, padding: 18))
                    Button { room.searchTitles() } label: { Label(RoomCopy.searchTitles, systemImage: "magnifyingglass") }
                        .buttonStyle(RoomButtonStyle(kind: .glass, height: 36, size: 14, padding: 16))
                }
                .padding(.top, 16)
            }
            .frame(maxWidth: 560, alignment: .leading)
        }
    }

    private var episodeLine: String {
        guard !number.isEmpty else { return "" }
        return RoomCopy.bannerEpisode(
            number, room.invitation == nil ? room.view?.roomEpisode?.name : nil,
            minutes: room.episodeId.flatMap { store.titles[$0]?.duration }.map(Int.init))
    }
}

/// Your own player opening while the room waits for it: the starting screen says so, and Don't
/// wait for me lets the room go on at once.
struct RoomDontWaitNote: View {
    let room: RoomModel

    var body: some View {
        RoomClock { now in
            let since = room.view?.waiting.first(where: \.you)?.sinceMs ?? now
            VStack(alignment: .leading, spacing: 10) {
                Text(RoomCopy.roomPausedUntil(RoomModel.seconds(since: since, now: now)))
                    .font(.system(size: 13)).foregroundStyle(.haze).monospacedDigit()
                Button(RoomCopy.dontWait) { room.dontWait() }
                    .buttonStyle(RoomButtonStyle(kind: .glass, height: 32, size: 13, padding: 16))
            }
        }
    }
}
