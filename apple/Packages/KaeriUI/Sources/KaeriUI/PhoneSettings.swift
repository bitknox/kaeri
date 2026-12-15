// Settings on iPhone: a sheet with a stack of its own, opened from the account button on
// Continue, its pages native grouped lists on the engine's own settings.

#if os(iOS)
import KaeriDesign
import KaeriKit
import KaeriStore
import KaeriStrings
import SwiftUI

extension PhoneSettingsPage: Identifiable {
    public var id: Self { self }
}

/// The sheet: Settings' first page, and the page it was opened at pushed over it.
struct PhoneSettingsSheet: View {
    @Environment(\.dismiss) private var dismiss
    let start: PhoneSettingsPage
    @State private var path: [PhoneSettingsPage] = []

    var body: some View {
        NavigationStack(path: $path) {
            PhoneSettingsRoot()
                .navigationDestination(for: PhoneSettingsPage.self) { page in
                    page.view
                }
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button(L.actionDone) { dismiss() }.fontWeight(.semibold).tint(.silk)
                    }
                }
        }
        .onAppear { if start != .root, path.isEmpty { path = [start] } }
        .modifier(DeviceCodePresenter(here: true))
        .modifier(KitsuPresenter(here: true))
        // Pair a TV, from the TVs page.
        .modifier(TVRemoteSheets(place: .settings))
        // What the engine says while Settings is open, a sign-in that failed among it: at the
        // foot of the sheet, clear of its bar.
        .overlay(alignment: .bottom) {
            NoticeCapsule(inSettingsSheet: true).padding(.horizontal, 16).padding(.bottom, 24)
        }
        // Silk for the bar's actions and links; switches set their own amber.
        .tint(.silk)
        .preferredColorScheme(.dark)
    }
}

extension PhoneSettingsPage {
    @MainActor @ViewBuilder
    var view: some View {
        switch self {
        case .root: PhoneSettingsRoot()
        case .general: PhoneGeneralPage()
        case .playback: PhonePlaybackPage()
        case .relays: PhoneRelaysPage()
        case .reading: PhoneReadingPage()
        case .medium: PhoneMediumPage()
        case .downloads: PhoneDownloadsPage()
        case .notifications: PhoneNotificationsPage()
        case .showNotices(let id): PhoneShowNoticesPage(id: id)
        case .sources: PhoneSourcesPage()
        case .accounts: PhoneAccountsPage()
        case .providers: PhoneYourSourcesPage()
        case .stores: PhoneStoresPage()
        case .about: PhoneAboutPage()
        case .acknowledgements: PhoneAcknowledgementsPage()
        case .tvs: PhoneTVsPage()
        case .devices: PhoneDevicesPage()
        case .profiles: PhoneProfilesPage()
        case .hiddenTitles: PhoneHiddenTitlesPage()
        case .store(let id): PhoneStorePage(id: id)
        case .plugin(let id): PhonePluginPage(id: id)
        case .licensed: PhoneLicensedPage()
        case .server(let id): PhoneServerPage(id: id)
        }
    }
}

/// A grouped list on the ground, its rows raised, as every page of the sheet draws it.
struct PhoneList<Content: View>: View {
    @ViewBuilder let content: Content

    @Environment(Navigator.self) private var navigator

    var body: some View {
        ScrollViewReader { proxy in
            List { content }
                .listStyle(.insetGrouped)
                .scrollContentBackground(.hidden)
                .background(.ground)
                .listRowBackground(Palette.raised)
                .environment(\.defaultMinListRowHeight, 48)
                .task {
                    // A launch scroll brings the find row into view, for the Fixtures shots;
                    // `-KaeriScroll 2` the Picture in Picture row, 3 Your name in rooms.
                    guard let scroll = navigator.launchScroll else { return }
                    try? await Task.sleep(for: .milliseconds(800))
                    proxy.scrollTo(scroll == 3 ? "roomName" : scroll == 2 ? "pictureInPictureOnLeave" : "findSkips", anchor: .center)
                }
        }
    }
}

/// A section header as the sheet writes it: small capitals in haze.
struct PhoneSectionHeader: View {
    let text: String

    init(_ text: String) {
        self.text = text
    }

    var body: some View {
        Text(text).textCase(.uppercase)
            .font(.ui(13, weight: .medium))
            .kerning(13 * 0.04)
            .foregroundStyle(.haze)
    }
}

/// A row's title, with a line beneath when it has one.
struct PhoneRowTitle: View {
    let title: String
    var note: String?
    /// A line in silk under the note: a status, such as why a setting is paused.
    var status: String?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.ui(17)).foregroundStyle(.silk)
            if let note {
                Text(note).font(.ui(13)).foregroundStyle(.haze)
            }
            if let status {
                Text(status).font(.ui(13)).foregroundStyle(.silk).padding(.top, 4)
                    .transition(.opacity.animation(.fadeIn))
            }
        }
        .animation(reduceMotion ? nil : .standard, value: status)
    }
}

