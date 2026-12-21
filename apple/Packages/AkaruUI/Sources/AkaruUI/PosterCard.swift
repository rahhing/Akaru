import SwiftUI

@MainActor
public struct ConcealedCard: View {
    public init() {}

    @Environment(\.akaruTheme) private var theme

    public var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous)
                .fill(theme.gray900)
            Text("Hidden")
                .font(AkaruTypography.font(size: AkaruTypography.textBase))
                .foregroundStyle(theme.muted)
        }
    }
}

@MainActor
public struct PosterCard: View {
    private let poster: PosterItem
    private let width: CGFloat
    private let isFocused: Bool
    private let isConcealed: Bool
    private let showDateIcon: Bool
    private let listBadges: Bool
    private let scoreStyle: PosterScoreStyle
    private let progressColor: Color?
    private let emptyIcon: AkaruIcon?
    private let artwork: Image?
    private let onOpen: () -> Void

    public init(
        poster: PosterItem,
        width: CGFloat = AkaruTokens.posterWidthWide,
        isFocused: Bool = false,
        isConcealed: Bool = false,
        showDateIcon: Bool = true,
        listBadges: Bool = true,
        scoreStyle: PosterScoreStyle = .audience,
        progressColor: Color? = nil,
        emptyIcon: AkaruIcon? = .film,
        artwork: Image? = nil,
        onOpen: @escaping () -> Void = {}
    ) {
        self.poster = poster
        self.width = width
        self.isFocused = isFocused
        self.isConcealed = isConcealed
        self.showDateIcon = showDateIcon
        self.listBadges = listBadges
        self.scoreStyle = scoreStyle
        self.progressColor = progressColor
        self.emptyIcon = emptyIcon
        self.artwork = artwork
        self.onOpen = onOpen
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isHovered = false
    @State private var isPressed = false

    public var body: some View {
        let posterHeight = AkaruLayoutMetrics.posterBodyHeight(width: width)
        let cardHeight = AkaruLayoutMetrics.posterCardHeight(width: width)

        Group {
            if isConcealed {
                ConcealedCard()
                    .frame(width: width, height: cardHeight)
            } else {
                SwiftUI.Button(action: onOpen) {
                    VStack(alignment: .leading, spacing: 0) {
                        posterBody(posterHeight: posterHeight)
                            .overlay {
                                FocusRing(shown: isFocused, radius: AkaruTokens.radius)
                            }

                        captionBlock
                            .frame(height: AkaruTokens.posterCaptionHeight, alignment: .topLeading)
                    }
                    .frame(width: width, height: cardHeight, alignment: .topLeading)
                    .scaleEffect(
                        reduceMotion ? 1 : (isPressed ? AkaruTokens.pressScaleButton : 1)
                    )
                }
                .buttonStyle(PosterCardButtonStyle(onPressedChange: { pressed in
                    isPressed = pressed
                }))
                .akaruHover { hovered in
                    isHovered = hovered
                }
                .accessibilityLabel(poster.title)
                .accessibilityHint(poster.statusLabel)
            }
        }
    }

    @ViewBuilder
    private func posterBody(posterHeight: CGFloat) -> some View {
        ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous)
                .fill(theme.gray900)

            artworkLayer(posterHeight: posterHeight)

            LinearGradient(
                colors: [
                    Color(.sRGB, red: 12 / 255, green: 12 / 255, blue: 12 / 255, opacity: 0.9),
                    Color(.sRGB, red: 12 / 255, green: 12 / 255, blue: 12 / 255, opacity: 0),
                ],
                startPoint: .bottom,
                endPoint: .center
            )
            .allowsHitTesting(false)

            if listBadges && poster.progress > 0 {
                progressStrip
            }

            if !poster.statusLabel.isEmpty {
                StatusPill(poster.statusLabel)
                    .padding(.top, 8)
                    .padding(.leading, 8)
            } else if poster.library {
                libraryBadge
                    .padding(.top, 8)
                    .padding(.leading, 8)
            }

            if poster.releasing {
                VStack {
                    HStack {
                        Spacer(minLength: 0)
                        AiringBadge(releasing: true)
                    }
                    Spacer(minLength: 0)
                }
                .padding(8)
            }

            bottomBadgesOverlay
        }
        .frame(width: width, height: posterHeight)
        .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous))
    }

    @ViewBuilder
    private func artworkLayer(posterHeight: CGFloat) -> some View {
        if let artwork {
            artwork.resizable().scaledToFill()
                .frame(width: width, height: posterHeight)
                .clipped()
        } else if let coverURL = poster.coverURL {
            AsyncImage(url: coverURL) { phase in
                switch phase {
                case .success(let image):
                    image
                        .resizable()
                        .scaledToFill()
                case .empty, .failure:
                    emptyArtworkView
                @unknown default:
                    emptyArtworkView
                }
            }
            .frame(width: width, height: posterHeight)
            .scaleEffect(isHovered && !reduceMotion ? AkaruTokens.posterZoom : 1)
            .animation(
                AkaruMotion.resolving(AkaruMotion.zoomAnimation, reducedMotion: reduceMotion),
                value: isHovered
            )
        } else {
            emptyArtworkView
                .frame(width: width, height: posterHeight)
        }
    }

    @ViewBuilder
    private var emptyArtworkView: some View {
        if let emptyIcon {
            ZStack {
                LinearGradient(
                    colors: [theme.gray800, theme.gray900],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )
                AkaruIconView(emptyIcon, size: min(42, width / 4), tint: theme.muted)
            }
        } else {
            theme.gray900
        }
    }

    private var libraryBadge: some View {
        AkaruIconView(.libraryBadge, size: 16, tint: Hues.amber950)
            .frame(width: AkaruTokens.badgeXl, height: AkaruTokens.badgeXl)
            .background(Hues.amber600.opacity(0.8), in: Circle())
    }

    private var progressStrip: some View {
        let clamped = min(max(poster.progress, 0), 1)
        let barColor = progressColor ?? theme.brandText

        return GeometryReader { proxy in
            ZStack(alignment: .leading) {
                Rectangle()
                    .fill(theme.gray700)
                Rectangle()
                    .fill(barColor)
                    .frame(width: proxy.size.width * clamped)
            }
        }
        .frame(height: AkaruTokens.progressStrip)
    }

    private var bottomBadgesOverlay: some View {
        VStack(alignment: .leading, spacing: 4) {
            Spacer(minLength: 0)
            if let unwatchedCount = poster.unwatchedCount, unwatchedCount > 0 {
                SoftBadge("\(unwatchedCount)", tone: .primary, size: .sm)
                    .padding(.leading, 8)
            }
            HStack(alignment: .bottom, spacing: 8) {
                if listBadges && !poster.progressText.isEmpty {
                    Text(poster.progressText)
                        .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightSemibold))
                        .foregroundStyle(OverlayColors.light)
                        .padding(.leading, 9)
                        .padding(.bottom, 8)
                }

                Spacer(minLength: 0)

                if listBadges && poster.score > 0 {
                    scoreBadgeView
                }
            }
        }
    }

    @ViewBuilder
    private var scoreBadgeView: some View {
        switch scoreStyle {
        case .audience:
            AudienceScore(score: poster.score, text: poster.scoreText)
                .padding(.trailing, 8)
                .padding(.bottom, 8)
        case .userPill:
            ScoreBadge(score: poster.score, text: poster.scoreText, cardCorner: false)
                .padding(.trailing, 8)
                .padding(.bottom, 8)
        case .userCardCorner:
            ScoreBadge(score: poster.score, text: poster.scoreText, cardCorner: true)
        }
    }

    private var captionBlock: some View {
        VStack(alignment: .leading, spacing: AkaruTokens.posterCaptionGap) {
            Text(poster.title)
                .font(AkaruTypography.cardTitle)
                .foregroundStyle(theme.foreground)
                .lineLimit(2)
                .multilineTextAlignment(.leading)
                .frame(height: 2 * AkaruTypography.posterTitleLineHeight, alignment: .topLeading)

            if !poster.season.isEmpty {
                HStack(spacing: 4) {
                    if showDateIcon {
                        AkaruIconView(.schedule, size: 14, tint: theme.muted)
                    }
                    Text(poster.season)
                        .font(AkaruTypography.font(size: AkaruTypography.textSm))
                        .foregroundStyle(theme.muted)
                        .lineLimit(1)
                }
                .frame(height: 20)
            }
        }
        .padding(.top, AkaruTokens.posterCaptionTop)
    }
}

private struct PosterCardButtonStyle: ButtonStyle {
    let onPressedChange: (Bool) -> Void

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .onChange(of: configuration.isPressed) { _, newValue in
                onPressedChange(newValue)
            }
    }
}

#Preview {
    HStack(spacing: 16) {
        PosterCard(
            poster: PosterItem(
                id: 1,
                title: "Frieren: Beyond Journey's End",
                season: "Fall 2023",
                score: 91,
                scoreText: "9.1",
                releasing: true,
                progress: 0.65,
                progressText: "18/28"
            ),
            width: 200,
            scoreStyle: .userCardCorner
        )
        PosterCard(
            poster: PosterItem(
                id: 2,
                title: "Dungeon Meshi",
                season: "Winter 2024",
                score: 86,
                scoreText: "8.6",
                progress: 0.4,
                progressText: "10/24",
                library: true
            ),
            width: 200,
            isFocused: true,
            scoreStyle: .audience
        )
        PosterCard(
            poster: PosterItem(
                id: 3,
                title: "Hidden Entry",
                season: "Spring 2024"
            ),
            width: 200,
            isConcealed: true
        )
    }
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
