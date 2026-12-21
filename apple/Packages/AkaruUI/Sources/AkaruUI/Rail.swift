import SwiftUI

@MainActor
public struct RailDots: View {
    private let count: Int
    private let current: Int
    private let onSelect: (Int) -> Void

    public init(
        count: Int,
        current: Int,
        onSelect: @escaping (Int) -> Void
    ) {
        self.count = count
        self.current = current
        self.onSelect = onSelect
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var hoveredIndex: Int?

    public var body: some View {
        HStack(spacing: 0) {
            ForEach(0..<count, id: \.self) { index in
                let isCurrent = index == current
                let isHovered = hoveredIndex == index
                let dotSize = isHovered ? AkaruTokens.dotBarHover : AkaruTokens.dotBar

                SwiftUI.Button {
                    onSelect(index)
                } label: {
                    Circle()
                        .fill(isCurrent ? OverlayColors.light : theme.gray600.opacity(0.5))
                        .frame(width: dotSize, height: dotSize)
                        .frame(width: AkaruTokens.dotHit, height: AkaruTokens.dotHit)
                        .animation(
                            AkaruMotion.resolving(AkaruMotion.dotsAnimation, reducedMotion: reduceMotion),
                            value: isHovered
                        )
                        .animation(
                            AkaruMotion.resolving(AkaruMotion.dotsAnimation, reducedMotion: reduceMotion),
                            value: current
                        )
                }
                .buttonStyle(.plain)
                .akaruHover { hovered in
                    hoveredIndex = hovered ? index : (hoveredIndex == index ? nil : hoveredIndex)
                }
                .accessibilityLabel("Page \(index + 1)")
            }
        }
    }
}

@MainActor
public struct RailSection<Content: View>: View {
    private let title: String
    private let count: String?
    private let itemCount: Int
    private let currentPage: Int
    private let pageCount: Int
    private let emptyMessage: String?
    private let onSelectPage: ((Int) -> Void)?
    private let content: () -> Content

    public init(
        title: String,
        count: String? = nil,
        itemCount: Int = 0,
        currentPage: Int = 0,
        pageCount: Int = 1,
        emptyMessage: String? = nil,
        onSelectPage: ((Int) -> Void)? = nil,
        @ViewBuilder content: @escaping () -> Content
    ) {
        self.title = title
        self.count = count
        self.itemCount = itemCount
        self.currentPage = currentPage
        self.pageCount = pageCount
        self.emptyMessage = emptyMessage
        self.onSelectPage = onSelectPage
        self.content = content
    }

    @Environment(\.akaruTheme) private var theme

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionHeader(title, count: count) {
                if pageCount > 1, let onSelectPage {
                    if pageCount <= 30 {
                        RailDots(count: pageCount, current: currentPage, onSelect: onSelectPage)
                    } else {
                        HStack(spacing: 8) {
                            AkaruIconButton(
                                icon: .chevronLeft,
                                accessibilityLabel: "Previous page",
                                intent: .grayOutline,
                                size: .sm,
                                isEnabled: currentPage > 0
                            ) {
                                onSelectPage(max(0, currentPage - 1))
                            }
                            AkaruIconButton(
                                icon: .chevronRight,
                                accessibilityLabel: "Next page",
                                intent: .grayOutline,
                                size: .sm,
                                isEnabled: currentPage + 1 < pageCount
                            ) {
                                onSelectPage(min(pageCount - 1, currentPage + 1))
                            }
                        }
                    }
                }
            }

            if itemCount == 0, let emptyMessage, !emptyMessage.isEmpty {
                Text(emptyMessage)
                    .font(AkaruTypography.font(size: AkaruTypography.textSm))
                    .foregroundStyle(theme.muted)
                    .padding(.vertical, 8)
            } else {
                content()
            }
        }
    }
}

@MainActor
public struct PosterRail: View {
    private let title: String
    private let count: String?
    private let posters: [PosterItem]
    private let cardWidth: CGFloat
    private let showDateIcon: Bool
    private let listBadges: Bool
    private let scoreStyle: PosterScoreStyle
    private let focusedID: Int?
    private let emptyMessage: String?
    private let onOpen: (PosterItem) -> Void

    public init(
        title: String,
        count: String? = nil,
        posters: [PosterItem],
        cardWidth: CGFloat = AkaruTokens.posterWidthWide,
        showDateIcon: Bool = true,
        listBadges: Bool = true,
        scoreStyle: PosterScoreStyle = .audience,
        focusedID: Int? = nil,
        emptyMessage: String? = nil,
        onOpen: @escaping (PosterItem) -> Void = { _ in }
    ) {
        self.title = title
        self.count = count
        self.posters = posters
        self.cardWidth = cardWidth
        self.showDateIcon = showDateIcon
        self.listBadges = listBadges
        self.scoreStyle = scoreStyle
        self.focusedID = focusedID
        self.emptyMessage = emptyMessage
        self.onOpen = onOpen
    }

