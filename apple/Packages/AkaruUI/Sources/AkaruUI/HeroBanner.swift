import SwiftUI

public struct HeroArtwork {
    public let cover: Image?
    public let backdrop: Image?

    public init(cover: Image? = nil, backdrop: Image? = nil) {
        self.cover = cover
        self.backdrop = backdrop
    }
}

@MainActor
public struct HeroBanner: View {
    private let slides: [HeroSlide]
    @Binding private var currentIndex: Int
    private let eyebrow: String?
    private let editorial: Bool
    private let topInset: CGFloat
    private let previewLabel: String
    private let autoRotate: Bool
    private let isPreviewFocused: Bool
    private let onOpen: (HeroSlide) -> Void
    private let onPreview: (HeroSlide) -> Void
    private let artwork: (HeroSlide) -> HeroArtwork

    public init(
        slides: [HeroSlide],
        currentIndex: Binding<Int>,
        eyebrow: String? = nil,
        editorial: Bool = false,
        topInset: CGFloat = 0,
        previewLabel: String = "Preview",
        autoRotate: Bool = true,
        isPreviewFocused: Bool = false,
        onOpen: @escaping (HeroSlide) -> Void = { _ in },
        onPreview: @escaping (HeroSlide) -> Void = { _ in },
        artwork: @escaping (HeroSlide) -> HeroArtwork = { _ in HeroArtwork() }
    ) {
        self.slides = slides
        self._currentIndex = currentIndex
        self.eyebrow = eyebrow
        self.editorial = editorial
        self.topInset = topInset
        self.previewLabel = previewLabel
        self.autoRotate = autoRotate
        self.isPreviewFocused = isPreviewFocused
        self.onOpen = onOpen
        self.onPreview = onPreview
        self.artwork = artwork
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isHovered = false
    @State private var hoveredDashIndex: Int?
    @State private var measuredWidth: CGFloat?

    private var isCompact: Bool {
        measuredWidth.map { $0 < AkaruTokens.heroCompactBreakpoint } ?? false
    }

    private var safeIndex: Int {
        guard !slides.isEmpty else { return 0 }
        return min(max(currentIndex, 0), slides.count - 1)
    }

    private var dashCount: Int {
        min(slides.count, 12)
    }

    private var activeSlide: HeroSlide? {
        guard slides.indices.contains(safeIndex) else { return nil }
        return slides[safeIndex]
    }

    public var body: some View {
        Group {
            if isCompact {
                compactBody
            } else {
                regularBody
            }
        }
        .frame(maxWidth: .infinity)
        .onGeometryChange(for: CGFloat.self) { proxy in
            proxy.size.width
        } action: { width in
            measuredWidth = width
        }
        .background(theme.background)
        .akaruHover { hovered in
            isHovered = hovered
        }
        .task(id: rotationTriggerKey) {
            guard autoRotate, dashCount > 1, !isHovered, !reduceMotion else { return }
            try? await Task.sleep(for: .seconds(AkaruMotion.heroInterval))
            guard !Task.isCancelled else { return }
            advance(to: (safeIndex + 1) % dashCount)
        }
    }

    @ViewBuilder
    private var compactBody: some View {
        if let slide = activeSlide {
            let width = measuredWidth ?? AkaruTokens.heroCompactBreakpoint
            let gutter = min(AkaruLayoutMetrics.gutter(width: width), 16)
            let coverWidth = AkaruTokens.heroCompactCoverWidth

            VStack(spacing: 18) {
                VStack(spacing: 16) {
                    coverButton(for: slide, width: coverWidth, height: coverWidth * 14 / 9)
                    compactMetadata(for: slide)
                }
                .id(slide.id)
                .transition(reduceMotion ? .opacity : .opacity.combined(with: .offset(x: 22)))

                if dashCount > 1 {
                    dashRow
                }
            }
            .padding(.horizontal, gutter)
            .padding(.top, AkaruTokens.heroCompactTop + topInset)
            .padding(.bottom, 24)
            .frame(maxWidth: .infinity)
            .background {
                GeometryReader { proxy in
                    backdropLayer(for: slide, width: proxy.size.width, height: proxy.size.height)
                }
            }
            .clipped()
        }
    }

    private func compactMetadata(for slide: HeroSlide) -> some View {
        VStack(spacing: 10) {
            if let eyebrow, !eyebrow.isEmpty {
                Text(eyebrow)
                    .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightSemibold))
                    .foregroundStyle(theme.brandText)
                    .lineLimit(1)
            }

            Text(slide.title)
                .font(AkaruTypography.font(size: AkaruTypography.text3xl, weight: editorial ? AkaruTypography.weightSemibold : AkaruTypography.weightRegular))
                .foregroundStyle(theme.ink)
                .multilineTextAlignment(.center)
                .lineLimit(3)
                .minimumScaleFactor(0.8)
                .fixedSize(horizontal: false, vertical: true)

            if !slide.genres.isEmpty {
                Text(slide.genres.prefix(3).joined(separator: "  ·  "))
                    .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightSemibold))
                    .foregroundStyle(theme.foreground)
                    .multilineTextAlignment(.center)
            }

            if slide.score > 0 || slide.releasing || !slide.episodes.isEmpty {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 14) {
                        scoreBadge(for: slide)
                        releasingLabel(for: slide)
                        episodesLabel(for: slide)
                    }
                    VStack(spacing: 8) {
                        HStack(spacing: 14) {
                            scoreBadge(for: slide)
                            releasingLabel(for: slide)
                        }
                        episodesLabel(for: slide)
                    }
                }
            }

            if !slide.synopsis.isEmpty {
                Text(slide.synopsis)
                    .font(AkaruTypography.font(size: AkaruTypography.textSm))
                    .foregroundStyle(editorial ? theme.ink.opacity(0.82) : theme.foreground)
                    .multilineTextAlignment(.center)
                    .lineLimit(3)
                    .frame(maxWidth: AkaruTokens.heroSynopsisMax)
            }

            if !previewLabel.isEmpty {
                PillButton(previewLabel, outline: !editorial, isFocused: isPreviewFocused, size: editorial ? .md : .sm) {
                    onPreview(slide)
                }
                .padding(.top, 4)
            }
        }
    }

    @ViewBuilder
    private func scoreBadge(for slide: HeroSlide) -> some View {
        if slide.score > 0 {
            AudienceScore(score: slide.score, text: slide.scoreText)
        }
    }

    @ViewBuilder
    private func releasingLabel(for slide: HeroSlide) -> some View {
        if slide.releasing {
            HStack(spacing: 6) {
                AkaruIconView(.signalTower, size: 16, tint: theme.brand200)
                Text("Releasing now")
                    .font(AkaruTypography.font(size: AkaruTypography.textBase))
                    .foregroundStyle(theme.brand200)
                    .fixedSize()
            }
        }
    }

    @ViewBuilder
    private func episodesLabel(for slide: HeroSlide) -> some View {
        if !slide.episodes.isEmpty {
            Text(slide.episodes)
                .font(AkaruTypography.font(size: AkaruTypography.textBase, weight: AkaruTypography.weightMedium))
                .foregroundStyle(theme.foreground)
                .fixedSize()
        }
    }

    private var regularBody: some View {
        GeometryReader { proxy in
            let width = proxy.size.width
            let height = max(proxy.size.height, AkaruTokens.heroContainerHeight)
            let isNarrow = width < 520
            let gutter = isNarrow ? min(AkaruLayoutMetrics.gutter(width: width), 16) : AkaruLayoutMetrics.gutter(width: width)
            let baseCoverWidth: CGFloat = editorial
                ? min(max(width * 0.084, 92), 156)
                : min(AkaruTokens.heroCoverWidth, max(110, (height - AkaruTokens.heroTextTop - 35) * 0.64))
            let coverWidth = isNarrow ? min(baseCoverWidth, max(82, width * 0.26)) : baseCoverWidth
            let coverHeight = coverWidth * 14 / 9

            ZStack(alignment: .bottomLeading) {
                if let slide = activeSlide {
                    backdropLayer(for: slide, width: width, height: height)

                    VStack(alignment: .leading, spacing: editorial ? 16 : 20) {
                        if !editorial && dashCount > 1 {
                            dashRow
                        }

                        HStack(alignment: .center, spacing: isNarrow ? 14 : AkaruTokens.heroGap) {
                            coverButton(for: slide, width: coverWidth, height: coverHeight)
                            metadataColumn(for: slide, width: width)
                        }
                        .id(slide.id)
                        .transition(
                            reduceMotion
                                ? .opacity
                                : .asymmetric(
                                    insertion: .opacity.combined(with: .offset(x: 22)),
                                    removal: .opacity.combined(with: .offset(x: -40))
                                )
                        )

                        if editorial && dashCount > 1 {
                            dashRow
                        }
                    }
                    .padding(.horizontal, gutter)
                    .padding(.bottom, editorial ? (dashCount > 1 ? 36 : 22) : 24)
                    .padding(.top, max(AkaruTokens.heroTextTop, topInset))
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: editorial ? .bottomLeading : .topLeading)
                }
            }
            .frame(width: width, height: height)
            .clipped()
        }
        .frame(height: slides.isEmpty ? 0 : AkaruTokens.heroContainerHeight)
    }

    private var rotationTriggerKey: String {
        "\(safeIndex)-\(dashCount)-\(autoRotate)-\(isHovered)-\(reduceMotion)"
    }

    private func advance(to target: Int) {
        guard target >= 0, target < dashCount, target != safeIndex else { return }
        withAnimation(AkaruMotion.resolving(AkaruMotion.springHero, reducedMotion: reduceMotion)) {
            currentIndex = target
        }
    }

    @ViewBuilder
    private func backdropLayer(for slide: HeroSlide, width: CGFloat, height: CGFloat) -> some View {
        let artURL = slide.bannerURL ?? slide.coverURL
        let shadeWidth = min(width, max(620, width * 0.70))

        ZStack(alignment: .topLeading) {
            theme.background

            if let backdrop = artwork(slide).backdrop {
                backdrop
                    .resizable()
                    .scaledToFill()
                    .frame(width: width, height: height)
                    .clipped()
            } else if let artURL {
                AsyncImage(url: artURL) { phase in
                    switch phase {
                    case .success(let image):
                        image
                            .resizable()
                            .scaledToFill()
                    case .empty, .failure:
                        theme.paper
                    @unknown default:
                        theme.paper
                    }
                }
                .frame(width: width, height: height)
                .clipped()
            }

            theme.background.opacity(0.12)

            VStack(spacing: 0) {
                LinearGradient(
                    colors: [theme.background.opacity(0.43), .clear],
                    startPoint: .top,
                    endPoint: .bottom
                )
                .frame(height: min(height * 0.34, 150))
                Spacer(minLength: 0)
            }

            HStack(spacing: 0) {
                LinearGradient(
                    stops: [
                        .init(color: theme.background.opacity(0.68), location: 0),
                        .init(color: theme.background.opacity(0.61), location: 0.38),
                        .init(color: theme.background.opacity(0.48), location: 0.56),
                        .init(color: .clear, location: 1),
                    ],
                    startPoint: .leading,
                    endPoint: .trailing
                )
                .frame(width: shadeWidth)
                Spacer(minLength: 0)
            }

            VStack(spacing: 0) {
                Spacer(minLength: 0)
                LinearGradient(
                    stops: [
                        .init(color: theme.background, location: 0),
                        .init(color: theme.background.opacity(0.97), location: 0.12),
                        .init(color: theme.background.opacity(0.56), location: 0.52),
                        .init(color: .clear, location: 1),
                    ],
                    startPoint: .bottom,
                    endPoint: .top
                )
                .frame(height: height * 0.49)
            }
        }
        .allowsHitTesting(false)
    }

    private var dashRow: some View {
        HStack(spacing: AkaruTokens.heroDashGap) {
            ForEach(0..<dashCount, id: \.self) { index in
                let isCurrent = index == safeIndex
                let isDashHovered = hoveredDashIndex == index

                SwiftUI.Button {
                    advance(to: index)
                } label: {
                    RoundedRectangle(cornerRadius: AkaruTokens.heroDashRadius, style: .continuous)
                        .fill(isCurrent ? theme.muted : (isDashHovered ? theme.gray300 : theme.subtle))
                        .frame(
                            width: isCurrent ? AkaruTokens.heroDashActiveWidth : AkaruTokens.heroDashWidth,
                            height: AkaruTokens.heroDashHeight
                        )
                        .frame(height: 18)
                        .contentShape(Rectangle())
                        .animation(
                            AkaruMotion.resolving(AkaruMotion.dotsAnimation, reducedMotion: reduceMotion),
                            value: safeIndex
                        )
                }
                .buttonStyle(.plain)
                .akaruHover { hovered in
                    hoveredDashIndex = hovered ? index : (hoveredDashIndex == index ? nil : hoveredDashIndex)
                }
                .accessibilityLabel("Slide \(index + 1)")
            }
        }
    }

    private func coverButton(for slide: HeroSlide, width: CGFloat, height: CGFloat) -> some View {
        SwiftUI.Button {
            onOpen(slide)
        } label: {
            ZStack {
                RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous)
                    .fill(theme.subtle)
                if let cover = artwork(slide).cover {
                    cover
                        .resizable()
                        .scaledToFill()
                } else if let coverURL = slide.coverURL {
                    AsyncImage(url: coverURL) { phase in
                        switch phase {
                        case .success(let image):
                            image
                                .resizable()
                                .scaledToFill()
                        case .empty, .failure:
                            AkaruIconView(.film, size: 28, tint: theme.muted)
                        @unknown default:
                            AkaruIconView(.film, size: 28, tint: theme.muted)
                        }
                    }
                } else {
                    AkaruIconView(.film, size: 28, tint: theme.muted)
                }
            }
            .frame(width: width, height: height)
            .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous))
            .shadow(color: OverlayColors.dark.opacity(0.1), radius: 3, y: 1)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Open \(slide.title)")
    }

    private func metadataColumn(for slide: HeroSlide, width: CGFloat) -> some View {
        let titleSize = editorial && width >= 920
            ? AkaruTypography.textEditorialTitle
            : AkaruTypography.text3xl
        let titleWeight = editorial
            ? AkaruTypography.weightSemibold
            : AkaruTypography.weightRegular

        return VStack(alignment: .leading, spacing: 8) {
            if let eyebrow, !eyebrow.isEmpty {
                Text(eyebrow)
                    .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightSemibold))
                    .foregroundStyle(theme.brandText)
                    .lineLimit(1)
            }

            Text(slide.title)
                .font(AkaruTypography.font(size: titleSize, weight: titleWeight))
                .foregroundStyle(theme.ink)
                .lineLimit(2)
                .frame(maxWidth: AkaruTokens.heroTitleMax, alignment: .leading)

            if !slide.genres.isEmpty {
                HStack(spacing: 8) {
                    ForEach(Array(slide.genres.prefix(3)), id: \.self) { genre in
                        Text(genre)
                            .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightSemibold))
                            .foregroundStyle(theme.foreground)
                            .lineLimit(1)
                    }
                }
            }

            if slide.score > 0 || slide.releasing || !slide.episodes.isEmpty {
                HStack(spacing: 14) {
                    if slide.score > 0 {
                        AudienceScore(score: slide.score, text: slide.scoreText)
                    }
                    if slide.releasing {
                        HStack(spacing: 6) {
                            AkaruIconView(.signalTower, size: 16, tint: theme.brand200)
                            Text("Releasing now")
                                .font(AkaruTypography.font(size: AkaruTypography.textBase))
                                .foregroundStyle(theme.brand200)
                                .lineLimit(1)
                        }
                    }
                    if !slide.episodes.isEmpty {
                        Text(slide.episodes)
                            .font(AkaruTypography.font(size: AkaruTypography.textBase, weight: AkaruTypography.weightMedium))
                            .foregroundStyle(theme.foreground)
                            .lineLimit(1)
                    }
                }
                .frame(height: AkaruTokens.badgeLg)
            }

            if !slide.synopsis.isEmpty {
                Text(slide.synopsis)
                    .font(AkaruTypography.font(size: AkaruTypography.textSm))
                    .foregroundStyle(editorial ? theme.ink.opacity(0.82) : theme.foreground)
                    .lineLimit(3)
                    .frame(
                        maxWidth: AkaruTokens.heroSynopsisMax,
                        maxHeight: AkaruTokens.heroSynopsisHeight,
                        alignment: .topLeading
                    )
            }

            if !previewLabel.isEmpty {
                PillButton(
                    previewLabel,
                    outline: !editorial,
                    isFocused: isPreviewFocused,
                    size: editorial ? .md : .sm
                ) {
                    onPreview(slide)
                }
            }
        }
    }
}

#Preview {
    @Previewable @State var index = 0
    HeroBanner(
        slides: [
            HeroSlide(
                id: 1,
                title: "Frieren: Beyond Journey's End",
                genres: ["Adventure", "Drama", "Fantasy"],
                score: 91,
                scoreText: "9.1",
                releasing: true,
                episodes: "28 episodes",
                synopsis: "An elf mage and her party reflect on the meaning of time and companionship after defeating the Demon King."
            ),
            HeroSlide(
                id: 2,
                title: "Delicious in Dungeon",
                genres: ["Adventure", "Comedy", "Fantasy"],
                score: 86,
                scoreText: "8.6",
                releasing: false,
                episodes: "24 episodes",
                synopsis: "Adventurers venture deep into a shifting dungeon, surviving by cooking the monsters along the way."
            ),
        ],
        currentIndex: $index,
        autoRotate: false
    )
    .frame(width: 900)
    .akaruTheme(.default)
}
