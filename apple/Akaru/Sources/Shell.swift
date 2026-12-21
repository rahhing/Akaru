import AkaruKit
import AkaruUI
import SwiftUI

extension EnvironmentValues {
    @Entry var viewportWidth: CGFloat = 0
}

enum Destination: Hashable {
    case title(Card)
    case library(ServerLibrary?)
    case servers
}

enum SectionID: Int, CaseIterable {
    case home, libraries, search, settings

    var title: String { String(describing: self).capitalized }
    var icon: AkaruIcon {
        switch self {
        case .home: .home
        case .libraries: .libraries
        case .search: .search
        case .settings: .settings
        }
    }

    var symbol: String {
        switch self {
        case .home: "house.fill"
        case .libraries: "books.vertical.fill"
        case .search: "magnifyingglass"
        case .settings: "gearshape.fill"
        }
    }

    var item: NavItem { NavItem(key: rawValue, label: title, icon: icon) }
}

struct Shell: View {
    @Environment(Session.self) private var session
    @Environment(\.accessibilityReduceTransparency) private var opaque
    @Environment(\.colorSchemeContrast) private var contrast
    @State private var section = SectionID.home
    @State private var viewport: CGFloat = 0
    let profile: Profile
    let settings: ProfileSettings

    var body: some View {
        navigation
            .onGeometryChange(for: CGFloat.self) { proxy in
                proxy.size.width
            } action: { width in
                viewport = width
            }
            .environment(\.viewportWidth, viewport)
    }

    @ViewBuilder
    private var navigation: some View {
        if UIDevice.current.userInterfaceIdiom == .pad {
            HStack(spacing: 0) {
                IconRail(
                    topItems: [SectionID.home.item, SectionID.libraries.item, SectionID.search.item],
                    bottomItems: [SectionID.settings.item], currentKey: section.rawValue,
                    look: settings.appearance.navigationStyle == .floating ? .floating : .classic,
                    isOpaque: opaque || contrast == .increased || settings.interface.navigation.disableSidebarTransparency,
                    transparency: Double(settings.appearance.navigationTransparency) / 100,
                    blurEnabled: settings.appearance.navigationBlur,
                    profileName: profile.displayName, profileInitial: String(profile.displayName.prefix(1)),
                    onNavigate: { section = SectionID(rawValue: $0) ?? .home },
                    onProfileTap: { session.showProfiles = true }
                )
                VStack(spacing: 0) {
                    if viewport >= 1024 {
                        TopMenu(items: SectionID.allCases.map { TopMenuOption(id: $0.rawValue, label: $0.title) },
                            currentID: section.rawValue, onSelect: { section = SectionID(rawValue: $0) ?? .home })
                    }

                    Page(section: section, selection: $section)
                        .id(section)
                }
            }
        } else {
            TabView(selection: $section) {
                ForEach(SectionID.allCases, id: \.self) { tab in
                    Tab(tab.title, systemImage: tab.symbol, value: tab) {
                        Page(section: tab, selection: $section)
                    }
                }
            }
        }
    }
}

struct Page: View {
    @Environment(Session.self) private var session
    @State private var path: [Destination] = []
    let section: SectionID
    @Binding var selection: SectionID

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                switch section {
                case .home: Home(open: open, search: { selection = .search })
                case .libraries: Libraries()
                case .search: Search(open: open)
                case .settings: Preferences()
                }
            }
            .navigationTitle(section == .home ? "" : section.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar(section == .home && UIDevice.current.userInterfaceIdiom == .phone ? .hidden : .automatic, for: .navigationBar)
            .toolbar {
                if section == .home {
                    ToolbarItem(placement: .principal) { SourceMenu() }
                }

                ToolbarItem(placement: .topBarTrailing) {
                    Button("Profiles", systemImage: "person.crop.circle") { session.showProfiles = true }
                }
            }
            .navigationDestination(for: Destination.self) { target in
                switch target {
                case .title(let card): Details(card: card)
                case .library(let library): Library(library: library, open: open)
                case .servers: Servers()
                }
            }
        }
        .onChange(of: session.demo) { path.removeAll() }
    }

    private func open(_ card: Card) {
        path.append(.title(card))
    }
}

struct SourceMenu: View {
    @Environment(Session.self) private var session