/// A setting's switch in a list row.
struct PhoneSettingSwitch: View {
    @Environment(AppStore.self) private var store
    let key: SettingKey
    var note: String?
    var status: String?
    /// In place of the setting's own name, where the group's heading already says what it is.
    var title: String?

    var body: some View {
        Toggle(isOn: Binding(get: { store.settings.isOn(key) }, set: { store.setSwitch(key, on: $0) })) {
            PhoneRowTitle(title: title ?? key.title, note: note, status: status)
        }
        .tint(.amber)
        .disabled(store.settings.row(key) == nil)
        .listRowBackground(Palette.raised)
    }
}

/// A setting's menu of the engine's own choices in a list row.
struct PhoneSettingPicker: View {
    @Environment(AppStore.self) private var store
    let key: SettingKey
    var note: String?

    var body: some View {
        let row = store.settings.row(key)
        let current = row?.option
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text(key.title).font(.ui(17)).foregroundStyle(.silk)
                Spacer()
                Menu {
                    Picker(key.title, selection: Binding(
                        get: { current?.value },
                        set: { value in if let value { store.setSetting(key, to: value) } }
                    )) {
                        ForEach(key.options, id: \.value) { option in
                            Text(key.display(option)).tag(Optional(option.value))
                        }
                    }
                    .pickerStyle(.inline)
                } label: {
                    PhoneMenuValue(text: row.map { r in current.map { key.display($0) } ?? key.display(r.value) } ?? "–")
                }
                .disabled(row == nil)
            }
            if let note {
                Text(note).font(.ui(13)).foregroundStyle(.haze)
            }
        }
        .listRowBackground(Palette.raised)
        .accessibilityElement(children: .combine)
    }
}

/// A menu's choice at a row's end: the value and the up-and-down chevrons, in haze.
struct PhoneMenuValue: View {
    let text: String

    var body: some View {
        HStack(spacing: 6) {
            Text(text)
            Image(systemName: "chevron.up.chevron.down").font(.ui(11, weight: .semibold))
        }
        .font(.ui(17))
        .foregroundStyle(.haze)
    }
}

// MARK: - The first page

struct PhoneSettingsRoot: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let anilist = store.accounts.tracker("anilist")
        PhoneList {
            if store.medium.choosable {
                Section {
                    NavigationLink(value: PhoneSettingsPage.medium) {
                        HStack {
                            Text(L.settingsKaeriIsFor).font(.ui(17)).foregroundStyle(.silk)
                            Spacer()
                            Text(ReadWords.answer(store.medium.answer)).font(.ui(17)).foregroundStyle(.haze)
                        }
                    }
                    .listRowBackground(Palette.raised)
                }
            }
            Section {
                NavigationLink(value: PhoneSettingsPage.accounts) {
                    HStack(spacing: 14) {
                        Avatar(name: anilist?.user, size: 48)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(anilist?.connected == true ? (anilist?.user ?? L.settingsSignedIn) : L.accountsStateSignedOut)
                                .font(.ui(17, weight: .semibold))
                                .foregroundStyle(.silk)
                            HStack(spacing: 6) {
                                if let anilist, anilist.connected {
                                    StateDot(state: AccountWords.dot(anilist, store.accounts))
                                    Text(AccountsModel.name("anilist") + " · " + AccountWords.status(anilist, store.accounts))
                                } else {
                                    Text(L.accountsLibraryNeeds(tracker: AccountsModel.name("anilist")))
                                }
                            }
                            .font(.ui(15))
                            .foregroundStyle(.haze)
                        }
                    }
                    .padding(.vertical, 6)
                }
                .listRowBackground(Palette.raised)
            }
            // Private mode sits with the account: it says what is saved and synced.
            Section {
                PhonePrivateSwitch(title: L.privateMode, isOn: store.privateSwitch)
            } footer: {
                Text(L.privateModeDetail + " " + L.privateModeLimits) // i18n-skip: two sentences joined
            }
            Section {
                link(.general, L.settingsGroupGeneral, "gearshape", value: store.titleChoice.label)
                if store.medium.watches {
                    link(.playback, L.settingsGroupPlayback, "play.rectangle", value: playbackValue)
                }
                if store.medium.reads {
                    link(.reading, L.settingsGroupReading, "book", value: ReaderDefaultWords.manga(store)?.label ?? "")
                        // Asked as the root draws, so its value is there before the page is opened.
                        .task { if store.reading.readerDefaults[.manga] == nil { store.reading.loadReaderDefaults() } }
                }
                link(.downloads, L.navDownloads, "arrow.down.to.line", value: Wording.bytes(downloadedBytes))
                link(.notifications, L.settingsGroupNotifications, "bell", value: notificationsOn ? L.valueOn : L.valueOff)
                link(.sources, L.sourcesTitle, "powerplug", value: SourcesRowWords.value(store))
                    // Asked as the root draws, so a reader's count is there before the page is opened.
                    .task { if store.medium.reads, store.bookSources.view == nil { store.bookSources.load() } }
                link(.accounts, L.navAccounts, "person", value: anilist?.connected == true ? AccountsModel.name("anilist") : L.valueNone)
                link(.devices, L.devicesTitle, "laptopcomputer.and.iphone", value: SyncWords.rowValue(store.sync, tvs: store.tv.paired.count))
                link(.profiles, L.profilesTitle, "person.2", value: store.sync.profiles.isEmpty ? L.profilesOnlyYou : store.sync.profiles.count.formatted(.number.locale(AirTime.locale)))
            }
            Section {
                link(.about, L.aboutTitle, "info.circle", value: AppVersion.short)
                Link(destination: AppVersion.privacy) {
                    HStack {
                        Label(L.settingsPrivacy, systemImage: "hand.raised").font(.ui(17)).foregroundStyle(.silk)
                        Spacer()
                        Image(systemName: "arrow.up.forward").font(.ui(15)).foregroundStyle(.haze)
                    }
                }
                .listRowBackground(Palette.raised)
            }
        }
        .navigationTitle(L.settingsTitle)
        .navigationBarTitleDisplayMode(.large)
        .task {
            store.loadDownloads()
            if store.medium.reads { store.reading.loadReaderDefaults() }
            store.loadBookDownloadsIfReading()
        }
    }

    /// Episodes and chapters together, as the Downloads page holds both.
    private var downloadedBytes: UInt64 {
        store.downloads.bytesOnDisk + (store.medium.reads ? store.reading.downloads?.meter.used ?? 0 : 0)
    }

    private var notificationsOn: Bool {
        (store.medium.watches && store.settings.isOn(.episodeNotifications))
            || (store.medium.reads && store.settings.isOn(.chapterNotifications))
    }

    private var playbackValue: String {
        let translation = store.settings.row(.translation).map { SettingKey.translation.display($0.value) } ?? ""
        let quality = store.settings.value(.quality) ?? ""
        return [translation, quality].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    private func link(_ page: PhoneSettingsPage, _ title: String, _ symbol: String, value: String) -> some View {
        NavigationLink(value: page) {
            // At the accessibility sizes the value goes under the title, as the system's own
            // rows put it. The title drops its symbol and keeps to one line, shrinking a little
            // rather than breaking a word.
            if typeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 2) {
                    Label(title, systemImage: symbol)
                        .labelStyle(.titleOnly)
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                        .foregroundStyle(.silk)
                    Text(value).foregroundStyle(.haze)
                }
                .font(.ui(17))
                .padding(.vertical, 4)
            } else {
                HStack {
                    Label(title, systemImage: symbol)
                        .font(.ui(17))
                        .foregroundStyle(.silk)
                    Spacer()
                    Text(value).font(.ui(17)).foregroundStyle(.haze)
                }
            }
        }
        .listRowBackground(Palette.raised)
    }
}

