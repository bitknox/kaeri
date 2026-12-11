// Settings, Devices on the Mac and iPad: this device's name, the devices in the group, the cloud
// folder, the recovery key and Turn off sync, in the pane's cards; before sync is on, the two ways
// in. The iPhone has its own page (PhoneDevices).

import KaeriDesign
import KaeriKit
import KaeriStore
import KaeriStrings
import SwiftUI

/// The name a new device takes: the system's where it says one, else the model.
@MainActor
enum DeviceNaming {
    static var system: String {
        #if os(macOS)
        Host.current().localizedName ?? "Mac" // i18n-skip
        #else
        UIDevice.current.name
        #endif
    }
}

struct DevicesPane: View {
    @Environment(AppStore.self) private var store
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let sync = store.sync
        SettingsGroup(title: L.devicesThisDevice) {
            // The field speaks as Name for itself: a combined row left it only its value.
            SettingsRow(title: L.devicesName, contains: true) { DeviceNameField() }
        }
        if sync.inUse {
            // A group started over elsewhere: the cloud row crossfades (CloudRow) and the
            // Recovery key row closes its height on standard. Reduce Motion keeps the crossfade
            // and drops the height move.
            Group {
                YourDevicesGroup()
                SyncNotesGroup()
                CloudFolderGroup()
                RecoveryKeyGroup()
                TurnOffGroup()
                TVsGroup()
            }
            .animation(reduceMotion ? nil : .standard, value: SyncWords.replaced(sync))
        } else {
            SyncStartGroup()
            TVsGroup(title: L.tvPairedTvs, footnoteOverride: L.devicesPairedTvsFoot)
        }
        Color.clear.frame(height: 0)
            .modifier(SyncPresenter())
    }
}

/// Before sync is on: the two ways in, each with its own buttons. Either one turns sync on.
struct SyncStartGroup: View {
    @Environment(AppStore.self) private var store

    var body: some View {
        let sync = store.sync
        SettingsGroup(title: L.syncGroup, footnote: L.syncStartFoot) {
            SettingsRow(title: L.syncRoadNearby, note: L.syncRoadNearbyLine) {
                HStack(spacing: 8) {
                    Button(L.pairShowCode) { sync.sheet = .pairShow }
                    Button(L.pairEnterCode) { sync.sheet = .pairEnter }
                }
                .buttonStyle(SecondaryCapsuleStyle(raisedSurface: true))
                .fixedSize()
            }
            SettingsRow(title: L.syncRoadCloud, note: L.syncRoadCloudLine) {
                Button(L.cloudAdd) { sync.addCloudFolder() }
                    .buttonStyle(SecondaryCapsuleStyle(raisedSurface: true))
                    .fixedSize()
            }
        }
    }
}

/// This device's name: edited in place, and kept on Return or when the field loses focus.
struct DeviceNameField: View {
    @Environment(AppStore.self) private var store
    @State private var draft = ""
    @FocusState private var focused: Bool

    private var current: String {
        let sync = store.sync
        return sync.status.deviceName ?? (sync.deviceName.isEmpty ? DeviceNaming.system : sync.deviceName)
    }