    var body: some View {
        @Bindable var model = session

        Menu {
            if !session.servers.isEmpty {
                Picker("Server", selection: $model.selectedServer) {
                    Text("All servers").tag(ServerId?.none)
                    ForEach(session.servers, id: \.id) { server in
                        Text(server.name).tag(Optional(server.id))
                    }
                }
            }

            Button("Add server", systemImage: "plus") { session.showSignIn = true }
            NavigationLink("Manage servers", value: Destination.servers)
        } label: {
            HStack(spacing: 6) {
                Text(session.servers.first { $0.id == session.selectedServer }?.name ?? (session.demo ? "Demo library" : "All servers"))
                Image(systemName: "chevron.down").font(.caption)
            }
            .font(.headline)
        }
    }
}

struct Home: View {
    @Environment(Session.self) private var session
    @Environment(\.akaruTheme) private var theme
    @State private var view: AkaruKit.HomeView?
    @State private var failure: String?
    @State private var reload = 0
    @State private var scrolled = false
    let open: (Card) -> Void
    let search: () -> Void

    private var phone: Bool { UIDevice.current.userInterfaceIdiom == .phone }

    private var phoneBar: some View {
        HStack(spacing: 8) {
            AkaruLogoMark(size: 36)
            Spacer(minLength: 0)
            SourceMenu().lineLimit(1)
            Spacer(minLength: 0)
            Button("Search", systemImage: "magnifyingglass", action: search)
                .frame(width: 44, height: 44)
            Button("Profiles", systemImage: "person.crop.circle") { session.showProfiles = true }
                .frame(width: 44, height: 44)
        }
        .labelStyle(.iconOnly)
        .font(.title3)
        .tint(theme.ink)
        .padding(.horizontal, 16)
        .frame(height: 56)
    }

    var body: some View {
        GeometryReader { geo in
            let width = geo.size.width
            let inset = phone ? geo.safeAreaInsets.top + 56 : 0
            let gutter = AkaruLayoutMetrics.gutter(width: width)

            ScrollView {
                if let view {
                    LazyVStack(alignment: .leading, spacing: AkaruLayoutMetrics.shelfGap(width: width)) {
                        if session.settings?.interface.banners.home != HomeBanner.none {
                            SpotlightHero(collection: view.hero(), topInset: inset, open: open)
                                .frame(minHeight: inset)
                        } else if phone {
                            Color.clear.frame(height: inset)
                        }

                        let rails = view.rails()
                        let items = view.layout().items
                        let recent = view.airedRecently()

                        ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                            switch item {
                            case .continueWatching, .continueWatchingHero:
                                if let rail = rails.first(where: { $0.kind == .continueWatching }) {
                                    Shelf(rail: rail, width: width, open: open)
                                }
                            case .airedRecently:
                                Recent(episodes: recent, width: width)
                            case .centeredTitle(let key):
                                CenteredTitle(key: key, width: width, open: open)
                            default: EmptyView()
                            }
                        }

                        ForEach(rails.filter { $0.kind != .continueWatching }, id: \.kind) { rail in
                            Shelf(rail: rail, width: width, open: open)
                        }

                        if !items.contains(.airedRecently) {
                            Recent(episodes: recent, width: width)
                        }

                        if !session.demo && !session.servers.contains(where: { $0.status == .online }) {
                            ContentUnavailableView("Servers unavailable", systemImage: "network.slash",
                                description: Text("Check your connection, then reconnect in Media servers."))
                            NavigationLink("Media servers", value: Destination.servers)
                                .padding(.horizontal, gutter)
                        }

                        if session.demo {
                            Button("Connect a media server", systemImage: "plus.circle") { session.showSignIn = true }
                                .padding(.horizontal, gutter)
                        }
                    }
                    .id(ObjectIdentifier(view))
                    .padding(.bottom, 28)
                } else if let failure {
                    ContentUnavailableView {
                        Label("Couldn’t load Home", systemImage: "network.slash")
                    } description: {
                        Text(failure)
                    } actions: {
                        Button("Try again") { reload += 1 }
                    }
                } else {
                    ProgressView().padding(60)
                }
            }
            .background(theme.background)
            .onScrollGeometryChange(for: Bool.self) { geometry in
                geometry.contentOffset.y + geometry.contentInsets.top > 24
            } action: { _, value in
                scrolled = value
            }
            .ignoresSafeArea(edges: phone ? .top : [])
            .overlay(alignment: .top) {
                if phone {
                    phoneBar
                        .background {
                            if scrolled {
                                theme.background.ignoresSafeArea(edges: .top)
                            } else {
                                LinearGradient(colors: [theme.background.opacity(0.94), theme.background.opacity(0.62), .clear],
                                    startPoint: .top, endPoint: .bottom)
                                    .ignoresSafeArea(edges: .top)
                            }
                        }
                }
            }
            .refreshable { reload += 1 }
            .task(id: "\(reload)-\(session.revision)-\(session.selectedServer ?? "")") {
                view = nil
                failure = nil

                do {
                    let result = session.demo ? await session.catalog.demoHome() : try await session.core.serverHome(server: session.selectedServer)

                    if !Task.isCancelled { view = result }
                } catch {
                    if !Task.isCancelled { failure = error.localizedDescription }
                }
            }
        }
    }
}