/// An account's initial in a circle.
struct Avatar: View {
    let name: String?
    let size: CGFloat

    var body: some View {
        Text(name.flatMap(\.first).map { String($0).uppercased() } ?? "A")
            .font(.system(size: size * 0.44, weight: .semibold))
            .foregroundStyle(.silk)
            .frame(width: size, height: size)
            .background(.raisedSelected, in: .circle)
            .accessibilityHidden(true)
    }
}

// MARK: - General

/// How titles read and which are listed.
struct PhoneGeneralPage: View {
    var body: some View {
        PhoneList {
            Section {
                PhoneTitleLanguageRow()
                PhoneSettingPicker(key: .trailers, note: L.settingsTrailersNoteApple)
                PhoneSettingSwitch(key: .adultTitles, note: L.settingsAdultDetail(tracker: AccountsModel.name("anilist")))
                NavigationLink(value: PhoneSettingsPage.hiddenTitles) {
                    PhoneRowTitle(title: L.settingsHiddenTitles)
                }
            } header: {
                PhoneSectionHeader(L.settingsGroupTitles)
            }
            Section {
                PhoneAppLanguageRow()
            } header: {
                PhoneSectionHeader(L.settingsLanguage)
            }
        }
        .navigationTitle(L.settingsGroupGeneral)
        .navigationBarTitleDisplayMode(.inline)
    }
}

// MARK: - Playback

struct PhonePlaybackPage: View {
    @Environment(AppStore.self) private var store
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var confirmClearSkips = false

