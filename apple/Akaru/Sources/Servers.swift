import AkaruKit
import AkaruUI
import SwiftUI

struct Servers: View {
    @Environment(Session.self) private var session
    @Environment(\.akaruTheme) private var theme
    @State private var reconnecting = false
    @State private var reconnect: Task<Void, Never>?

    var body: some View {
        List {
            Section {
                ForEach(session.servers, id: \.id) { server in
                    Label {
                        VStack(alignment: .leading, spacing: 5) {
                            Text(server.name)
                            Text("\(String(describing: server.backend).capitalized) · \(String(describing: server.status).capitalized)")
                                .font(.subheadline)
                                .foregroundStyle(theme.muted)
                        }
                    } icon: {
                        Image(systemName: "server.rack")
                            .foregroundStyle(server.status == .online ? theme.statusSuccess : theme.statusError)
                    }
                }

                Button("Add server", systemImage: "plus") { session.showSignIn = true }

                if !session.servers.isEmpty {
                    Button("Reconnect", systemImage: "arrow.clockwise") {
                        reconnecting = true

                        reconnect = Task {
                            defer { reconnecting = false }

                            do {
                                let result = try await session.core.reconnectServers()

                                guard !Task.isCancelled else { return }

                                session.servers = result
                                session.revision += 1
                            } catch {
                                if !Task.isCancelled { session.failure = error.localizedDescription }
                            }
                        }
                    }
                    .disabled(reconnecting)
                }
            } footer: {
                if session.demo { Text("You’re browsing the demo library. Connect a server to see your own media.") }
            }
            .listRowBackground(theme.paper)
        }
        .scrollContentBackground(.hidden)
        .background(theme.background)
        .navigationTitle("Media servers")
        .onDisappear { reconnect?.cancel() }
    }
}

struct SignIn: View {
    @Environment(Session.self) private var session
    @Environment(\.dismiss) private var dismiss
    @Environment(\.akaruTheme) private var theme
    @Environment(\.openURL) private var openURL
    @State private var backend = ServerBackend.plex
    @State private var address = ""
    @State private var username = ""
    @State private var password = ""
    @State private var allowHTTP = false
    @State private var quick = true
    @State private var challenge: SignInState?
    @State private var flow: SignInId?
    @State private var busy = false
    @State private var failure: String?
    @State private var operation: Task<Void, Never>?

    var body: some View {
        NavigationStack {
            Form {
                if let challenge {
                    challengePanel(challenge)
                } else {
                    Section {
                        Picker("Server", selection: $backend) {
                            Text("Plex").tag(ServerBackend.plex)
                            Text("Jellyfin").tag(ServerBackend.jellyfin)
                            Text("Emby").tag(ServerBackend.emby)
                        }
                        .pickerStyle(.segmented)

                        if backend == .plex {
                            Text("Sign in through plex.tv in your browser, then choose your server here.")
                        } else {
                            TextField("https://server.example", text: $address)
                                .keyboardType(.URL)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()

                            if backend == .jellyfin {
                                Toggle("Quick Connect", isOn: $quick)
                            }

                            if backend == .emby || !quick {
                                TextField("Username", text: $username)
                                    .textContentType(.username)
                                    .textInputAutocapitalization(.never)
                                    .autocorrectionDisabled()
                                SecureField("Password", text: $password)
                                    .textContentType(.password)
                            }
                        }
                    }
                    .disabled(busy)
                    .listRowBackground(theme.paper)

                    Section {
                        Toggle("Allow HTTP on local networks", isOn: $allowHTTP)
                    } footer: {
                        Text("Use HTTPS whenever possible. HTTP sends credentials and media without encryption.")
                    }
                    .disabled(busy)
                    .listRowBackground(theme.paper)

                    Button(backend == .plex ? "Sign in with Plex" : quick && backend == .jellyfin ? "Get code" : "Sign in") {
                        run { try await begin() }
                    }
                    .disabled(busy || (backend != .plex && address.isEmpty))
                    .listRowBackground(theme.paper)
                }

                if busy && challenge == nil { ProgressView() }
                if let failure { Text(failure).foregroundStyle(theme.statusError) }
            }
            .scrollContentBackground(.hidden)
            .background(theme.background)
            .navigationTitle("Add server")
            .toolbar { Button("Cancel") { dismiss() } }
            .onDisappear {
                operation?.cancel()
                cancelFlow()
            }
        }
    }

