import AkaruUI
import SwiftUI

struct CardsRailsPage: View {
    let onAction: (String) -> Void

    @Environment(\.horizontalSizeClass) private var sizeClass
    @State private var dotPage = 1
    @State private var revealedSpoiler = false

    private var posterWidth: CGFloat {
        sizeClass == .compact ? 164 : AkaruTokens.posterWidth
    }

    private var episodeWidth: CGFloat {
        sizeClass == .compact ? 276 : 320
    }

    var body: some View {
        VStack(alignment: .leading, spacing: AkaruTokens.sectionGap) {
            PosterRail(
                title: "Poster Rail",
                count: "\(SampleData.posters.count)",
                posters: SampleData.posters,
                cardWidth: posterWidth,
                focusedID: 1
            ) { poster in
                onAction(poster.title)
            }

            GalleryGroupCard("PosterCard Score Variants & Concealed") {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(alignment: .top, spacing: 16) {
                        PosterCard(
                            poster: SampleData.posters[0],
                            width: posterWidth,
                            scoreStyle: .userPill
                        ) {
                            onAction("User Pill")
                        }

                        PosterCard(
                            poster: SampleData.posters[1],
                            width: posterWidth,
                            isFocused: true,
                            scoreStyle: .userCardCorner
                        ) {
                            onAction("Card Corner")
                        }

                        PosterCard(
                            poster: SampleData.posters[2],
                            width: posterWidth,
                            isConcealed: true
                        )
                    }
                }
            }

            EpisodeRail(
                title: "Continue Watching",
                count: "\(SampleData.episodes.count)",
                episodes: SampleData.episodes,
                cardWidth: episodeWidth,
                focusedID: 1
            ) { episode in
                onAction(episode.series)
            }

            GalleryGroupCard("EpisodeCard States (Watched, Spoiler, Dots)") {
                VStack(alignment: .leading, spacing: 16) {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(alignment: .top, spacing: 16) {
                            EpisodeCard(
                                episode: SampleData.episodes[1],
                                width: episodeWidth,
                                hideSpoilerThumbnails: true,
                                hideSpoilerTitles: true
                            )

                            EpisodeCard(
                                episode: SampleData.episodes[2],
                                width: episodeWidth,
                                dimWatched: true
                            )
                        }
                    }

                    RailSection(
                        title: "Rail Pagination (> 30 fallback)",
                        count: "36",
                        itemCount: 36,
                        currentPage: dotPage,
                        pageCount: 36,
                        onSelectPage: { page in
                            dotPage = page
                        }
                    ) {
                        RailDots(count: 8, current: dotPage % 8) { page in
                            dotPage = page
                        }
                    }
                }
            }

            GalleryGroupCard("EpisodeRow States") {
                VStack(spacing: 8) {
                    EpisodeRow(
                        item: SampleData.episodeRows[0],
                        isSelected: true,
                        thumbnailWidth: sizeClass == .compact ? 128 : 176,
                        thumbnailHeight: sizeClass == .compact ? 92 : 128,
                        onPlay: { onAction("Play Ep 1") },
                        onPlayFrom: { onAction("Play From") },
                        onDownload: { onAction("Download") },
                        onInfo: { onAction("Info") }
                    )

                    EpisodeRow(
                        item: SampleData.episodeRows[1],
                        thumbnailWidth: sizeClass == .compact ? 128 : 176,
                        thumbnailHeight: sizeClass == .compact ? 92 : 128,
                        onPlay: { onAction("Play Ep 2") },
                        onDownload: { onAction("Done") },
                        onInfo: { onAction("Info") }
                    )

                    EpisodeRow(
                        item: SampleData.episodeRows[2],
                        isFocused: true,
                        thumbnailWidth: sizeClass == .compact ? 128 : 176,
                        thumbnailHeight: sizeClass == .compact ? 92 : 128,
                        onPlay: { onAction("Play Ep 3") },
                        onPlayFrom: { onAction("Play From") },
                        onDownload: { onAction("Queue") },
                        onInfo: { onAction("Info") }
                    )

                    EpisodeRow(
                        item: SampleData.episodeRows[3],
                        isFilm: true,
                        hideSpoilerThumbnails: true,
                        hideSpoilerTitles: true,
                        hideSpoilerDescriptions: true,
                        isSpoilerRevealed: revealedSpoiler,
                        thumbnailWidth: sizeClass == .compact ? 128 : 176,
                        thumbnailHeight: sizeClass == .compact ? 92 : 128,
                        onPlay: { onAction("Play Ep 4") },
                        onPlayFrom: { onAction("Play From") },
                        onDownload: { onAction("Retry") },
                        onInfo: { onAction("Info") },
                        onToggleSpoilerReveal: { revealedSpoiler.toggle() }
                    )
                }
            }
        }
    }
}