    var body: some View {
        let overridden = store.settings.overriddenNote
        PhoneList {
            Section {
                PhoneSettingPicker(key: .translation, note: overridden(.translation))
                PhoneSubtitlesPicker()
                PhoneSettingPicker(key: .quality, note: overridden(.quality))
            } header: {
                PhoneSectionHeader(L.settingsLanguage)
            } footer: {
                Text(L.settingsAudioDetail)
            }
            PhoneSubtitleSections()
            Section {
                PhoneSettingSwitch(key: .autoNext)
                PhoneSettingPicker(key: .upNextCountdown)
                    .disabled(!store.settings.isOn(.autoNext))
                    .opacity(store.settings.isOn(.autoNext) ? 1 : 0.45)
                PhonePreloadRow()
                PhoneSettingSwitch(key: .skipOpening, note: overridden(.skipOpening))
                PhoneSettingSwitch(key: .skipRecap)
                PhoneSettingSwitch(key: .skipFiller, note: overridden(.skipFiller))
                PhoneSettingSwitch(key: .markChapters)
                PhoneSettingSwitch(key: .skipButton, note: L.settingsSkipButtonDetail)
                PhoneSettingSwitch(key: .findSkipTimes, note: L.settingsFindSkipsDetail, status: store.settings.skipFindPausedWords)
                    .id("findSkips")
                PhoneSettingSwitch(key: .askWasOpening, note: L.settingsAskWasOpeningDetail)
                PhoneSettingSwitch(key: .shareSkipTimes, note: L.settingsShareSkipsDetail)
                Button(L.settingsClearSkips) { confirmClearSkips = true }
                    .tint(.silk)
                    .confirmationDialog(L.settingsClearSkipsConfirm, isPresented: $confirmClearSkips) {
                        Button(L.playerSkipClear, role: .destructive) { _ = store.send(.clearSkipMarks) }
                        Button(L.actionCancel, role: .cancel) {}
                    }
                    .listRowBackground(Palette.raised)
                PhoneSettingPicker(key: .commitThreshold)
                PhoneSettingSwitch(key: .spoilerProtection, note: L.showSettingsSpoilerDetail)
            } header: {
                PhoneSectionHeader(L.settingsGroupEpisodes)
            }
            Section {
                PhoneSettingPicker(key: .upscaling, note: upscalingNote)
                PhoneSettingSwitch(key: .nightMode, note: L.playerNightModeDetail)
                // iOS's own Start PiP Automatically wins over this switch, so the footnote
                // names it, and VoiceOver reads it after the value.
                PhoneSettingSwitch(key: .pictureInPictureOnLeave)
                    .accessibilityHint(L.settingsPictureInPictureOnLeaveIos)
                    .id("pictureInPictureOnLeave")
            } header: {
                PhoneSectionHeader(L.playerPictureAndSound)
            } footer: {
                Text(L.settingsPictureInPictureOnLeaveIos)
            }
            // Your name in rooms: its own section, the privacy line as its footer, and what empty
            // means after it while no name is set. The field is the row's one stop: it says the
            // title, and both lines in its hint. At accessibility sizes it goes under its title,
            // full width (the room name board).
            Section {
                let stacked = typeSize.isAccessibilitySize
                let layout = stacked ? AnyLayout(VStackLayout(alignment: .leading, spacing: 4))
                    : AnyLayout(HStackLayout(spacing: 16))
                layout {
                    Text(RoomCopy.nameTitle)
                        .layoutPriority(1)
                        .fixedSize(horizontal: false, vertical: stacked)
                        .accessibilityHidden(true)
                    RoomNameSettingField(phone: true, leading: stacked)
                }
                .listRowBackground(Palette.raised)
                .id("roomName")
            } header: {
                PhoneSectionHeader(L.roomSettingsGroup)
            } footer: {
                let named = !(store.room.name?.chosen ?? "").isEmpty
                Text(named ? RoomCopy.nameLine : RoomCopy.nameLine + " " + RoomCopy.nameEmpty(store.room.deviceWord))
                    .accessibilityHidden(true)
            }
            Section {
                Toggle(isOn: Binding(
                    get: { store.room.hidesChat }, set: { store.room.hidesChat = $0 })
                ) {
                    PhoneRowTitle(title: L.roomSettingsHideChat, note: L.roomSettingsHideChatLine)
                }
                .tint(.amber)
                .listRowBackground(Palette.raised)
                NavigationLink(value: PhoneSettingsPage.relays) {
                    PhoneRowTitle(
                        title: L.roomRelays,
                        note: store.room.relaySettings.map { _ in L.roomSettingsRelaysCount(count: store.room.newRoomRelays.count) })
                }
                .listRowBackground(Palette.raised)
                .task { if store.room.relaySettings == nil { store.room.loadRelays() } }
            } footer: {
                Text(L.roomSettingsGroupLine)
            }
        }
        .animation(reduceMotion ? nil : .standard, value: store.settings.skipFindPausedWords)
        .navigationTitle(L.settingsGroupPlayback)
        .navigationBarTitleDisplayMode(.inline)
    }

    private var upscalingNote: String {
        switch store.settings.row(.upscaling)?.option?.label {
        case "off": L.settingsUpscalingNoteNone
        case "sharp · Anime4K": L.settingsUpscalingNoteSharp
        default: L.settingsUpscalingNoteNatural
        }
    }
}

/// The subtitle language, by name.
struct PhoneSubtitlesPicker: View {
    @Environment(AppStore.self) private var store

    var body: some View {
        let code = store.settings.row(.subtitles)?.typedText ?? ""
        HStack {
            Text(L.playerSubtitles).font(.ui(17)).foregroundStyle(.silk)
            Spacer()
            Menu {
                Picker(L.playerSubtitles, selection: Binding(get: { code }, set: { store.setSetting(.subtitles, to: .str($0)) })) {
                    ForEach(SubtitlesMenu.languages, id: \.self) { Text(SubtitlesMenu.name($0)).tag($0) }
                    if !code.isEmpty, !SubtitlesMenu.languages.contains(code) {
                        Text(SubtitlesMenu.name(code)).tag(code)
                    }
                }
                .pickerStyle(.inline)
            } label: {
                PhoneMenuValue(text: code.isEmpty ? "–" : SubtitlesMenu.name(code))
            }
        }
        .listRowBackground(Palette.raised)
    }
}

