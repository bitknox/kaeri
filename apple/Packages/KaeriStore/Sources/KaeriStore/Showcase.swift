// Rows the testing engine has none of, for screenshots of the screens that show them: providers
// from plugin stores, the stores themselves, a download queue, the torrent proxy's check. Invented,
// as the design boards invent them, and only ever on the testing engine.

import KaeriKit
import CoreGraphics
import Foundation
import ImageIO
#if canImport(UIKit)
import UIKit
#endif

#if FIXTURES

/// What a screenshot can ask the Fixtures app to show beside the testing engine's own data, with
/// `-KaeriShowcase <name>`: `sources`, `stores`, `downloads`, `invite`, or `all`; and
/// `update`, a newer release with its notice, and `pale`, 900001 renamed to a title long enough to
/// wrap and given a near-white banner, which `all` leaves out; `offline`, the device without a
/// network, what was loaded staying; `stranded`, offline with nothing loaded; and `failed`, the
/// lists failed to load; `messages`, a session's notices for Messages; `calendar`, the calendar's
/// rows given estimated times and Sub and Dub marks; and `signin` and `expired`, Simkl's device
/// code with most of its time left, or none; `proxy`, Sources with torrents through a saved
/// proxy, and `checking` and `unsaved`, the same with a check through an edited proxy under way,
/// or failed with nothing saved; and `trailer`, 900001 and 900002 with a trailer on record, played
/// by a stand-in page; `held`, AniList synced, Kitsu with three changes it has no match for and
/// Trakt's credential rejected with fourteen behind it, and `stuck`, the same queue as the engine
/// told it before it said held changes and a rejection apart; `cards`, the wide art's every step
/// on Home's Continue cards: 900001's banner, 900005's seen still, 900002 with a cover large
/// enough to crop, 900006's full-size cover, which a 3x phone blurs, and 900004 with no cover at
/// all; `synopsis`, 920001, the first of a franchise whose seasons scroll on a line of their
/// own, and 920021, whose episodes have synopses, given 900006's five-paragraph synopsis and,
/// where 920001's page is here, its seasons, for More and Less beside the episodes. `all`
/// leaves these out too.
public enum Showcase: String, CaseIterable, Sendable {
    case sources, stores, downloads, invite, update, pale, trailer, offline, stranded, failed, messages, calendar,
         signin, expired, proxy, checking, unsaved, picker, held, stuck, cards, synopsis, all

    /// The one the launch arguments name.
    public static func from(arguments: [String]) -> Showcase? {
        guard let index = arguments.firstIndex(of: "-KaeriShowcase"), arguments.indices.contains(index + 1)
        else { return nil }
        return Showcase(rawValue: arguments[index + 1])
    }