    var body: some View {
        TextField("", text: $draft)
            .textFieldStyle(.plain)
            .font(.plat(mac: 13, touch: 15))
            .multilineTextAlignment(.leading)
            .padding(.horizontal, 10)
            .frame(width: 210, height: 28)
            .background(.ground, in: .rect(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(focused ? Palette.amber : Palette.glassRule, lineWidth: 1))
            .focused($focused)
            .onAppear { draft = current }
            #if os(macOS)
            // The pane opens with nothing focused: the first responder the window picks is let go.
            .task {
                try? await Task.sleep(for: .milliseconds(80))
                if focused { focused = false }
            }
            #endif
            .onChange(of: current) { draft = current }
            .onSubmit(commit)
            .onChange(of: focused) { if !focused { commit() } }
            .accessibilityLabel(L.devicesName)
    }

    private func commit() {
        let trimmed = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { draft = current } else if trimmed != current { store.sync.rename(trimmed) }
    }
}

extension AppStore {
    /// The Remote switch of this device and `device`: on when the TV is paired as a remote here and
    /// its switch is on. Turning it on with no pairing goes through the usual one, with a code.
    func remoteBinding(_ device: SyncDeviceView) -> Binding<Bool> {
        let paired = sync.stagedRemoteKeys.map { keys in device.remoteKey.map(keys.contains) ?? false }
            ?? tv.paired.contains { $0.fingerprint == device.remoteKey }
        return Binding(
            get: { paired && !device.remoteOff },
            set: { [self] on in
                if on, !paired { tv.openPicker() } else { sync.setRemote(device, on: on) }
            }
        )
    }
}

/// The devices in the group, a switch each, and how to add one.
struct YourDevicesGroup: View {
    @Environment(AppStore.self) private var store
    @State private var removing: SyncDeviceView?

    var body: some View {
        let sync = store.sync
        let others = sync.others
        SettingsGroup(title: L.devicesYours) {
            if others.isEmpty {
                SettingsRow(title: L.devicesOnlyThis, note: L.devicesOnlyThisLine)
            }
            ForEach(others, id: \.id) { device in
                let line = SyncWords.seen(device)
                SettingsRow(title: device.name, note: line.text, dot: line.state) {
                    HStack(spacing: 12) {
                        Text(L.devicesSyncSwitch).font(.mac(12)).foregroundStyle(.haze).fixedSize()
                        Toggle(L.devicesSyncSwitch, isOn: Binding(get: { !device.paused }, set: { sync.setSync(device, on: $0) }))
                            .toggleStyle(.switch).tint(.amber).labelsHidden()
                        if device.remoteKey != nil {
                            Text(L.devicesRemoteSwitch).font(.mac(12)).foregroundStyle(.haze).fixedSize()
                            Toggle(L.devicesRemoteSwitch, isOn: store.remoteBinding(device))
                                .toggleStyle(.switch).tint(.amber).labelsHidden()
                        }
                        Menu {
                            Button(L.devicesRemove, role: .destructive) { removing = device }
                        } label: {
                            Image(systemName: "ellipsis").foregroundStyle(.haze)
                        }
                        .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                        .tint(.haze)
                        .accessibilityLabel(device.name)
                    }
                }
            }
            ForEach(store.tv.paired.filter { tv in !sync.devices.contains { $0.name == tv.name } }, id: \.fingerprint) { tv in
                SettingsRow(title: tv.name, note: L.devicesRemoteOnly) {
                    Button(L.devicesAlsoSync(device: tv.name)) { sync.alsoSync(with: tv.name, address: tv.address) }
                        .buttonStyle(SecondaryCapsuleStyle(raisedSurface: true))
                }
            }
            SettingsRow(title: L.devicesAdd) {
                HStack(spacing: 8) {
                    Button(L.pairShowCode) { sync.sheet = .pairShow }
                    Button(L.pairEnterCode) { sync.sheet = .pairEnter }
                }
                .buttonStyle(SecondaryCapsuleStyle(raisedSurface: true))
            }
        }
        .confirmationDialog(
            L.devicesRemoveAlert(device: removing?.name ?? ""),
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { device in
            Button(L.devicesRemove, role: .destructive) { sync.remove(device.id) }
        } message: { device in
            Text(L.devicesRemoveAlertLine(device: device.name))
        }
    }
}

/// The cloud folder: the service with its state, then Sync now and its More menu; or the way to
/// add one. Remove asks first, in an alert.
struct CloudFolderGroup: View {
    @Environment(AppStore.self) private var store