// MARK: - Downloads

struct PhoneDownloadsPage: View {
    @Environment(AppStore.self) private var store
    @Environment(Navigator.self) private var navigator
    @State private var confirmDelete = false
    @Namespace private var rotor

    var body: some View {
        let watched = WatchedDownloads(store)
        let books = store.medium.reads ? (store.reading.downloads?.series ?? []) : []
        let showsEmpty = !store.medium.watches || (store.downloads.loaded && store.downloads.groups.isEmpty)
        let booksEmpty = !store.medium.reads || (store.reading.downloads != nil && books.isEmpty)
        PhoneList {
            if showsEmpty, booksEmpty {
                NoDownloads()
                    .frame(minHeight: 280)
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets())
            }
            if !store.reading.sending.sends.isEmpty {
                Section {
                    SendStatusRows(work: nil)
                        .listRowInsets(EdgeInsets())
                        .listRowBackground(Color.clear)
                }
            }
            if !books.isEmpty {
                Section {
                    ForEach(books) { series in
                        BookDownloadSeriesRow(series: series)
                            .listRowBackground(Palette.raised)
                    }
                } header: {
                    PhoneSectionHeader(L.settingsGroupReading)
                } footer: {
                    if let total = ReadDownloadsWords.total(store) {
                        Text(total).monospacedDigit()
                    }
                }
            }
            // Reading's settings follow its downloads, under the one Reading heading.
            if store.medium.reads {
                PhoneReadingDownloadsSection(headed: books.isEmpty)
            }
            ForEach(store.medium.watches ? store.downloads.groups : []) { group in
                Section {
                    ForEach(group.rows, id: \.id) { row in
                        PhoneDownloadRow(row: row)
                            .accessibilityRotorEntry(id: row.id, in: rotor)
                    }
                } header: {
                    PhoneSectionHeader(store.titles[group.id]?.showTitle ?? group.title)
                }
            }
            if !store.downloads.seeding.isEmpty {
                Section {
                    ForEach(Array(store.downloads.seeding.enumerated()), id: \.offset) { _, row in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(row.name).font(.ui(17)).foregroundStyle(.silk).lineLimit(2)
                            Text(SeedingList.line(row)).font(.ui(13)).foregroundStyle(.haze).monospacedDigit()
                        }
                        .accessibilityElement(children: .combine)
                        .listRowBackground(Palette.raised)
                    }
                } header: {
                    PhoneSectionHeader(L.downloadsSeedingAfterWatching)
                }
            }
            if store.medium.watches {
                Section {
                    PhoneSettingPicker(key: .downloadQuality, note: L.settingsQualityDetail)
                    PhoneSettingPicker(key: .keepNextEpisodes, note: L.settingsKeepNextDetail)
                    PhoneSettingSwitch(key: .downloadsOnCellular)
                    PhoneSettingSwitch(key: .mergeSubtitles, note: L.settingsMergeSubtitlesDetail)
                    PhoneSettingSwitch(key: .keepSeeding, note: L.settingsKeepSeedingDetail)
                } header: {
                    PhoneSectionHeader(store.medium.both ? L.settingsGroupShows : L.settingsGroupFiles)
                }
                Section {
                    Button(L.downloadsClearFinished) { store.clearCompletedDownloads() }
                        .disabled(!store.downloads.groups.contains { $0.rows.contains { $0.state == .done } })
                        .listRowBackground(Palette.raised)
                    Button(L.downloadsDeleteWatched, role: .destructive) { confirmDelete = true }
                        .disabled(watched.rows.isEmpty)
                        .listRowBackground(Palette.raised)
                } footer: {
                    Text(FreeSpace.bytes.map { L.settingsStorageUsedFree(size: Wording.bytes(store.downloads.bytesOnDisk), free: Wording.bytes($0)) }
                         ?? L.settingsStorageUsed(size: Wording.bytes(store.downloads.bytesOnDisk)))
                }
            }
        }
        .inProgressRotor(store.downloads.groups, titles: store.titles, in: rotor)
        .pullToRefresh(store, .downloads)
        .navigationTitle(L.navDownloads)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button(L.openedOpen, systemImage: "plus") { navigator.openLinkShown = true }
            }
        }
        .confirmationDialog(L.settingsDeleteWatchedTitle(count: watched.rows.count), isPresented: $confirmDelete) {
            Button(L.actionDelete, role: .destructive) { for row in watched.rows { store.deleteDownload(row.id) } }
        }
        .task(id: store.medium.answer) {
            store.loadDownloads()
            if store.medium.reads { store.reading.loadDownloads() }
        }
    }
}

/// One download in the iPhone's list: the episode, where it stands, and its actions on swipe.
struct PhoneDownloadRow: View {
    @Environment(AppStore.self) private var store
    let row: DownloadRow
    /// Whether Delete is asking first.
    @State private var deleting = false

