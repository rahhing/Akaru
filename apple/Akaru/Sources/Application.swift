import AkaruKit
import AkaruUI
import SwiftUI

@main
struct AkaruApplication: App {
    @State private var session: Session?
    @State private var failure: String?
    @State private var attempt = 0

    var body: some Scene {
        WindowGroup {
            Group {
                if let session {
                    Root(session: session)
                        .environment(session)
                } else if let failure {
                    ContentUnavailableView {
                        Label("Couldn’t open Akaru", systemImage: "exclamationmark.triangle")
                    } description: {
                        Text(failure)
                    } actions: {
                        Button("Try again") { attempt += 1 }
                    }
                } else {
                    AkaruLogoMark(size: 80)
                }
            }
            .preferredColorScheme(session?.theme.isDark == false ? .light : .dark)
            .task(id: attempt) {
                guard session == nil else { return }

                failure = nil

                do {
                    let directory = URL.applicationSupportDirectory
                    let config = StartConfig(databasePath: directory.appending(path: "akaru.db").path(percentEncoded: false), syntheticCatalog: false)

                    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)

                    let core = try await Akaru.start(config: config, platform: Keychain())
                    let model = Session(core: core)

                    try await model.load(atStartup: true)
                    session = model
                } catch {
                    failure = error.localizedDescription
                }
            }
        }
    }
}

@MainActor
@Observable
final class Session {
    let core: Akaru
    var catalog: Akaru
    var images: ImageLoader
    var profiles: [Profile] = []
    var profile: Profile?
    var settings: ProfileSettings?
    var servers: [ServerSummary] = []
    var selectedServer: ServerId?
    var showProfiles = false
    var showSignIn = false
    var failure: String?
    var playback: Playback?
    var preparing = false
    var revision = 0

    init(core: Akaru) {
        self.core = core
        catalog = core
        images = ImageLoader(core: core)
    }

    var demo: Bool { catalog !== core }
    var theme: Theme { settings?.interface.theme.preset.theme ?? .default }

    func load(atStartup: Bool = false) async throws {
        profiles = try await core.listProfiles()

        guard !atStartup || profiles.count <= 1 else { return }

        let active = core.activeProfile()

        guard active?.setUp == true else {
            profile = active
            return
        }

        settings = try core.settings()
        selectedServer = nil
        images = ImageLoader(core: core)

        do {
            servers = try await core.restoreServers()
        } catch {
            servers = try core.servers()
            failure = error.localizedDescription
        }

        try await updateCatalog()
        profile = active
    }

    func updateCatalog() async throws {
        let previous = catalog

        if servers.isEmpty {
            let sample = try await Task.detached { try Akaru.synthetic() }.value

            if let settings { try await sample.setSettings(settings: settings) }
            catalog = sample
        } else {
            catalog = core
        }

        revision += 1

        if previous !== core { await previous.shutdown() }
    }

    func activate(id: ProfileId, pin: String?) async throws {
        let active = try await core.switchProfile(id: id, pin: pin)

        profile = nil
        servers = []
        settings = nil

        if !active.setUp { _ = try await core.finishProfileSetup() }

        try await load()
        showProfiles = false
    }

    func connected() async throws {
        servers = try core.servers()
        try await updateCatalog()
        showSignIn = false
    }

    func toggleWatched(_ card: Card) async {
        do {
            let active = profile?.id
            let catalog = catalog
            let actions = try await catalog.itemActions(for: card.key)

            guard profile?.id == active, catalog === self.catalog else { return }

            let action = actions.first { item in
                guard item.unavailable == nil else { return false }
                switch item.action {
                case .markWatched, .markUnwatched: return true
                default: return false
                }
            }

            guard let action else { return }
            _ = try await catalog.perform(action: action.action)
            revision += 1
        } catch {
            failure = error.localizedDescription
        }
    }
}

struct Root: View {
    @Bindable var session: Session
    @Environment(\.colorSchemeContrast) private var contrast