    /// The events to apply, and which of the engine's own to set aside so they stay on screen.
    @MainActor func events(
        settings: SettingsView?, entry: (AnilistId) -> Entry? = { _ in nil }, calendar: [Entry] = [],
        anchor: Int64? = nil, now: Date = .now
    ) -> (events: [Event], held: Set<String>) {
        var events: [Event] = []
        var held: Set<String> = []
        let parts: [Showcase] = self == .all ? [.sources, .stores, .downloads, .invite] : [self]
        for part in parts {
            switch part {
            case .sources:
                events += [.providers(Self.providerRows), .torrentProxy(.direct)]
                held.formUnion(["providers", "torrentProxy"])
                if let settings {
                    events.append(.settings(Self.torrentsOn(settings)))
                    held.insert("settings")
                }
                // Providers names each plugin by its store's listing.
                events.append(.stores(Self.storeRows))
                held.insert("stores")
            case .stores:
                events.append(.stores(Self.storeRows))
                held.insert("stores")
            case .downloads:
                events += [.downloads(Self.downloadRows), .seeding(Self.seedRows)]
                held.formUnion(["downloads", "seeding"])
            case .invite:
                events.append(.storePreview(.store(InvitedStore(
                    link: "https://plugins.hotaru.example/join/fixture#key", name: "Hotaru Plugins",
                    url: "https://plugins.hotaru.example", host: "plugins.hotaru.example",
                    fingerprint: "9f3c 1a2b 77de 0c41", alreadyJoined: false, deviceLabel: Self.deviceKind
                ))))
                held.insert("storePreview")
            case .update:
                events.append(.update(.available(release: Self.release, notify: true)))
                held.insert("update")
            case .pale:
                // The banner first, so the page finds it here and never asks the engine for it.
                if let bytes = Self.paleBanner, let title = entry(Self.paleTitle) {
                    events.append(.artworkReady(url: Self.paleBannerUrl, bytes: bytes))
                    events.append(.detail(Self.pale(title)))
                }
            case .synopsis:
                if let long = entry(Self.longSynopsisTitle)?.synopsis {
                    let franchise = entry(Self.synopsisTitles[0])
                    for id in Self.synopsisTitles {
                        guard var title = entry(id) else { continue }
                        title.synopsis = long
                        // The franchise's seasons and Related over the episodes, as on 920001.
                        if let franchise, title.detail?.seasons?.isEmpty ?? true {
                            title.related = franchise.related
                            title.detail = title.detail ?? franchise.detail
                            title.detail?.seasons = franchise.detail?.seasons
                            title.detail?.partial = false
                        }
                        events.append(.detail(title))
                    }
                }
            case .cards:
                // The large cover first, so the card finds it here and never asks the engine.
                if let bytes = Self.largeCover, var crop = entry(Self.cropTitle) {
                    events.append(.artworkReady(url: Self.largeCoverUrl, bytes: bytes))
                    crop.bannerUrl = nil
                    crop.seenStill = nil
                    crop.coverUrl = Self.largeCoverUrl
                    events.append(.detail(crop))
                }
                if var bare = entry(Self.plateTitle) {
                    bare.bannerUrl = nil
                    bare.seenStill = nil
                    bare.coverUrl = nil
                    events.append(.detail(bare))
                }
            case .trailer:
                // 900001 and 900002 with a trailer on record, which the Fixtures app plays as a
                // stand-in page: no video is fetched.
                for id: AnilistId in [900_001, 900_002] {
                    guard var title = entry(id) else { continue }
                    title.trailer = Trailer(host: .youTube, id: "stand-in\(id)")
                    title.trailerUrl = "https://video.example/trailer/\(id)"
                    events.append(.detail(title))
                }
            case .offline:
                events.append(.connectivity(offline: true))
                held.insert("connectivity")
            case .stranded, .failed:
                if self == .stranded { events.append(.connectivity(offline: true)) }
                let reason = self == .stranded ? "no route to host" : "AniList unreachable: error sending request"
                let views: [ContentFor] = [.continue, .seasonal, .calendar]
                    + LibraryModel.order.map { ContentFor.library($0) }
                events += views.map { .content(view: $0, content: .failed(reason)) }
                held.formUnion(["connectivity", "content"])
            case .messages:
                events += Self.sessionNotices.map { .toast(Notice(kind: $0.kind, text: $0.text, hint: nil)) }
            case .calendar:
                let today = Self.later(calendar, anchor: anchor ?? Int64(now.timeIntervalSince1970), now: now)
                events.append(.content(view: .calendar, content: .entries(Self.marked(calendar) + today)))
                held.insert("content")
            case .signin, .expired:
                let left: Int64 = self == .signin ? 899 : -1
                events.append(.deviceCode(DeviceCodePrompt(
                    tracker: "simkl", code: "7KQ4-M2XD", url: "https://simkl.example/pin",
                    expiresAt: Int64(now.timeIntervalSince1970) + left)))
            case .proxy, .checking, .unsaved:
                events += [.providers(Self.providerRows), .torrentProxy(self == .checking ? .checking : .passed)]
                held.formUnion(["providers", "torrentProxy"])
                if let settings {
                    events.append(.settings(Self.throughProxy(Self.torrentsOn(settings))))
                    held.insert("settings")
                }
            case .picker:
                events.append(.sourceOptions(id: Self.pickerTitle, options: Self.pickerOptions))
                held.insert("sourceOptions")
            case .held, .stuck:
                events += Self.trackerQueue(told: self == .held).map { .sync($0) }
                held.insert("sync")
            case .all:
                break
            }
        }
        return (events, held)
    }

    /// Three trackers' queue: Kitsu holding three changes for want of a match, Trakt fourteen
    /// behind a credential it rejected. `told` as the engine says it now: the held three apart
    /// from what is on its way, and the rejection standing; otherwise as it said it before, all
    /// seventeen waiting.
    static func trackerQueue(told: Bool) -> [SyncState] {
        func state(_ tracker: String, user: String? = nil, outbox: UInt32 = 0, deferred: UInt32 = 0,
                   reauth: Bool = false) -> SyncState {
            SyncState(
                tracker: tracker, connected: true, user: user, storage: "OS keychain",
                storageDegraded: false, outbox: outbox, deferred: deferred, needsReauth: reauth,
                last: "pulled 40 titles", pullError: nil
            )
        }
        return [
            state("anilist", user: "Mika"),
            state("kitsu", outbox: told ? 0 : 3, deferred: 3),
            state("trakt", outbox: 14, reauth: told),
        ]
    }