    var body: some View {
        tappable
            .accessibilityElement(children: .combine)
            .listRowBackground(Palette.raised)
            .modifier(PhoneDownloadRowActions(row: row, deleting: $deleting))
    }

    /// A finished download plays on a tap, as the Mac's and Android's rows do; the others keep
    /// their actions on swipe.
    @ViewBuilder
    private var tappable: some View {
        if row.state == .done {
            Button { store.playDownload(row) } label: {
                content.contentShape(.rect)
            }
            .buttonStyle(.plain)
        } else {
            content
        }
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(L.downloadsEpisodeName(episode: Int(episode: row.episode))).font(.ui(17)).foregroundStyle(.silk)
                Spacer()
                if row.total > 0 {
                    Text(Wording.bytes(row.total)).font(.ui(15)).foregroundStyle(.haze).monospacedDigit()
                }
            }
            if row.state == .failed {
                FailedLine(status, size: 11)
                if let reason = row.error, !reason.isEmpty {
                    Text(reason).font(.ui(13)).foregroundStyle(.haze).lineLimit(3)
                }
            } else {
                Text(status).font(.ui(13)).foregroundStyle(.haze)
            }
            if row.state == .active || row.state == .paused, row.total > 0 {
                Capsule().fill(.edge)
                    .overlay(alignment: .leading) {
                        GeometryReader { proxy in
                            Capsule().fill(row.state == .active ? .water : .haze)
                                .frame(width: proxy.size.width * min(max(row.fraction, 0), 1))
                        }
                    }
                    .frame(height: 3)
            }
        }
        .padding(.vertical, 4)
    }

    private var status: String {
        PhoneDownloadRow.status(row, store: store)
    }
}

/// A download row's swipes and its Delete question.
private struct PhoneDownloadRowActions: ViewModifier {
    @Environment(AppStore.self) private var store
    let row: DownloadRow
    @Binding var deleting: Bool

    func body(content: Content) -> some View {
        content
        // No full swipe: a file goes only by a tap on Delete, and Delete asks first.
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            switch row.state {
            case .done:
                Button(L.actionDelete, role: .destructive) { deleting = true }
            default:
                Button(L.actionCancel, role: .destructive) { store.cancelDownload(row.id) }
            }
        }
        // Untinted: the screen's one amber is not spent on a swipe.
        .swipeActions(edge: .leading) {
            switch row.state {
            case .done: Button(L.actionPlay) { store.playDownload(row) }
            case .active: Button(L.actionPause) { store.toggleDownload(row.id) }
            case .queued:
                Button(L.downloadsStartNow) { store.startDownloadNow(row.id) }
                Button(L.actionPause) { store.toggleDownload(row.id) }
            case .paused: Button(L.settingsSwipeResume) { store.toggleDownload(row.id) }
            case .failed: Button(L.settingsSwipeRetry) { store.retryDownload(row) }
            }
        }
        .confirmationDialog(L.downloadsDeleteTitle(name: L.downloadsEpisodeName(episode: Int(episode: row.episode))), isPresented: $deleting, titleVisibility: .visible) {
            Button(L.downloadsDeleteOneTitle, role: .destructive) { store.deleteDownload(row.id) }
            Button(L.actionCancel, role: .cancel) {}
        } message: {
            Text(L.downloadsDeleteOneDetail)
        }
    }
}

extension PhoneDownloadRow {
    @MainActor
    static func status(_ row: DownloadRow, store: AppStore) -> String {
        switch row.state {
        case .done: L.downloadsCaptionDone
        case .active where row.total == 0: L.downloadsCaptionMetadata
        case .active:
            ([L.downloadsOfTotal(done: Wording.bytes(row.downloaded), total: Wording.bytes(row.total))]
                + (store.downloads.secondsLeft(row).map { [L.downloadsTimeLeftApple(left: Wording.countdown($0))] } ?? []))
                .joined(separator: " · ")
        case .paused: L.downloadsCaptionPaused(percent: row.fraction.formatted(.percent.precision(.fractionLength(0)).locale(AirTime.locale)))
        case .queued: L.downloadsCaptionQueuedSlot
        case .failed: L.downloadsCaptionFailed
        }
    }
}

// MARK: - Sources

struct PhoneSourcesPage: View {
    @Environment(AppStore.self) private var store
    @Environment(Navigator.self) private var navigator
    @State private var routing = false
    @State private var editingProxy = false
    @State private var reading = false

    /// What Kaeri is for decides, as SourcesScreen does on iPad and Mac: the shows' sources and
    /// torrents, the book sources, or both under a picker.
    var body: some View {
        Group {
            switch store.medium.answer {
            case .watch: shows
            case .read: PhoneBookSources()
            case .both:
                VStack(spacing: 0) {
                    SourcesScopePicker(reading: $reading).padding(.horizontal, 16).padding(.vertical, 8)
                    if reading { PhoneBookSources() } else { shows }
                }
                .background(.ground)
            }
        }
        .navigationTitle(store.medium.answer == .read ? L.sourcesYour : L.sourcesTitle)
        .navigationBarTitleDisplayMode(store.medium.answer == .read ? .large : .inline)
    }

