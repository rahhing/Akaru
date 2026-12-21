import AkaruUI
import SwiftUI

struct HeroBannerPage: View {
    let onAction: (String) -> Void

    @State private var heroIndex = 0
    @State private var editorialIndex = 1
    @State private var segmentedTab = 0
    @State private var glassTab = 1
    @State private var selectedGenre = 0

    var body: some View {
        VStack(alignment: .leading, spacing: AkaruTokens.sectionGap) {
            SectionHeader("Hero, Segmented & Genre Chips")

            GalleryGroupCard("HeroBanner (Standard Carousel)") {
                HeroBanner(
                    slides: SampleData.heroSlides,
                    currentIndex: $heroIndex,
                    eyebrow: "TRENDING NOW",
                    autoRotate: false,
                    onOpen: { slide in onAction("Open \(slide.title)") },
                    onPreview: { slide in onAction("Preview \(slide.title)") }
                )
                .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))
            }

            GalleryGroupCard("HeroBanner (Editorial Mode)") {
                HeroBanner(
                    slides: SampleData.heroSlides,
                    currentIndex: $editorialIndex,
                    eyebrow: "CONTINUE WATCHING",
                    editorial: true,
                    autoRotate: false,
                    isPreviewFocused: true,
                    onOpen: { slide in onAction("Open \(slide.title)") },
                    onPreview: { slide in onAction("Preview \(slide.title)") }
                )
                .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))
            }

            GalleryGroupCard("SegmentedControl Variants") {
                VStack(alignment: .leading, spacing: 14) {
                    SegmentedControl(
                        items: ["Anime", "Schedule", "Manga"],
                        selectedIndex: $segmentedTab,
                        focusedIndex: 2
                    ) { index in
                        onAction("Tab \(index)")
                    }

                    ZStack {
                        if let heroURL = SampleData.artworkURL("hero-2") {
                            AsyncImage(url: heroURL) { phase in
                                if case .success(let image) = phase {
                                    image.resizable().scaledToFill()
                                } else {
                                    Color.clear
                                }
                            }
                            .frame(height: 82)
                            .clipped()
                        }

                        SegmentedControl(
                            items: ["Queue", "Saved", "Rules"],
                            selectedIndex: $glassTab,
                            outlined: true,
                            glass: true
                        )
                    }
                    .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))

                    SegmentedControl(
                        items: ["Episodes", "Relations", "Cast"],
                        selectedIndex: $segmentedTab,
                        outlined: false
                    )
                }
            }

            GalleryGroupCard("GenreChips") {
                GenreChips(
                    genres: SampleData.genres,
                    selectedIndex: $selectedGenre,
                    focusedIndex: 2
                ) { index in
                    onAction(SampleData.genres[index])
                }
            }
        }
    }
}