    /// The title the picker's invented options are for.
    static let pickerTitle: AnilistId = 900001

    /// What the source picker lists: two sources that list episodes, one with several releases,
    /// one resting and one switched off.
    static let pickerOptions: [SourceOption] = [
        SourceOption(providerId: "hotaru-open-archive", name: "Hotaru Open Archive", covered: 13, of: 13,
                     pinned: false, note: nil, releases: [], pinnedRelease: nil),
        SourceOption(providerId: "mukashi-archive", name: "Mukashi Archive", covered: 6, of: 13,
                     pinned: false, note: nil, releases: [], pinnedRelease: nil),
        SourceOption(providerId: "torrents", name: "Torrent source", covered: 12, of: 13,
                     pinned: false, note: nil,
                     releases: [
                        SourceCandidate(id: "batch-1080", providerId: "torrents",
                                        title: "Stardust Wayfarer complete batch", quality: 1080, label: "lantern-archive",
                                        size: "14.2 GiB", dualAudio: true, dubbed: false, autoPick: true),
                        SourceCandidate(id: "single-1080", providerId: "torrents",
                                        title: "Stardust Wayfarer 01", quality: 1080, label: "lantern-archive",
                                        size: "1.1 GiB", dualAudio: false, dubbed: false, autoPick: false),
                        SourceCandidate(id: "single-720", providerId: "torrents",
                                        title: "Stardust Wayfarer 01", quality: 720, label: "night-index",
                                        size: "480 MiB", dualAudio: false, dubbed: false, autoPick: false),
                     ],
                     pinnedRelease: nil),
        SourceOption(providerId: "fumi-archive", name: "Fumi Archive", covered: 0, of: 13,
                     pinned: false, note: .resting, releases: [], pinnedRelease: nil),
        SourceOption(providerId: "old-reel", name: "Old Reel", covered: 0, of: 13,
                     pinned: false, note: .off, releases: [], pinnedRelease: nil),
    ]

    /// A session's notices, oldest first: a few passing ones, and two failures, one long.
    static let sessionNotices: [(kind: NoticeKind, text: String)] = [
        (.info, "added to Watching"),
        (.alert, "could not reach the source list: the request to sources.example timed out after 30 s"),
        (.info, "episode 7 downloaded"),
        (.info, "synced with AniList"),
        (.alert, "not saved: the database is locked"),
        (.info, "back to automatic source selection"),
    ]

    /// What the engine offers a store to call this device: its kind.
    @MainActor static var deviceKind: String {
        #if os(macOS)
        "Mac"
        #else
        UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone"
        #endif
    }

    static let providerRows: [ProviderRow] = [
        ProviderRow(id: "hotaru-open-archive", kind: "plugin", state: "ready", latencyMs: 180, lastError: nil,
                    usable: true, heldBack: false, name: "Hotaru Open Archive", version: "2.3.0",
                    hosts: ["open-archive.hotaru.example", "media.open-archive.hotaru.example"],
                    origin: .store(id: "hotaru", name: "Hotaru Plugins"), disabled: false, update: nil),
        ProviderRow(id: "mukashi-archive", kind: "plugin", state: "ready", latencyMs: 320, lastError: nil,
                    usable: true, heldBack: false, name: "Mukashi Archive", version: "1.4.0",
                    hosts: ["mukashi-archive.example"], origin: .store(id: "hotaru", name: "Hotaru Plugins"),
                    disabled: false,
                    update: ProviderUpdate(version: "1.5.0", newHosts: ["media2.mukashi-archive.example"])),
        ProviderRow(id: "machi-library-films", kind: "plugin", state: "down", latencyMs: nil,
                    lastError: "the source did not answer in 15 s.", usable: false, heldBack: false,
                    name: "Machi Library Films", version: "0.3.0", hosts: ["films.machi-library.example"],
                    origin: .byHand, disabled: false, update: nil),
    ]