    @ViewBuilder private var shows: some View {
        let on = store.settings.isOn(.torrents)
        let proxy = store.settings.torrent?.proxy
        PhoneList {
            Section {
                NavigationLink(value: PhoneSettingsPage.providers) {
                    valueRow(L.sourcesSourceOrderRow, L.settingsSourceCount(count: store.providers.rows.count))
                }
                .listRowBackground(Palette.raised)
                NavigationLink(value: PhoneSettingsPage.stores) {
                    valueRow(L.navPluginStores, storesValue)
                }
                .listRowBackground(Palette.raised)
            }
            Section {
                Toggle(isOn: Binding(
                    get: { on },
                    set: { store.setSwitch(.torrents, on: $0) }
                )) {
                    PhoneRowTitle(title: SettingKey.torrents.title)
                }
                .tint(.amber)
                .listRowBackground(Palette.raised)
                if on {
                    PhoneSettingSwitch(key: .torrentsOnCellular)
                }
                Toggle(isOn: Binding(
                    get: { proxy != nil },
                    set: { wanted in if wanted { routing = true } else { store.setTorrentProxy(nil) } }
                )) {
                    PhoneRowTitle(title: L.torrentsProxyRoute, note: L.torrentsProxyRouteDetail)
                }
                .tint(.amber)
                .listRowBackground(Palette.raised)
                if let proxy {
                    Button { editingProxy = true } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(L.settingsEditProxy).font(.ui(17)).foregroundStyle(.silk)
                            Text(ProxyWords.proxyLine(proxy)).font(.ui(13)).foregroundStyle(.haze)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(.rect)
                    }
                    .listRowBackground(Palette.raised)
                    .onLaunchSheet("proxy", navigator) { editingProxy = true }
                    if let status = store.providers.proxyStatus, status != .direct {
                        PhoneProxyCheckRow()
                    }
                    PhoneSettingSwitch(key: .udpTrackersWithProxy, note: L.torrentsProxyUdpTrackersDetail)
                }
            } header: {
                PhoneSectionHeader(L.torrentsTitle)
            } footer: {
                Text(ProxyWords.summary(on: on, proxy: proxy))
            }
            if on {
                Section {
                    PhoneSettingPicker(key: .seedRatio, note: L.settingsSeedRatioDetail)
                    PhoneSettingPicker(key: .seedHours)
                    PhoneSettingPicker(key: .uploadLimit)
                    PhoneSettingSwitch(key: .torrentsWhileCasting, note: CastWords.torrentsNote)
                } header: {
                    PhoneSectionHeader(L.downloadsSeedingTitle)
                }
            }
        }
        .sheet(isPresented: $routing) { PhoneProxySheet() }
        .sheet(isPresented: $editingProxy) { PhoneProxySheet(mode: .edit) }
        .onLaunchSheet("torrent", navigator) { routing = true }
        .task {
            store.checkProviders()
            if !store.stores.loaded { store.loadStores() }
        }
    }

    private var storesValue: String {
        let count = store.stores.stores.count
        let updates = store.stores.updates
        return updates > 0 ? L.settingsStoresValueUpdates(count: count, updates: L.storesUpdatesAvailable(count: updates)) : count.formatted(.number.locale(AirTime.locale))
    }

    private func valueRow(_ title: String, _ value: String) -> some View {
        HStack {
            Text(title).font(.ui(17)).foregroundStyle(.silk)
            Spacer()
            Text(value).font(.ui(17)).foregroundStyle(.haze)
        }
    }
}

/// The saved proxy's check, in a list row.
struct PhoneProxyCheckRow: View {
    @Environment(AppStore.self) private var store

    var body: some View {
        let (note, status, color) = ProxyWords.words(store.providers.proxyStatus)
        VStack(alignment: .leading, spacing: 6) {
            VStack(alignment: .leading, spacing: 2) {
                HStack {
                    Text(L.torrentsLastCheck).font(.ui(17)).foregroundStyle(.silk)
                    Spacer()
                    HStack(spacing: 6) {
                        Circle().fill(color).frame(width: 8, height: 8)
                        Text(status).font(.ui(17)).foregroundStyle(.haze)
                    }
                }
                if let note { Text(note).font(.ui(13)).foregroundStyle(.haze) }
            }
            .accessibilityElement(children: .combine)
            Button(L.torrentsCheckNow) { store.checkProxy() }
                .font(.ui(15, weight: .semibold))
                .buttonStyle(.borderless)
                .foregroundStyle(.silk)
                .disabled(store.providers.proxyStatus == .checking)
        }
        .listRowBackground(Palette.raised)
    }
}

// MARK: - Accounts

struct PhoneAccountsPage: View {
    @Environment(AppStore.self) private var store
    @Environment(Navigator.self) private var navigator
    @State private var kitsu = false
    @State private var mangaUpdates = false
    @State private var conflicts = false