    var body: some View {
        let sync = store.sync
        let service = sync.status.folder.map { SyncModel.name($0.kind) } ?? ""
        SettingsGroup(title: L.cloudGroup, footnote: L.cloudFoot) {
            if let folder = sync.status.folder {
                CloudRow(folder: folder)
            } else {
                SettingsRow(title: L.cloudAdd) {
                    Button(L.actionAdd) { sync.addCloudFolder() }
                        .buttonStyle(SecondaryCapsuleStyle(raisedSurface: true))
                }
            }
        }
        .alert(L.cloudRemoveTitle(service: service), isPresented: Binding(get: { sync.removingFolder }, set: { sync.removingFolder = $0 })) {
            #if os(macOS)
            Button(L.actionCancel, role: .cancel) {}
                .keyboardShortcut(.defaultAction)
            #else
            Button(L.actionCancel, role: .cancel) {}
            #endif
            Button(L.cloudRemoveAction, role: .destructive) { sync.removeFolder() }
        } message: {
            Text(L.cloudRemoveLine(kind: Device.name, service: service))
        }
    }
}

/// The cloud folder's AccountRow: the service, how it stands, and what to do about it.
struct CloudRow: View {
    @Environment(AppStore.self) private var store
    let folder: SyncFolderView

    var body: some View {
        let sync = store.sync
        let line = SyncWords.cloud(sync)
        let dimmed = sync.settingUpShown
        let signedOut = line.state == .signedOut
        let replaced = SyncWords.replaced(sync)
        TimelineView(.periodic(from: .now, by: 30)) { _ in
            // One crossfade when the group is started over elsewhere: the row before and the row
            // after, each fading on standard, so Reduce Motion keeps it.
            ZStack {
                HStack(spacing: 16) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(replaced ? L.cloudErrTitle(service: SyncModel.name(folder.kind)) : SyncModel.name(folder.kind))
                            .font(.mac(13, weight: .semibold))
                            .foregroundStyle(.silk)
                        HStack(alignment: replaced ? .firstTextBaseline : .center, spacing: 6) {
                            StateDot(state: line.state)
                                .alignmentGuide(.firstTextBaseline) { $0[.bottom] + 1 }
                            Text(line.text).font(.mac(12)).foregroundStyle(.haze)
                                .fixedSize(horizontal: false, vertical: true)
                            if let account = folder.account, !dimmed, !signedOut, !replaced {
                                Text("· " + account).font(.mac(12)).foregroundStyle(.haze).lineLimit(1)
                            }
                        }
                        if let account = folder.account, !dimmed, signedOut {
                            Text(account).font(.mac(12)).foregroundStyle(.haze).lineLimit(1)
                        }
                    }
                    .macLineHeight(16)
                    Spacer(minLength: 0)
                    HStack(spacing: 8) {
                        if sync.settingUpShown {
                            ProgressView().controlSize(.small)
                        }
                        buttons(sync, state: line.state)
                    }
                    .buttonStyle(SecondaryCapsuleStyle(raisedSurface: true))
                    .fixedSize()
                    .disabled(dimmed)
                }
                .padding(EdgeInsets(top: 8, leading: 10, bottom: 8, trailing: 6))
                .frame(minHeight: 50)
                .padding(.horizontal, 4)
                .accessibilityElement(children: .combine)
                .id(replaced)
                .transition(.opacity.animation(.standard))
            }
        }
    }

    @ViewBuilder
    private func buttons(_ sync: SyncModel, state: SyncSummary.State) -> some View {
        let needsSignIn = state == .signedOut || sync.status.problem.map(Self.isSignIn) == true
        let cloud = [SyncFolderKind.googleDrive, .dropbox, .oneDrive].contains(folder.kind)
        if SyncWords.replaced(sync) {
            // A group started over elsewhere offers only Enter new key, with no More menu.
            Button(L.rkeyEnterNew) { sync.enterNewKey(folder.kind) }
        } else {
            ordinaryButtons(sync, needsSignIn: needsSignIn, cloud: cloud)
        }
    }

