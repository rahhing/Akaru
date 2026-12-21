import AkaruKit
import AkaruUI
import SwiftUI

struct Libraries: View {
    @Environment(Session.self) private var session
    @Environment(\.akaruTheme) private var theme

    var body: some View {
        List {
            if session.demo {
                Section("Demo library") {
                    NavigationLink(value: Destination.library(nil)) { Label("All titles", systemImage: "film.stack") }
                }
                .listRowBackground(theme.paper)
            }

            ForEach(session.servers, id: \.id) { server in
                ServerLibraries(server: server)
                    .listRowBackground(theme.paper)
            }

            Section {
                NavigationLink(value: Destination.servers) { Label("Media servers", systemImage: "server.rack") }
                Button("Add server", systemImage: "plus") { session.showSignIn = true }
            }
            .listRowBackground(theme.paper)
        }
        .scrollContentBackground(.hidden)
        .background(theme.background)
    }
}

struct ServerLibraries: View {
    @Environment(Session.self) private var session
    @State private var libraries: [ServerLibrary]?
    @State private var failed = false
    let server: ServerSummary

    var body: some View {
        Section(server.name) {
            if let libraries {
                ForEach(libraries, id: \.id) { library in
                    NavigationLink(value: Destination.library(library)) {
                        Label(library.name, systemImage: library.kind == .movies ? "film" : "tv")
                    }
                }
                if libraries.isEmpty { Text("No video libraries") }
            } else if failed {
                Text("Server unavailable")
            } else {
                ProgressView()
            }
        }
        .task(id: session.revision) {
            failed = false

            do {
                let result = try await session.core.serverLibraries(server: server.id)

                if !Task.isCancelled { libraries = result }
            } catch {
                guard !Task.isCancelled else { return }

                libraries = nil
                failed = true
            }
        }
    }
}

struct Library: View {
    @Environment(Session.self) private var session
    @Environment(\.akaruTheme) private var theme
    @State private var feed = Feed()
    @State private var sort = ServerLibrarySort.catalogOrder
    let library: ServerLibrary?
    let open: (Card) -> Void

    var body: some View {
        GridShelf(feed: feed, open: open)
            .background(theme.background)
            .navigationTitle(library?.name ?? "All titles")
            .toolbar {
                Menu("Sort", systemImage: "arrow.up.arrow.down") {
                    Picker("Sort", selection: $sort) {
                        Text("Catalogue order").tag(ServerLibrarySort.catalogOrder)
                        Text("Title").tag(ServerLibrarySort.title)
                        Text("Newest").tag(ServerLibrarySort.newest)
                    }
                }
            }
            .task(id: sort) {
                let current = Feed()

                feed = current

                do {
                    let view: CollectionView

                    if let library {
                        let query = ServerLibraryQuery(pageSize: 36, kind: nil, genre: nil, year: nil, watched: nil, sort: sort)

                        view = try await session.core.serverLibrary(server: library.server, library: library.id, query: query)
                    } else {
                        let order: CatalogSort = sort == .title ? .title : sort == .newest ? .newest : .catalogOrder

                        view = await session.catalog.demoLibrary(LibraryQuery(search: "", genre: nil, kind: nil, sort: order, pageSize: 24))
                    }

                    await current.follow(view)
                } catch {
                    current.loading = false
                    current.failure = "Couldn’t open this library"
                }
            }
    }
}

struct Search: View {
    @Environment(Session.self) private var session
    @Environment(\.akaruTheme) private var theme
    @State private var query = ""
    @State private var feed = Feed()
    @State private var results: [ServerId: [Card]] = [:]
    @State private var source: ServerId?
    @State private var searching = false
    @FocusState private var focused: Bool
    let open: (Card) -> Void

    private var sources: [ServerSummary] {
        session.servers.filter { source == nil || source == $0.id }
    }

    var body: some View {
        VStack {
            HStack {
                Image(systemName: "magnifyingglass")
                TextField("Search titles", text: $query)
                    .focused($focused)
                    .autocorrectionDisabled()
                    .submitLabel(.search)
                if !query.isEmpty {
                    Button("Clear", systemImage: "xmark.circle.fill") { query = "" }
                        .labelStyle(.iconOnly)
                }
            }
            .field()
            .padding(.horizontal, 18)
            .padding(.vertical, 8)

            if query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                ContentUnavailableView("Spotlight", systemImage: "magnifyingglass", description: Text("Search across your libraries."))
            } else if session.demo {
                GridShelf(feed: feed, open: open)
            } else if searching {
                ProgressView()
                Spacer()
            } else {
                List {
                    ForEach(sources, id: \.id) { server in
                        Section(server.name) {
                            if let cards = results[server.id] {
                                ForEach(cards, id: \.key) { card in
                                    Button { open(card) } label: {
                                        HStack(spacing: 16) {
                                            Art(request: card.poster) { image in
                                                image?.resizable().scaledToFill().frame(width: 60, height: 84).clipped()
                                            }
                                            VStack(alignment: .leading) {
                                                Text(card.title)
                                                Text(card.detail).font(.caption).foregroundStyle(theme.muted)
                                            }
                                        }
                                    }
                                    .buttonStyle(.plain)
                                }
                                if cards.isEmpty { Text("No matches") }
                            } else {
                                Text("Search unavailable")
                            }
                        }
                        .listRowBackground(theme.paper)
                    }
                }
                .scrollContentBackground(.hidden)
            }
        }
        .background(theme.background)
        .scrollDismissesKeyboard(.immediately)
        .toolbar {
            if session.servers.count > 1 {
                Menu("Source", systemImage: "line.3.horizontal.decrease") {
                    Picker("Source", selection: $source) {
                        Text("All servers").tag(ServerId?.none)
                        ForEach(session.servers, id: \.id) { Text($0.name).tag(Optional($0.id)) }
                    }
                }
            }
        }
        .onAppear { if query.isEmpty { focused = true } }
        .task(id: [query, source ?? "", String(session.revision)]) {
            let text = query.trimmingCharacters(in: .whitespacesAndNewlines)
            let current = Feed()

            searching = true
            feed = current
            results = [:]

            guard !text.isEmpty else { return }
            do { try await Task.sleep(for: .milliseconds(500)) } catch { return }

            if session.demo {
                await current.follow(session.catalog.demoSearch(text))
            } else {
                let core = session.core

                await withTaskGroup(of: (ServerId, [Card]?).self) { group in
                    for server in sources {
                        group.addTask { (server.id, try? await core.searchServer(server: server.id, query: text)) }
                    }

                    for await (id, cards) in group where !Task.isCancelled {
                        results[id] = cards
                    }
                }

                if !Task.isCancelled { searching = false }
            }
        }
    }
}