    var body: some View {
        let anilist = store.accounts.tracker("anilist")
        PhoneList {
            Section {
                if let anilist, anilist.connected {
                    HStack(spacing: 14) {
                        Avatar(name: anilist.user, size: 40)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(anilist.user ?? L.settingsSignedIn).font(.ui(17, weight: .semibold)).foregroundStyle(.silk)
                            HStack(spacing: 6) {
                                StateDot(state: AccountWords.dot(anilist, store.accounts))
                                Text(AccountWords.status(anilist, store.accounts))
                            }
                            .font(.ui(15))
                            .foregroundStyle(.haze)
                        }
                    }
                    .padding(.vertical, 4)
                    .listRowBackground(Palette.raised)
                    Button(L.accountsSyncNow) { store.syncNow() }
                        .fontWeight(.semibold)
                        .foregroundStyle(.silk)
                        .disabled(store.accounts.isWorking("sync"))
                        .listRowBackground(Palette.raised)
                    if !store.accounts.conflicts.isEmpty {
                        Button(L.settingsReviewDifferences(count: store.accounts.conflicts.count)) { conflicts = true }
                            .foregroundStyle(.silk)
                            .listRowBackground(Palette.raised)
                    }
                    Button(L.actionSignOut) { store.disconnect("anilist") }
                        .fontWeight(.semibold)
                        .foregroundStyle(.silk)
                        .listRowBackground(Palette.raised)
                } else {
                    HStack {
                        PhoneRowTitle(title: AccountsModel.name("anilist"), note: AccountWords.bringsLists(store.medium.answer))
                        Spacer()
                        Button(L.actionSignIn) { store.connect("anilist") }
                            .buttonStyle(SecondaryCapsuleStyle(height: 30, raisedSurface: true, fontSize: 15))
                            .disabled(store.accounts.isWorking("anilist"))
                    }
                    .listRowBackground(Palette.raised)
                }
            } header: {
                PhoneSectionHeader(AccountsModel.name("anilist"))
            } footer: {
                Text(L.accountsLibraryFrom(tracker: AccountsModel.name("anilist")))
            }
            // The people followed on AniList, on this device: only while signed in.
            if anilist?.connected == true {
                Section {
                    PhoneSettingSwitch(key: .showFollowing)
                } footer: {
                    Text(L.settingsAnilistFollowingFooter)
                }
            }
            Section {
                PhoneSettingSwitch(key: .episodeDiscussions, note: L.settingsAppleDiscussionsNote)
                if store.discussionsOn {
                    PhoneSettingSwitch(key: .commentImages, note: L.settingsAppleCommentImagesNote)
                }
            } header: {
                PhoneSectionHeader(L.discussionSettingsGroup)
            }
            Section {
                ForEach(AccountWords.others(store.medium.answer), id: \.self) { tracker in
                    PhoneTrackerRow(tracker: tracker, kitsu: $kitsu, mangaUpdates: $mangaUpdates)
                }
            } header: {
                PhoneSectionHeader(L.accountsOtherTrackers)
            } footer: {
                Text(AccountWords.footnote(store))
            }
            if store.medium.reads {
                Section {
                    PhoneSettingPicker(key: .sendProgressAfter)
                    PhoneSettingPicker(key: .whenTrackersDisagree, note: L.settingsDisagreeNote)
                } header: {
                    PhoneSectionHeader(L.settingsProgressGroup)
                }
            }
        }
        .navigationTitle(L.navAccounts)
        .navigationBarTitleDisplayMode(.inline)
        .sheet(isPresented: $kitsu) { KitsuSheet().presentationDetents([.medium]) }
        .sheet(isPresented: $mangaUpdates) { KitsuSheet(tracker: "mangaupdates").presentationDetents([.medium]) }
        .onLaunchSheet("kitsu", navigator) { kitsu = true }
        .sheet(isPresented: $conflicts) { ConflictsSheet() }
    }
}

struct PhoneTrackerRow: View {
    @Environment(AppStore.self) private var store
    let tracker: String
    @Binding var kitsu: Bool
    @Binding var mangaUpdates: Bool

    var body: some View {
        let state = store.accounts.tracker(tracker)
        HStack {
            PhoneRowTitle(title: AccountsModel.name(tracker),
                          note: state?.connected == true ? AccountWords.status(state!, store.accounts)
                              : store.medium.both ? AccountWords.serves(tracker) : AccountWords.keeps(tracker))
            Spacer()
            Group {
                if state?.connected == true {
                    Button(L.actionSignOut) { store.disconnect(tracker) }
                } else {
                    switch tracker {
                    case "kitsu": Button(L.actionSignIn) { kitsu = true }
                    case "mangaupdates": Button(L.actionSignIn) { mangaUpdates = true }
                    default:
                        // MyAnimeList through the system's sign-in sheet, Simkl and Trakt with a
                        // code to type on another device.
                        Button(L.actionSignIn) { store.connect(tracker) }.disabled(store.accounts.isWorking(tracker))
                    }
                }
            }
            .buttonStyle(SecondaryCapsuleStyle(height: 30, raisedSurface: true, fontSize: 15))
        }
        .listRowBackground(Palette.raised)
    }
}
#endif