    @ViewBuilder
    private func ordinaryButtons(_ sync: SyncModel, needsSignIn: Bool, cloud: Bool) -> some View {
        if needsSignIn, cloud {
            Button(sync.signedOutByHand ? L.cloudSignIn : L.cloudSignInAgain) { sync.signInAgain(folder.kind) }
        } else if sync.status.problem == .unreachable, folder.kind == .directory {
            Button(L.cloudChooseFolder) { sync.useAnotherService() }
        } else {
            Button(L.cloudSyncNow) { sync.syncNow() }
        }
        Menu {
            Button(Self.further(L.cloudUseAnother)) { sync.useAnotherService() }
            if cloud, !needsSignIn { Button(L.cloudSignOut) { sync.signOut(folder.kind) } }
            Divider()
            Button(Self.further(L.cloudRemove), role: .destructive) { sync.removingFolder = true }
        } label: {
            Image(systemName: "ellipsis").foregroundStyle(.haze)
        }
        .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
        .tint(.haze)
        #if os(iOS)
        .frame(minWidth: 34, minHeight: 34)
        #endif
        .accessibilityLabel(L.cloudMore(service: SyncModel.name(folder.kind)))
    }

    /// A menu item that opens a further step: the Mac adds an ellipsis.
    private static func further(_ title: String) -> String {
        #if os(macOS)
        title + "…"
        #else
        title
        #endif
    }

    static func isSignIn(_ problem: SyncProblem) -> Bool {
        if case .signInNeeded = problem { return true }
        return false
    }
}

/// The recovery key: when it was made, and Show behind the device's own lock.
struct RecoveryKeyGroup: View {
    @Environment(AppStore.self) private var store
    @State private var unlocking = false

    var body: some View {
        let sync = store.sync
        // A group started over elsewhere: the key this device had opens nothing there now.
        if sync.status.recoveryKey, !SyncWords.replaced(sync) {
            SettingsGroup {
                SettingsRow(title: L.rkeyRow, note: note(sync)) {
                    Button(L.actionShow) {
                        DeviceLock.ask(reason: L.rkeyAgain(kind: Device.name)) { sync.showRecoveryKey() }
                    }
                    .buttonStyle(SecondaryCapsuleStyle(raisedSurface: true))
                }
            }
        }
    }

    private func note(_ sync: SyncModel) -> String {
        let made = SyncWords.made(sync.status.recoveryKeyMade).map { L.rkeyMade(date: $0) }
        return [made, L.rkeyRestores].compactMap { $0 }.joined(separator: ". ")
    }
}

/// Turn off sync on this device, with an alert.
struct TurnOffGroup: View {
    @Environment(AppStore.self) private var store
    @State private var asking = false

    var body: some View {
        let sync = store.sync
        SettingsGroup {
            SettingsRow(title: L.syncTurnOff(kind: Device.name)) {
                Button(L.syncTurnOffButton) { asking = true }
                    .buttonStyle(SecondaryCapsuleStyle(raisedSurface: true))
            }
        }
        .confirmationDialog(
            L.syncTurnOffAlert(device: sync.status.deviceName ?? Device.name),
            isPresented: $asking
        ) {
            Button(L.syncTurnOffButton, role: .destructive) { sync.turnOff() }
        } message: {
            Text(L.syncTurnOffAlertLine(kind: Device.name))
        }
    }
}

/// What the rules decided against someone's action: a watch kept although another device marked
/// the episode unwatched, with its undo, for 7 days.
struct SyncNotesGroup: View {
    @Environment(AppStore.self) private var store

    var body: some View {
        let sync = store.sync
        if !sync.notes.isEmpty {
            SettingsGroup(title: L.syncNotes, footnote: L.syncNotesFoot) {
                ForEach(sync.notes, id: \.id) { note in
                    SettingsRow(title: SyncWords.note(note, store: store)) {
                        Button(L.syncNoteUndo) { sync.undo(note) }
                            .buttonStyle(SecondaryCapsuleStyle(raisedSurface: true))
                    }
                }
            }
            .task(id: sync.notes.map(\.anilistId)) { store.prepareCards(sync.notes.map(\.anilistId)) }
        }
    }
}