    /// A release newer than any build, with a file for each app.
    static let release: Release = {
        let file = { (name: String, size: UInt64) in
            ReleaseAsset(
                name: name, url: "https://github.com/bitknox/kaeri/releases/download/v9.9.0/\(name)",
                sha256: String(repeating: "0f", count: 32), size: size)
        }
        return Release(
            version: "9.9.0", publishedAt: 1_792_664_639,
            pageUrl: "https://github.com/bitknox/kaeri/releases/tag/v9.9.0",
            notes: "Smoother calendar\n\nThe calendar scrolls without dropping frames, and the week starts on the day you choose.",
            macos: file("kaeri-9.9.0-macos.dmg", 56_208_258),
            ios: file("kaeri-9.9.0-ios-unsigned.ipa", 59_624_502),
            android: file("kaeri-9.9.0-android-arm64.apk", 81_836_978))
    }()

    static let storeRows: [StoreRow] = [
        StoreRow(id: "hotaru", name: "Hotaru Plugins", url: "https://plugins.hotaru.example", host: "plugins.hotaru.example",
                 fingerprint: "9f3c 1a2b 77de 0c41", member: "Mika", owner: false, state: .ready, checkedAt: nil, plugins: [
                    StorePluginRow(id: "hotaru-open-archive", name: "Hotaru Open Archive", version: "2.3.0",
                                   hosts: ["open-archive.hotaru.example", "media.open-archive.hotaru.example"], status: .installed),
                    StorePluginRow(id: "mukashi-archive", name: "Mukashi Archive", version: "1.5.0",
                                   hosts: ["mukashi-archive.example", "media2.mukashi-archive.example"],
                                   status: .update(from: "1.4.0", newHosts: ["media2.mukashi-archive.example"])),
                    StorePluginRow(id: "kobunko-film-library", name: "Kōbunko Film Library", version: "0.9.1",
                                   hosts: ["films.kobunko.example"], status: .installed),
                    StorePluginRow(id: "atelier-hotaru-shorts", name: "Atelier Hotaru Shorts", version: "1.0.2",
                                   hosts: ["shorts.atelier-hotaru.example"], status: .available),
                 ]),
        StoreRow(id: "mika", name: "Mika's plugins", url: "https://plugins.mika.example", host: "plugins.mika.example",
                 fingerprint: "2b7e 90c4 d1f3 5a68", member: "Mika", owner: true, state: .ready, checkedAt: nil, plugins: [
                    StorePluginRow(id: "machi-library-films", name: "Machi Library Films", version: "0.3.0",
                                   hosts: ["films.machi-library.example"], status: .addedByHand),
                    StorePluginRow(id: "kobunko-film-library", name: "Kōbunko Film Library", version: "0.9.1",
                                   hosts: ["films.kobunko.example"], status: .otherStore("Hotaru Plugins")),
                 ]),
        StoreRow(id: "tsuki", name: "Tsuki Club", url: "https://tsuki-club.example", host: "tsuki-club.example",
                 fingerprint: "e815 3c6a 0b9d 42f7", member: "Mika", owner: false,
                 state: .offline("the store did not answer"), checkedAt: nil, plugins: [
                    StorePluginRow(id: "sora-festival", name: "Sora Animation Festival", version: "1.1.0",
                                   hosts: ["archive.sora-festival.example"], status: .available),
                 ]),
        StoreRow(id: "ame", name: "Ame Plugins", url: "https://plugins.ame.example", host: "plugins.ame.example",
                 fingerprint: "71aa c3e0 58b2 9d14", member: "Mika", owner: false, state: .revoked, checkedAt: nil, plugins: [
                    StorePluginRow(id: "ame-shorts", name: "Ame Shorts", version: "0.2.0",
                                   hosts: ["shorts.ame.example"], status: .available),
                 ]),
    ]

    static let downloadRows: [DownloadRow] = [
        row(1, 900_001, "Hoshikuzu no Tabibito", "8", .done, 1_400_000_000, of: 1_400_000_000, path: "/tmp/kaeri-fixture-8.mkv"),
        row(2, 900_001, "Hoshikuzu no Tabibito", "9", .active, 300_000_000, of: 1_400_000_000),
        row(3, 900_001, "Hoshikuzu no Tabibito", "10", .queued, 0, of: 0),
        row(4, 900_006, "Natsukaze Relay", "9", .active, 0, of: 0),
        row(5, 900_002, "Kumo no Ue no Toshokan", "5", .paused, 210_000_000, of: 480_000_000),
        row(6, 900_002, "Kumo no Ue no Toshokan", "6", .queued, 0, of: 0),
        row(7, 900_005, "Hagane no Niwashi", "1", .done, 460_000_000, of: 460_000_000, path: "/tmp/kaeri-fixture-3.mkv"),
        row(8, 900_005, "Hagane no Niwashi", "4", .failed, 130_000_000, of: 470_000_000,
            error: "the source stopped responding at 130 MB"),
    ]