struct SpotlightHero: View {
    @State private var feed = Feed()
    @State private var index = 0
    @State private var overviews: [TitleKey: String] = [:]
    @State private var covers: [TitleKey: Image] = [:]
    @State private var backdrops: [TitleKey: Image] = [:]
    @Environment(Session.self) private var session
    @Environment(\.accessibilityReduceMotion) private var reduced
    let collection: CollectionView
    let topInset: CGFloat
    let open: (Card) -> Void

    private var cards: [Card] { Array(feed.cards.prefix(6)) }

    private var rotates: Bool {
        let interface = session.settings?.interface

        return !reduced && interface?.accessibility.motion != .reduce && interface?.accessibility.heroRotation == true
            && interface?.tweaks.disableCarouselAutoScroll == false
    }

    var body: some View {
        let cards = cards
        let active = cards.indices.contains(index) ? cards[index].key : cards.first?.key
        let hideScores = session.settings?.interface.content.hideAudienceScore == true
        let slides = cards.enumerated().map { position, card in
            HeroSlide(id: position, title: card.title, genres: Array(card.genres.prefix(3)), score: hideScores ? 0 : Int(card.score ?? 0),
                scoreText: card.score.map { "\($0)%" } ?? "", episodes: card.episodeCount > 1 ? "\(card.episodeCount) episodes" : "",
                synopsis: overviews[card.key] ?? "")
        }
        let choose: (HeroSlide) -> Void = { slide in
            if cards.indices.contains(slide.id) { open(cards[slide.id]) }
        }

        HeroBanner(slides: slides, currentIndex: $index, editorial: true, topInset: topInset, previewLabel: "View title", autoRotate: rotates,
            onOpen: choose, onPreview: choose) { slide in
            guard cards.indices.contains(slide.id) else { return HeroArtwork() }

            let key = cards[slide.id].key

            return HeroArtwork(cover: covers[key], backdrop: backdrops[key])
        }
        .task { await feed.follow(collection) }
        .task(id: active) {
            guard let active, overviews[active] == nil else { return }

            let overview = await session.catalog.spotlightOverview(key: active)

            if !Task.isCancelled { overviews[active] = overview }
        }
        .task(id: cards.map(\.key)) { await loadArtwork(for: cards) }
    }

    private func loadArtwork(for cards: [Card]) async {
        let images = session.images

        for card in cards {
            if covers[card.key] == nil, let cover = try? await images.image(card.poster), !Task.isCancelled {
                covers[card.key] = Image(decorative: cover, scale: 1)
            }

            guard !Task.isCancelled else { return }

            if backdrops[card.key] == nil, let backdrop = try? await images.image(card.banner), !Task.isCancelled {
                backdrops[card.key] = Image(decorative: backdrop, scale: 1)
            }
        }
    }
}

struct CenteredTitle: View {
    @Environment(Session.self) private var session
    @State private var card: Card?
    let key: TitleKey
    let width: CGFloat
    let open: (Card) -> Void

    var body: some View {
        Group {
            if let card { Feature(card: card, width: width, open: open) }
        }
        .task(id: key) {
            let result: Card?

            if case .server = key {
                result = try? await session.core.serverTitle(key: key).title().card()
            } else {
                result = await session.catalog.catalogTitle(for: key)?.card()
            }

            if !Task.isCancelled { card = result }
        }
    }
}

struct Feature: View {
    @Environment(\.akaruTheme) private var theme
    @Environment(\.colorSchemeContrast) private var contrast
    let card: Card
    let width: CGFloat
    let open: (Card) -> Void

