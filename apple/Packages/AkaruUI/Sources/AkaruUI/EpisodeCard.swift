import SwiftUI

@MainActor
public struct WatchedEpisodeTreatment: View {
    private let highlighted: Bool

    public init(highlighted: Bool) {
        self.highlighted = highlighted
    }

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public var body: some View {
        Rectangle()
            .fill(Color(.sRGB, red: 62 / 255, green: 62 / 255, blue: 62 / 255, opacity: highlighted ? 0.04 : 0.22))
            .animation(
                AkaruMotion.resolving(AkaruMotion.fadeFastAnimation, reducedMotion: reduceMotion),
                value: highlighted
            )
    }
}

@MainActor
public struct WatchedLabel: View {
    public init() {}

    public var body: some View {
        Text("Watched")
            .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium))
            .foregroundStyle(Hues.green300)
            .lineLimit(1)
    }
}

@MainActor
public struct EpisodeCard: View {
    private let episode: EpisodeItem
    private let width: CGFloat
    private let isFocused: Bool
    private let isTitleEpisode: Bool
    private let dimWatched: Bool
    private let hideSpoilerThumbnails: Bool
    private let hideSpoilerTitles: Bool
    private let progressColor: Color?
    private let artwork: Image?
    private let onOpen: () -> Void