    @State private var currentPage = 0

    public var body: some View {
        let spacing = 2 * AkaruTokens.posterMargin
        let estimatedPages = max(1, posters.count)

        ScrollViewReader { proxy in
            RailSection(
                title: title,
                count: count,
                itemCount: posters.count,
                currentPage: currentPage,
                pageCount: estimatedPages,
                emptyMessage: emptyMessage,
                onSelectPage: { page in
                    currentPage = page
                    if posters.indices.contains(page) {
                        withAnimation(AkaruMotion.fadeFastAnimation) {
                            proxy.scrollTo(posters[page].id, anchor: .leading)
                        }
                    }
                }
            ) {
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(spacing: spacing) {
                        ForEach(posters) { poster in
                            PosterCard(
                                poster: poster,
                                width: cardWidth,
                                isFocused: focusedID == poster.id,
                                showDateIcon: showDateIcon,
                                listBadges: listBadges,
                                scoreStyle: scoreStyle
                            ) {
                                onOpen(poster)
                            }
                            .id(poster.id)
                        }
                    }
                    .padding(4)
                }
            }
        }
    }
}

@MainActor
public struct EpisodeRail: View {
    private let title: String
    private let count: String?
    private let episodes: [EpisodeItem]
    private let cardWidth: CGFloat
    private let isTitleEpisodes: Bool
    private let dimWatched: Bool
    private let focusedID: Int?
    private let emptyMessage: String?
    private let onOpen: (EpisodeItem) -> Void

    public init(
        title: String,
        count: String? = nil,
        episodes: [EpisodeItem],
        cardWidth: CGFloat = 340,
        isTitleEpisodes: Bool = false,
        dimWatched: Bool = false,
        focusedID: Int? = nil,
        emptyMessage: String? = nil,
        onOpen: @escaping (EpisodeItem) -> Void = { _ in }
    ) {
        self.title = title
        self.count = count
        self.episodes = episodes
        self.cardWidth = cardWidth
        self.isTitleEpisodes = isTitleEpisodes
        self.dimWatched = dimWatched
        self.focusedID = focusedID
        self.emptyMessage = emptyMessage
        self.onOpen = onOpen
    }

    @State private var currentPage = 0

    public var body: some View {
        let estimatedPages = max(1, episodes.count)

        ScrollViewReader { proxy in
            RailSection(
                title: title,
                count: count,
                itemCount: episodes.count,
                currentPage: currentPage,
                pageCount: estimatedPages,
                emptyMessage: emptyMessage,
                onSelectPage: { page in
                    currentPage = page
                    if episodes.indices.contains(page) {
                        withAnimation(AkaruMotion.fadeFastAnimation) {
                            proxy.scrollTo(episodes[page].id, anchor: .leading)
                        }
                    }
                }
            ) {
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(spacing: AkaruTokens.episodeGap) {
                        ForEach(episodes) { episode in
                            EpisodeCard(
                                episode: episode,
                                width: cardWidth,
                                isFocused: focusedID == episode.id,
                                isTitleEpisode: isTitleEpisodes,
                                dimWatched: dimWatched
                            ) {
                                onOpen(episode)
                            }
                            .id(episode.id)
                        }
                    }
                    .padding(4)
                }
            }
        }
    }
}

#Preview {
    VStack(spacing: AkaruTokens.sectionGap) {
        EpisodeRail(
            title: "Continue Watching",
            episodes: [
                EpisodeItem(
                    id: 1,
                    series: "Frieren: Beyond Journey's End",
                    season: 1,
                    episode: 14,
                    total: "28",
                    length: "24m",
                    badge: "On Plex",
                    progress: 0.6,
                    left: "10m left",
                    title: "Privilege of the Young"
                ),
                EpisodeItem(
                    id: 2,
                    series: "Dungeon Meshi",
                    season: 1,
                    episode: 12,
                    total: "24",
                    length: "24m",
                    badge: "Local",
                    progress: 0.25,
                    left: "18m left",
                    title: "Red Dragon"
                ),
            ]
        )

        PosterRail(
            title: "Trending Right Now",
            posters: [
                PosterItem(id: 1, title: "Frieren", season: "Fall 2023", score: 91, scoreText: "9.1", releasing: true),
                PosterItem(id: 2, title: "Dungeon Meshi", season: "Winter 2024", score: 86, scoreText: "8.6"),
                PosterItem(id: 3, title: "Apothecary Diaries", season: "Fall 2023", score: 89, scoreText: "8.9"),
            ],
            cardWidth: 180
        )
    }
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
