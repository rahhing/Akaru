import SwiftUI

@MainActor
public struct EpisodeRow: View {
    private let item: EpisodeRowItem
    private let isFocused: Bool
    private let isSelected: Bool
    private let isFilm: Bool
    private let isStreaming: Bool
    private let hideSpoilerThumbnails: Bool
    private let hideSpoilerTitles: Bool
    private let hideSpoilerDescriptions: Bool
    private let isSpoilerRevealed: Bool
    private let thumbnailWidth: CGFloat
    private let thumbnailHeight: CGFloat
    private let onPlay: () -> Void
    private let onPlayFrom: (() -> Void)?
    private let onDownload: (() -> Void)?
    private let onInfo: (() -> Void)?
    private let onToggleSpoilerReveal: (() -> Void)?

    public init(
        item: EpisodeRowItem,
        isFocused: Bool = false,
        isSelected: Bool = false,
        isFilm: Bool = false,
        isStreaming: Bool = false,
        hideSpoilerThumbnails: Bool = false,
        hideSpoilerTitles: Bool = false,
        hideSpoilerDescriptions: Bool = false,
        isSpoilerRevealed: Bool = false,
        thumbnailWidth: CGFloat = 176,
        thumbnailHeight: CGFloat = 128,
        onPlay: @escaping () -> Void = {},
        onPlayFrom: (() -> Void)? = nil,
        onDownload: (() -> Void)? = nil,
        onInfo: (() -> Void)? = nil,
        onToggleSpoilerReveal: (() -> Void)? = nil
    ) {
        self.item = item
        self.isFocused = isFocused
        self.isSelected = isSelected
        self.isFilm = isFilm
        self.isStreaming = isStreaming
        self.hideSpoilerThumbnails = hideSpoilerThumbnails
        self.hideSpoilerTitles = hideSpoilerTitles
        self.hideSpoilerDescriptions = hideSpoilerDescriptions
        self.isSpoilerRevealed = isSpoilerRevealed
        self.thumbnailWidth = thumbnailWidth
        self.thumbnailHeight = thumbnailHeight
        self.onPlay = onPlay
        self.onPlayFrom = onPlayFrom
        self.onDownload = onDownload
        self.onInfo = onInfo
        self.onToggleSpoilerReveal = onToggleSpoilerReveal
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isHovered = false

    private var canPlay: Bool {
        item.playable || isStreaming
    }

    private var highlighted: Bool {
        isHovered || isFocused
    }

    private var isProtectedEpisode: Bool {
        !isFilm && !item.watched && (hideSpoilerTitles || hideSpoilerThumbnails || hideSpoilerDescriptions)
    }

    private var isMasked: Bool {
        isProtectedEpisode && !isSpoilerRevealed
    }

    private var hideArt: Bool {
        isMasked && hideSpoilerThumbnails
    }

    private var hideName: Bool {
        isMasked && hideSpoilerTitles
    }

    private var identity: String {
        if !item.label.isEmpty {
            item.label
        } else if item.number > 0 {
            "Episode \(item.number)"
        } else {
            "Episode"
        }
    }

    private var displayedTitle: String {
        if hideName {
            item.label.isEmpty ? identity : "Title hidden"
        } else {
            item.title
        }
    }

    public var body: some View {
        let canDownload = item.playable || item.transfer.phase != .idle
        let hasChoices = !item.sources.isEmpty || isStreaming

        HStack(alignment: .center, spacing: 12) {
            thumbnailButton

            detailsColumn
                .frame(height: thumbnailHeight, alignment: .topLeading)

            if isFilm {
                HStack(spacing: 5) {
                    if !item.summary.isEmpty, let onInfo {
                        AkaruIconButton(
                            icon: .noticeInfo,
                            accessibilityLabel: "Movie information",
                            intent: .graySubtle,
                            size: .sm,
                            action: onInfo
                        )
                    }
                    if canDownload, let onDownload {
                        DownloadButton(status: item.transfer, accessibilityLabel: "Download movie", action: onDownload)
                    }
                    if hasChoices, let onPlayFrom {
                        AkaruIconButton(
                            icon: .ellipsis,
                            accessibilityLabel: "Play from",
                            intent: .graySubtle,
                            size: .sm,
                            action: onPlayFrom
                        )
                    }
                }
            } else {
                VStack(alignment: .center, spacing: 2) {
                    if !item.summary.isEmpty, let onInfo {
                        AkaruIconButton(
                            icon: .noticeInfo,
                            accessibilityLabel: "Episode information",
                            intent: .grayBasic,
                            size: .sm,
                            action: onInfo
                        )
                    }
                    if hasChoices, let onPlayFrom {
                        AkaruIconButton(
                            icon: .ellipsis,
                            accessibilityLabel: "Play from",
                            intent: .grayBasic,
                            size: .sm,
                            action: onPlayFrom
                        )
                    }
                    if canDownload, let onDownload {
                        DownloadButton(status: item.transfer, accessibilityLabel: "Download episode", action: onDownload)
                    }
                    Spacer(minLength: 0)
                }
                .frame(width: AkaruTokens.buttonSm, height: thumbnailHeight)
            }
        }
        .padding(.vertical, 6)
        .padding(.horizontal, 12)
        .frame(height: thumbnailHeight + 24)
        .background(
            RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous)
                .fill(item.watched && highlighted ? theme.ink.opacity(0.055) : .clear)
        )
        .overlay {
            if isSelected {
                RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous)
                    .strokeBorder(theme.brandText, lineWidth: 1)
            }
        }
        .overlay {
            FocusRing(shown: isFocused, radius: AkaruTokens.radius)
        }
        .opacity(item.watched && !highlighted ? 0.25 : 1)
        .animation(
            AkaruMotion.resolving(AkaruMotion.fadeFastAnimation, reducedMotion: reduceMotion),
            value: highlighted
        )
        .akaruHover { hovered in
            isHovered = hovered
        }
    }

    private var thumbnailButton: some View {
        let thumbHeight = thumbnailWidth * 9 / 16

        return SwiftUI.Button {
            if canPlay {
                onPlay()
            }
        } label: {
            ZStack {
                RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous)
                    .fill(theme.gray900)

                if !hideArt, let thumbnailURL = item.thumbnailURL {
                    AsyncImage(url: thumbnailURL) { phase in
                        switch phase {
                        case .success(let image):
                            image
                                .resizable()
                                .scaledToFill()
                        case .empty, .failure:
                            thumbnailPlaceholder
                        @unknown default:
                            thumbnailPlaceholder
                        }
                    }
                    .frame(width: thumbnailWidth, height: thumbHeight)
                    .scaleEffect(highlighted && !reduceMotion ? 1.045 : 1)
                    .animation(
                        AkaruMotion.resolving(AkaruMotion.zoomAnimation, reducedMotion: reduceMotion),
                        value: highlighted
                    )
                } else {
                    thumbnailPlaceholder
                }

                if item.watched {
                    WatchedEpisodeTreatment(highlighted: highlighted)
                }

                if highlighted && canPlay && !hideArt {
                    ZStack {
                        theme.gray950.opacity(0.45)
                        AkaruIconView(.play, size: 28, tint: OverlayColors.light.opacity(0.85))
                    }
                }

                if item.progress > 0 {
                    VStack(spacing: 0) {
                        Spacer(minLength: 0)
                        progressStrip
                    }
                }
            }
            .frame(width: thumbnailWidth, height: thumbHeight)
            .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous))
        }
        .buttonStyle(.plain)
        .disabled(!canPlay)
    }

    private var thumbnailPlaceholder: some View {
        VStack(spacing: 7) {
            AkaruIconView(hideArt ? .lock : .film, size: 20, tint: theme.muted)
            Text(hideArt ? "Still hidden" : isFilm ? "No movie artwork" : "No still available")
                .font(AkaruTypography.font(size: AkaruTypography.textXs))
                .foregroundStyle(theme.mutedHighlight)
                .lineLimit(1)
        }
    }

    private var progressStrip: some View {
        let clamped = min(max(item.progress, 0), 1)
        return GeometryReader { proxy in
            ZStack(alignment: .leading) {
                Rectangle()
                    .fill(theme.subtle)
                Rectangle()
                    .fill(theme.brandText)
                    .frame(width: proxy.size.width * clamped)
            }
        }
        .frame(height: AkaruTokens.progressStrip)
    }

    private var detailsColumn: some View {
        VStack(alignment: .leading, spacing: 3) {
            if !item.label.isEmpty || item.isFiller {
                HStack(spacing: 8) {
                    if !item.label.isEmpty {
                        Text(item.label)
                            .font(AkaruTypography.font(size: AkaruTypography.textSm))
                            .foregroundStyle(theme.foreground)
                            .lineLimit(1)
                    }
                    if item.isFiller {
                        SoftBadge(
                            "Filler",
                            tone: .custom(foreground: Hues.orange300, border: Hues.orange500),
                            size: .sm
                        )
                    }
                    if !item.length.isEmpty {
                        Text(item.length)
                            .font(AkaruTypography.font(size: AkaruTypography.textXs))
                            .foregroundStyle(theme.muted)
                    }
                    if item.watched {
                        WatchedLabel()
                    }
                }
                .frame(height: 18)
            }

            HStack(spacing: 8) {
                Text(displayedTitle)
                    .font(AkaruTypography.font(size: AkaruTypography.textBase, weight: AkaruTypography.weightMedium))
                    .foregroundStyle(theme.ink.opacity(0.9))
                    .lineLimit(1)

                Spacer(minLength: 0)

                if item.watched && item.label.isEmpty {
                    WatchedLabel()
                }

                if isProtectedEpisode, let onToggleSpoilerReveal {
                    AkaruButton(
                        isMasked ? "Reveal" : "Hide",
                        intent: .graySubtle,
                        size: .xs,
                        action: onToggleSpoilerReveal
                    )
                }
            }
            .frame(height: isProtectedEpisode ? AkaruTokens.buttonXs : 23)

            if !item.summary.isEmpty && !(isMasked && hideSpoilerDescriptions) {
                Text(item.summary)
                    .font(AkaruTypography.font(size: AkaruTypography.textSm))
                    .foregroundStyle(theme.mutedHighlight)
                    .lineLimit(item.file.isEmpty ? 2 : 1)
                    .multilineTextAlignment(.leading)
            }

            if !item.file.isEmpty && !hideName {
                Text(item.file)
                    .font(AkaruTypography.font(size: AkaruTypography.textXs))
                    .foregroundStyle(theme.muted)
                    .lineLimit(1)
            }

            if !item.sources.isEmpty || (item.label.isEmpty && !item.length.isEmpty) {
                HStack(spacing: 6) {
                    if let primarySource = item.sources.first {
                        let sourceText = item.sources.count > 1
                            ? "\(primarySource) +\(item.sources.count - 1)"
                            : primarySource
                        Text(sourceText)
                            .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium))
                            .foregroundStyle(Hues.blue300)
                            .lineLimit(1)
                    }
                    if item.label.isEmpty && !item.length.isEmpty {
                        Text(item.length)
                            .font(AkaruTypography.font(size: AkaruTypography.textXs))
                            .foregroundStyle(theme.muted)
                    }
                }
                .frame(height: 18)
            }
        }
    }
}

#Preview {
    VStack(spacing: 8) {
        EpisodeRow(
            item: EpisodeRowItem(
                key: 1,
                number: 1,
                label: "Episode 1",
                title: "The Journey's End",
                summary: "After a ten-year quest to defeat the Demon King, Frieren parts ways with her party.",
                file: "Frieren - 01 [1080p].mkv",
                length: "24m",
                progress: 0.45,
                sources: ["Local", "Jellyfin"],
                transfer: DownloadStatus(phase: .running, fraction: 0.72)
            ),
            isSelected: true,
            onPlay: {},
            onPlayFrom: {},
            onDownload: {},
            onInfo: {}
        )
        EpisodeRow(
            item: EpisodeRowItem(
                key: 2,
                number: 2,
                label: "Episode 2",
                title: "It Didn't Have to Be Magic",
                summary: "Frieren visits Heiter and agrees to take on Fern as an apprentice.",
                length: "24m",
                watched: true,
                sources: ["Plex"]
            ),
            onPlay: {},
            onPlayFrom: {},
            onDownload: {},
            onInfo: {}
        )
    }
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