    var body: some View {
        let compact = width < 600

        ZStack {
            Art(request: card.banner) { image in
                Rectangle().fill(theme.paper)
                    .overlay { image?.resizable().scaledToFill() }
                    .clipped()
            }

            LinearGradient(colors: [.black.opacity(contrast == .increased ? 0.75 : 0.24), .black.opacity(0.9)], startPoint: .top, endPoint: .bottom)

            let layout = compact ? AnyLayout(VStackLayout(spacing: 12)) : AnyLayout(HStackLayout(spacing: 28))

            layout {
                Art(request: card.poster) { image in
                    image?.resizable().scaledToFill()
                        .frame(width: compact ? 124 : 204, height: compact ? 174 : 286)
                        .clipShape(RoundedRectangle(cornerRadius: 10))
                        .shadow(radius: 14)
                }

                VStack(alignment: compact ? .center : .leading, spacing: 10) {
                    Text(card.title)
                        .font(AkaruTypography.font(size: compact ? 26 : 34, weight: .heavy))
                        .lineLimit(2)
                        .minimumScaleFactor(0.75)
                    Text(card.detail).font(.subheadline)
                    Text(card.genres.prefix(3).joined(separator: "  ·  "))
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.85))
                    AkaruButton("View details", icon: .film, intent: .white, size: .lg, rounded: true) { open(card) }
                }
                .multilineTextAlignment(compact ? .center : .leading)
                .foregroundStyle(.white)

                if !compact { Spacer(minLength: 0) }
            }
            .padding(.horizontal, compact ? 18 : 46)
            .padding(.bottom, 28)
        }
        .frame(width: width, height: compact ? 398 : 420)
        .contentShape(Rectangle())
        .onTapGesture { open(card) }
    }
}

struct Shelf: View {
    @Environment(Session.self) private var session
    @Environment(\.viewportWidth) private var viewport
    @State private var feed = Feed()
    let rail: CatalogRail
    let width: CGFloat
    let open: (Card) -> Void

    var body: some View {
        let gutter = AkaruLayoutMetrics.gutter(width: width)

        VStack(alignment: .leading, spacing: 14) {
            if !feed.cards.isEmpty {
                Text(rail.title)
                    .font(AkaruTypography.font(size: 21, weight: .bold))
                    .padding(.horizontal, gutter)
                ScrollView(.horizontal) {
                    LazyHStack(alignment: .top, spacing: 8) {
                        ForEach(feed.cards, id: \.key) { card in
                            let appearance = session.settings?.appearance
                            let size = rail.kind == .continueWatching ? appearance?.continueWatchingCardSize : appearance?.mediaCardSize
                            let scale: CGFloat = size == .large ? 1.15 : size == .compact ? 0.85 : 1

                            Cover(card: card, width: (max(viewport, width) < 768 ? 200 : 250) * scale, open: open)
                        }
                    }
                    .padding(.horizontal, gutter)
                }
                .scrollIndicators(.hidden)
            }
        }
        .task { await feed.follow(rail.cards) }
    }
}

struct Recent: View {
    @Environment(Session.self) private var session
    @Environment(\.viewportWidth) private var viewport
    @State private var seriesTitles: [TitleKey: String] = [:]
    @State private var preparation: Task<Void, Never>?
    let episodes: [AkaruKit.EpisodeCard]
    let width: CGFloat

    var body: some View {
        if !episodes.isEmpty {
            let gutter = AkaruLayoutMetrics.gutter(width: width)
            let size = max(viewport, width) < 768 ? width - 2 * gutter : AkaruLayoutMetrics.episodeWidthForRail(width: width - 2 * gutter)

            Text("Aired Recently")
                .font(AkaruTypography.font(size: 21, weight: .bold))
                .padding(.horizontal, gutter)

            ScrollView(.horizontal) {
                LazyHStack(spacing: 12) {
                    ForEach(episodes, id: \.self) { episode in
                        let series = seriesTitles[episode.titleKey] ?? ""
                        let item = EpisodeItem(id: episode.hashValue, unseen: true, series: series, title: episode.title)

                        Art(request: Artwork(key: episode.titleKey, path: episode.thumbnail, slot: .still)) { image in
                            AkaruUI.EpisodeCard(episode: item, width: max(1, size),
                                hideSpoilerThumbnails: session.settings?.interface.content.hideSpoilers == true && session.settings?.interface.content.hideSpoilerThumbnails == true,
                                hideSpoilerTitles: session.settings?.interface.content.hideSpoilers == true && session.settings?.interface.content.hideSpoilerTitles == true,
                                artwork: image) {
                                preparation = Task { await session.play(key: episode.playKey, title: episode.title) }
                            }
                        }
                    }
                }
                .padding(.horizontal, gutter)
                .scrollTargetLayout()
            }
            .task(id: episodes.map(\.titleKey)) {
                for episode in episodes where seriesTitles[episode.titleKey] == nil {
                    let result = await session.catalog.catalogTitle(for: episode.titleKey)

                    guard !Task.isCancelled else { return }

                    seriesTitles[episode.titleKey] = result?.card().title
                }
            }
            .onDisappear { preparation?.cancel() }
            .scrollTargetBehavior(.viewAligned)
            .scrollIndicators(.hidden)
        }
    }
}