    static let seedRows: [SeedRow] = [
        SeedRow(name: "Hoshikuzu no Tabibito - 06.mkv", uploadedBytes: 90_000_000, ratio: 0.2, goal: 1, leftSecs: 64_800),
        SeedRow(name: "Hoshikuzu no Tabibito - 05.mkv", uploadedBytes: 360_000_000, ratio: 0.8, goal: 1, leftSecs: 21_600),
    ]

    private static func row(_ id: Int64, _ title: AnilistId, _ name: String, _ episode: String, _ state: DownloadState,
                            _ done: UInt64, of total: UInt64, path: String? = nil, error: String? = nil) -> DownloadRow {
        DownloadRow(id: id, anilistId: title, title: name, episode: episode, state: state,
                    fraction: total > 0 ? Double(done) / Double(total) : 0, downloaded: done, total: total,
                    error: error, path: path)
    }

    /// The calendar's rows with some times the engine's estimate, some episodes out in the dub,
    /// and rows of the sub's and the dub's own times.
    static func marked(_ rows: [Entry]) -> [Entry] {
        rows.enumerated().map { index, row in
            var row = row
            switch index % 5 {
            case 0: row.airingApproximate = true
            case 1: row.airingDubbed = true
            case 2: row.airingTranslation = .sub
            case 3:
                row.airingTranslation = .dub
                row.airingApproximate = true
            default: break
            }
            return row
        }
    }

    /// Two more broadcasts today, at 16:30 and 21:00, so the iPhone's calendar, which opens on
    /// today, has rows: one at an estimated time, one of the dub's own time.
    static func later(_ rows: [Entry], anchor: Int64, now: Date) -> [Entry] {
        let shown = Array(rows.filter { $0.airingAt != nil && $0.airingEpisode != nil }.prefix(2))
        let times = [(16, 30), (21, 0)].map { hour, minute in
            Calendar.current.date(bySettingHour: hour, minute: minute, second: 0, of: now) ?? now
        }
        return shown.enumerated().map { index, row in
            var row = row
            row.airingIn = Int64(times[index].timeIntervalSince1970) - anchor
            row.airingAt = Int64(times[index].timeIntervalSince1970)
            row.airingWatched = false
            row.airingEpisode = (row.airingEpisode ?? 0) + 1
            row.delayedFrom = nil
            row.airingApproximate = index == 0
            row.airingTranslation = index == 0 ? nil : .dub
            row.airingDubbed = false
            return row
        }
    }

    /// The title `pale` restyles: the one the shots open most.
    static let paleTitle: AnilistId = 900_001
    static let paleBannerUrl = "https://img.example/banner/pale.png"

    /// The franchise's first season and a later one whose episodes have synopses, and the title
    /// with the longest synopsis.
    static let synopsisTitles: [AnilistId] = [920_001, 920_021]
    static let longSynopsisTitle: AnilistId = 900_006

    /// `entry` with a made-up title long enough to wrap to two lines at any width, and the
    /// near-white banner.
    static func pale(_ entry: Entry) -> Entry {
        var entry = entry
        entry.title = "Kamifusen Toudai no Bannin to Nanatsu no Kaze no Tegami"
        entry.secondary = "The Paper Balloon Lighthouse Keeper and the Letters of the Seven Winds"
        entry.titleRomaji = entry.title
        entry.titleEnglish = entry.secondary
        entry.titleNative = "紙風船灯台の番人と七つの風の手紙"
        entry.bannerUrl = paleBannerUrl
        return entry
    }