    public init(
        episode: EpisodeItem,
        width: CGFloat = 340,
        isFocused: Bool = false,
        isTitleEpisode: Bool = false,
        dimWatched: Bool = false,
        hideSpoilerThumbnails: Bool = false,
        hideSpoilerTitles: Bool = false,
        progressColor: Color? = nil,
        artwork: Image? = nil,
        onOpen: @escaping () -> Void = {}
    ) {
        self.episode = episode
        self.width = width
        self.isFocused = isFocused
        self.isTitleEpisode = isTitleEpisode
        self.dimWatched = dimWatched
        self.hideSpoilerThumbnails = hideSpoilerThumbnails
        self.hideSpoilerTitles = hideSpoilerTitles
        self.progressColor = progressColor
        self.artwork = artwork
        self.onOpen = onOpen
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isHovered = false
    @State private var isPressed = false

    private var highlighted: Bool {
        isHovered || isFocused
    }

    private var isMasked: Bool {
        episode.unseen && !dimWatched
    }

    private var hideArt: Bool {
        isMasked && hideSpoilerThumbnails
    }

    private var hideName: Bool {
        isMasked && hideSpoilerTitles
    }

    private var safeSeries: String {
        hideName && episode.anonymousSeries ? "Unwatched episode" : episode.series
    }

    private var shownTitle: String {
        hideName ? "" : episode.title
    }

    private var heading: String {
        isTitleEpisode && !shownTitle.isEmpty ? shownTitle : safeSeries
    }

    private var episodeLabel: String {
        if episode.season > 0 {
            "S\(episode.season) · E\(episode.episode)"
        } else {
            "Episode \(episode.episode)"
        }
    }

    public var body: some View {
        let imageHeight = width / AkaruTokens.episodeAspect
        let cardHeight = AkaruLayoutMetrics.episodeCardHeight(width: width)

        SwiftUI.Button(action: onOpen) {
            VStack(alignment: .leading, spacing: 0) {
                imageBox(imageHeight: imageHeight)
                    .overlay {
                        FocusRing(shown: isFocused, radius: AkaruTokens.radiusLg)
                    }

                captionBlock
                    .frame(height: AkaruTokens.episodeCaptionHeight, alignment: .topLeading)
            }
            .frame(width: width, height: cardHeight, alignment: .topLeading)
            .scaleEffect(reduceMotion ? 1 : (isPressed ? AkaruTokens.pressScaleButton : 1))
        }
        .buttonStyle(EpisodeCardButtonStyle(onPressedChange: { pressed in
            isPressed = pressed
        }))
        .akaruHover { hovered in
            isHovered = hovered
        }
        .accessibilityLabel(heading)
    }

    @ViewBuilder
    private func imageBox(imageHeight: CGFloat) -> some View {
        ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                .fill(theme.gray900)

            if hideArt {
                LinearGradient(
                    colors: [theme.gray700, theme.gray900],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )
                if !isHovered {
                    AkaruIconView(.lock, size: 23, tint: theme.foreground)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            } else if let artwork {
                artwork.resizable().scaledToFill()
                    .frame(width: width, height: imageHeight)
                    .clipped()
            } else if let thumbnailURL = episode.thumbnailURL {
                AsyncImage(url: thumbnailURL) { phase in
                    switch phase {
                    case .success(let image):
                        image
                            .resizable()
                            .scaledToFill()
                    case .empty, .failure:
                        fallbackArt
                    @unknown default:
                        fallbackArt
                    }
                }
                .frame(width: width, height: imageHeight)
                .scaleEffect(isHovered && !reduceMotion ? 1.02 : 1)
                .animation(
                    AkaruMotion.resolving(AkaruMotion.zoomAnimation, reducedMotion: reduceMotion),
                    value: isHovered
                )
            } else {
                fallbackArt
            }

            VStack(spacing: 0) {
                Spacer(minLength: 0)
                LinearGradient(
                    colors: [
                        Color(.sRGB, red: 12 / 255, green: 12 / 255, blue: 12 / 255, opacity: 0.5),
                        Color(.sRGB, red: 12 / 255, green: 12 / 255, blue: 12 / 255, opacity: 0),
                    ],
                    startPoint: .bottom,
                    endPoint: .top
                )
                .frame(height: imageHeight * 0.7)
            }
            .allowsHitTesting(false)

            ZStack {
                theme.gray950.opacity(dimWatched ? 0.12 : 0.6)
                AkaruIconView(.play, size: 48, tint: OverlayColors.light.opacity(0.5))
            }
            .opacity(isHovered ? 1 : 0)
            .animation(
                AkaruMotion.resolving(AkaruMotion.fadeFastAnimation, reducedMotion: reduceMotion),
                value: isHovered
            )
            .allowsHitTesting(false)

            if dimWatched {
                WatchedEpisodeTreatment(highlighted: highlighted)
            }

            if !episode.badge.isEmpty && !dimWatched {
                Text(episode.badge)
                    .font(AkaruTypography.badge)
                    .tracking(AkaruTypography.badgeTrackingPoints(for: AkaruTypography.textXs))
                    .foregroundStyle(theme.foreground)
                    .padding(.horizontal, 10)
                    .frame(height: AkaruTokens.badgeMd)
                    .background(theme.gray950.opacity(0.8), in: Capsule())
                    .overlay(Capsule().strokeBorder(theme.border, lineWidth: 1))
                    .padding(.top, 12)
                    .padding(.leading, 12)
            }

            if !episode.left.isEmpty {
                VStack(spacing: 0) {
                    Spacer(minLength: 0)
                    HStack {
                        Spacer(minLength: 0)
                        Text(episode.left)
                            .font(AkaruTypography.font(size: AkaruTypography.textSm))
                            .foregroundStyle(theme.muted)
                    }
                    .padding(.trailing, 12)
                    .padding(.bottom, 12)
                }
            }

            if episode.progress > 0 {
                VStack(spacing: 0) {
                    Spacer(minLength: 0)
                    progressStrip
                }
            }
        }
        .frame(width: width, height: imageHeight)
        .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))
    }

    private var fallbackArt: some View {
        ZStack {
            LinearGradient(
                colors: [theme.gray800, theme.gray900],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            AkaruIconView(.film, size: 28, tint: theme.muted)
        }
    }

    private var progressStrip: some View {
        let clamped = min(max(episode.progress, 0), 1)
        let barColor = progressColor ?? theme.brandText

        return GeometryReader { proxy in
            ZStack(alignment: .leading) {
                Rectangle()
                    .fill(theme.subtle)
                Rectangle()
                    .fill(barColor)
                    .frame(width: proxy.size.width * clamped)
            }
        }
        .frame(height: AkaruTokens.progressStrip)
    }

    private var captionBlock: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                Text(heading)
                    .font(AkaruTypography.font(size: AkaruTypography.textLg, weight: AkaruTypography.weightSemibold))
                    .foregroundStyle(theme.foreground)
                    .lineLimit(1)

                Spacer(minLength: 0)

                if dimWatched {
                    WatchedLabel()
                }
            }
            .frame(height: AkaruTypography.episodeTitleLineHeight)

            HStack(spacing: 0) {
                if episode.episode > 0 {
                    Text(episodeLabel)
                        .font(AkaruTypography.font(size: AkaruTypography.textXl, weight: AkaruTypography.weightMedium))
                        .foregroundStyle(theme.foreground)

                    if !episode.total.isEmpty {
                        Text(" / \(episode.total)")
                            .font(AkaruTypography.font(size: AkaruTypography.textXl, weight: AkaruTypography.weightMedium))
                            .foregroundStyle(theme.foreground.opacity(0.4))
                    }
                }

                if !isTitleEpisode && !shownTitle.isEmpty {
                    if episode.episode > 0 {
                        Spacer()
                            .frame(width: 10)
                    }
                    Text(shownTitle)
                        .font(AkaruTypography.font(size: episode.episode > 0 ? AkaruTypography.textSm : AkaruTypography.textBase))
                        .foregroundStyle(theme.muted)
                        .lineLimit(1)
                }

                Spacer(minLength: 0)

                if !episode.length.isEmpty {
                    Text(episode.length)
                        .font(AkaruTypography.font(size: AkaruTypography.textSm))
                        .foregroundStyle(theme.muted)
                }
            }
            .frame(height: AkaruTypography.episodeTitleLineHeight)
        }
        .padding(.top, 8)
    }
}

private struct EpisodeCardButtonStyle: ButtonStyle {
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
        EpisodeCard(
            episode: EpisodeItem(
                id: 1,
                series: "Frieren: Beyond Journey's End",
                season: 1,
                episode: 14,
                total: "28",
                length: "24m",
                badge: "On Plex",
                progress: 0.58,
                left: "10m left",
                title: "Privilege of the Young"
            ),
            width: 320
        )
        EpisodeCard(
            episode: EpisodeItem(
                id: 2,
                unseen: true,
                series: "Dungeon Meshi",
                episode: 15,
                total: "24",
                length: "24m",
                title: "Dryad"
            ),
            width: 320,
            isFocused: true,
            hideSpoilerThumbnails: true,
            hideSpoilerTitles: true
        )
    }
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