    @ViewBuilder
    private func challengePanel(_ challenge: SignInState) -> some View {
        Section {
            switch challenge {
            case .plexPin(_, _, let url):
                Text("Akaru opens plex.tv in your browser. Sign in there and allow Akaru to use your account; this screen continues by itself.")
                HStack(spacing: 10) {
                    ProgressView()
                    Text("Waiting for plex.tv…").foregroundStyle(theme.muted)
                }
                if let link = URL(string: url) {
                    Button("Open plex.tv again", systemImage: "safari") { openURL(link) }
                        .task(id: url) { openURL(link) }
                    Button("Copy link", systemImage: "doc.on.doc") { UIPasteboard.general.url = link }
                }
            case .quickConnectCode(_, let code):
                Text(code).font(.largeTitle.monospaced()).textSelection(.enabled)
                Text("Enter this code in Quick Connect on a signed-in Jellyfin device.")
            case .choosePlexServer(let id, let resources):
                ForEach(resources, id: \.id) { resource in
                    Button(resource.name) {
                        run {
                            _ = try await session.core.selectPlexServer(id: id, server: resource.id, allowLanHttp: allowHTTP)
                            flow = nil
                            try Task.checkCancellation()
                            try await session.connected()
                        }
                    }
                    .disabled(busy)
                }
                if resources.isEmpty { Text("No Plex servers found.") }
            default: EmptyView()
            }
        }
        .listRowBackground(theme.paper)
    }

    private func cancelFlow() {
        if let flow {
            Task { _ = try? await session.core.cancelSignIn(id: flow) }
            self.flow = nil
        }
    }

    private func run(_ action: @escaping @MainActor () async throws -> Void) {
        busy = true
        failure = nil

        operation = Task {
            defer { busy = false }

            do {
                try await action()
            } catch {
                cancelFlow()

                guard !Task.isCancelled else { return }

                challenge = nil
                failure = "Couldn’t sign in. Check your server address, access method and credentials."
            }
        }
    }

    private func begin() async throws {
        let core = session.core
        let addresses = [address.trimmingCharacters(in: .whitespacesAndNewlines)]
        var state: SignInState

        if backend == .plex {
            state = try await core.startPlexSignIn()
        } else if backend == .jellyfin && quick {
            state = try await core.startQuickConnect(addresses: addresses, allowLanHttp: allowHTTP)
        } else {
            defer { password = "" }

            let server = try await core.signInWithPassword(kind: backend == .emby ? .emby : .jellyfin,
                addresses: addresses, username: username, password: password, allowLanHttp: allowHTTP)

            state = .connected(server: server)
        }

        while true {
            if Task.isCancelled {
                switch state {
                case .plexPin(let id, _, _), .quickConnectCode(let id, _), .pending(let id), .choosePlexServer(let id, _):
                    _ = try? await core.cancelSignIn(id: id)
                case .connected, .expired: break
                }

                return
            }

            switch state {
            case .plexPin(let id, _, _), .quickConnectCode(let id, _):
                flow = id
                challenge = state
            case .pending(let id): flow = id
            case .connected:
                flow = nil
                try await session.connected()
                return
            case .choosePlexServer:
                challenge = state
                return
            case .expired:
                challenge = nil
                failure = "Code expired. Request a new code."
                flow = nil
                return
            }

            try await Task.sleep(for: .seconds(3))
            guard let flow else { return }
            state = try await core.pollSignIn(id: flow)
        }
    }
}