    /// A near-white banner as PNG: white warming to paper, with a few faint pastel shapes, the
    /// lightest art a title can have. Small, so its one decode answers every size asked of it.
    static let paleBanner: Data? = {
        let (width, height) = (960, 360)
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(
                  data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        let paper = [CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1), CGColor(srgbRed: 0.97, green: 0.96, blue: 0.94, alpha: 1)]
        if let wash = CGGradient(colorsSpace: space, colors: paper as CFArray, locations: [0, 1]) {
            context.drawLinearGradient(wash, start: .zero, end: CGPoint(x: width, y: height), options: [])
        }
        let shapes: [(CGRect, CGColor)] = [
            (CGRect(x: 60, y: 200, width: 220, height: 220), CGColor(srgbRed: 0.98, green: 0.90, blue: 0.92, alpha: 1)),
            (CGRect(x: 640, y: 40, width: 260, height: 260), CGColor(srgbRed: 0.90, green: 0.95, blue: 0.99, alpha: 1)),
            (CGRect(x: 380, y: 250, width: 120, height: 120), CGColor(srgbRed: 0.99, green: 0.96, blue: 0.86, alpha: 1)),
        ]
        for (rect, color) in shapes {
            context.setFillColor(color)
            context.fillEllipse(in: rect)
        }
        guard let image = context.makeImage() else { return nil }
        let data = NSMutableData()
        guard let png = CGImageDestinationCreateWithData(data, "public.png" as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(png, image, nil)
        return CGImageDestinationFinalize(png) ? data as Data : nil
    }()

    /// The titles `cards` restyles: one given a cover large enough to crop in a 3x phone's card,
    /// and one with no cover at all.
    static let cropTitle: AnilistId = 900_002
    static let plateTitle: AnilistId = 900_004
    static let largeCoverUrl = "https://img.example/cover/large.png"

    /// A 960 x 1440 cover as PNG, twice AniList's largest: a dusk sky over hills with a tower and a
    /// moon, its focus in the upper third. Drawn here, as no fixture cover is that large.
    static let largeCover: Data? = {
        let (width, height) = (960, 1440)
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(
                  data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        // Core Graphics draws from the bottom left: the sky's top is at `height`.
        let sky = [CGColor(srgbRed: 0.93, green: 0.62, blue: 0.45, alpha: 1), CGColor(srgbRed: 0.24, green: 0.27, blue: 0.52, alpha: 1)]
        if let wash = CGGradient(colorsSpace: space, colors: sky as CFArray, locations: [0, 1]) {
            context.drawLinearGradient(wash, start: CGPoint(x: 0, y: 380), end: CGPoint(x: 0, y: height), options: [])
        }
        context.setFillColor(CGColor(srgbRed: 0.98, green: 0.94, blue: 0.82, alpha: 1))
        context.fillEllipse(in: CGRect(x: 560, y: 1000, width: 200, height: 200))
        context.setFillColor(CGColor(srgbRed: 0.16, green: 0.17, blue: 0.30, alpha: 1))
        context.fill(CGRect(x: 300, y: 380, width: 120, height: 640))
        context.fill(CGRect(x: 270, y: 1000, width: 180, height: 60))
        context.setFillColor(CGColor(srgbRed: 0.99, green: 0.84, blue: 0.48, alpha: 1))
        context.fill(CGRect(x: 335, y: 900, width: 50, height: 70))
        context.setFillColor(CGColor(srgbRed: 0.20, green: 0.33, blue: 0.36, alpha: 1))
        context.fillEllipse(in: CGRect(x: -300, y: -200, width: 1100, height: 700))
        context.setFillColor(CGColor(srgbRed: 0.14, green: 0.25, blue: 0.29, alpha: 1))
        context.fillEllipse(in: CGRect(x: 300, y: -300, width: 1000, height: 640))
        guard let image = context.makeImage() else { return nil }
        let data = NSMutableData()
        guard let png = CGImageDestinationCreateWithData(data, "public.png" as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(png, image, nil)
        return CGImageDestinationFinalize(png) ? data as Data : nil
    }()

    /// The settings with torrents through a saved proxy.
    static func throughProxy(_ view: SettingsView) -> SettingsView {
        var view = view
        view.torrent = TorrentView(proxy: ProxyView(host: "proxy.example", port: 1080, user: "mika"))
        return view
    }

    /// The settings with torrents on and no proxy, as Sources shows them so.
    static func torrentsOn(_ view: SettingsView) -> SettingsView {
        var view = view
        view.rows = view.rows.map { row in
            switch row.key {
            case .torrents: SettingRow(key: .torrents, value: "on", change: .steps(back: true, forward: false))
            default: row
            }
        }
        view.sources.torrent = true
        return view
    }
}

#endif

extension Event {
    /// The kind of event, as a showcase sets the engine's own aside by.
    var showcaseKind: String? {
        switch self {
        case .providers: "providers"
        case .torrentProxy: "torrentProxy"
        case .settings: "settings"
        case .stores: "stores"
        case .downloads: "downloads"
        case .seeding: "seeding"
        case .storePreview: "storePreview"
        case .update: "update"
        case .connectivity: "connectivity"
        case .content: "content"
        case .sourceOptions: "sourceOptions"
        case .sync: "sync"
        case .bookSources(.view): "bookSourcesView"
        default: nil
        }
    }
}