    var body: some View {
        Group {
            if let profile = session.profile, profile.setUp, let settings = session.settings {
                Shell(profile: profile, settings: settings)
                    .id(profile.id)
            } else {
                Profiles()
            }
        }
        .overlay {
            if session.preparing {
                ProgressView("Preparing playback")
                    .padding(24)
                    .background(session.theme.popup, in: RoundedRectangle(cornerRadius: 16))
            }
        }
        .sheet(isPresented: $session.showProfiles) {
            Profiles()
        }
        .sheet(isPresented: $session.showSignIn) {
            SignIn()
        }
        .fullScreenCover(item: $session.playback) { playback in
            Cinema(playback: playback)
        }
        .alert("Akaru", isPresented: Binding(get: { session.failure != nil }, set: { if !$0 { session.failure = nil } })) {
            Button("OK") { session.failure = nil }
        } message: {
            Text(session.failure ?? "")
        }
        .environment(\.akaruTheme, session.theme)
        .foregroundStyle(session.theme.foreground)
        .contrast(contrast == .increased ? 1.15 : 1)
        .tint(contrast == .increased ? session.theme.foreground : session.theme.brand400)
        .font(AkaruTypography.font(size: 16))
        .background(session.theme.background.ignoresSafeArea())
    }
}

struct Profiles: View {
    @Environment(Session.self) private var session
    @Environment(\.akaruTheme) private var theme
    @State private var selected: Profile?
    @State private var creating = false
    @State private var name = ""
    @State private var pin = ""
    @State private var busy = false
    @State private var failure: String?

    private var first: Bool { session.profiles.isEmpty || session.profile?.setUp == false }

    var body: some View {
        ScrollView {
            VStack(spacing: 22) {
                AkaruLogoMark(size: 72)
                Text(first ? "Welcome to Akaru" : "Who’s watching?")
                    .font(AkaruTypography.font(size: 30, weight: .bold))

                if first || creating {
                    Text("Create a profile for your servers, preferences and watch history.")
                        .foregroundStyle(theme.foreground.opacity(0.8))
                        .multilineTextAlignment(.center)
                    TextField("Profile name", text: $name)
                        .field()
                } else {
                    ForEach(session.profiles, id: \.id) { profile in
                        Button {
                            selected = profile
                            pin = ""
                            failure = nil
                            if !profile.pinRequired { submit() }
                        } label: {
                            HStack {
                                Text(String(profile.displayName.prefix(1)).uppercased())
                                    .font(.headline)
                                    .frame(width: 42, height: 42)
                                    .foregroundStyle(theme.background)
                                    .background(theme.brand400, in: Circle())
                                Text(profile.displayName)
                                Spacer()
                                if profile.pinRequired { Image(systemName: "lock") }
                                if profile.id == session.profile?.id { Image(systemName: "checkmark") }
                            }
                            .field()
                        }
                        .buttonStyle(.plain)
                    }
                }

                if creating || first || selected?.pinRequired == true {
                    SecureField(selected == nil ? "4-digit PIN (optional)" : "Profile PIN", text: $pin)
                        .keyboardType(.numberPad)
                        .field()
                    Button(selected == nil ? "Create profile" : "Unlock \(selected?.displayName ?? "")", action: submit)
                        .buttonStyle(.borderedProminent)
                        .disabled(selected == nil && name.trimmingCharacters(in: .whitespaces).isEmpty)
                }

                if !first {
                    Button(creating ? "Back to profiles" : "Add profile") {
                        selected = nil
                        pin = ""
                        failure = nil
                        creating.toggle()
                    }
                }

                if busy { ProgressView() }
                if let failure { Text(failure).foregroundStyle(theme.statusError) }
            }
            .disabled(busy)
            .frame(maxWidth: 400)
            .padding(28)
            .padding(.top, 70)
            .frame(maxWidth: .infinity)
        }
        .background(theme.background.ignoresSafeArea())
        .interactiveDismissDisabled(busy)
    }

    private func submit() {
        let code = pin.isEmpty ? nil : pin

        busy = true

        Task {
            defer { busy = false }

            do {
                let profile: Profile

                if first, let local = session.profile {
                    if let code, code.count != 4 || !code.utf8.allSatisfy({ (48...57).contains($0) }) {
                        throw ProfileError.PinFormat
                    }

                    _ = try await session.core.renameProfile(name: name)
                    if let code { _ = try await session.core.setProfilePin(pin: code) }
                    profile = local
                } else if let selected {
                    profile = selected
                } else {
                    profile = try await session.core.createProfile(name: name, pin: code)
                }

                try await session.activate(id: profile.id, pin: code)
            } catch {
                failure = (error as? ProfileError) == .PinFormat ? "Use four digits for the PIN." : "Couldn’t open this profile. Check the name and PIN."
            }
        }
    }
}

extension View {
    func field() -> some View {
        padding(15).background(.primary.opacity(0.08), in: RoundedRectangle(cornerRadius: 12))
    }
}
