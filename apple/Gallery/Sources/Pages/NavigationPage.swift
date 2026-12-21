import AkaruUI
import SwiftUI

struct NavigationPage: View {
    let onAction: (String) -> Void

    @Environment(\.akaruTheme) private var theme
    @State private var topMenuID = 0
    @State private var railKey = 0

    var body: some View {
        VStack(alignment: .leading, spacing: AkaruTokens.sectionGap) {
            SectionHeader("Navigation Shell")

            GalleryGroupCard("AkaruLogoMark & TopMenu") {
                VStack(alignment: .leading, spacing: 14) {
                    HStack(spacing: 16) {
                        AkaruLogoMark(size: 32)
                        AkaruLogoMark(size: 40)
                        AkaruLogoMark(size: 56)
                    }

                    TopMenu(
                        items: SampleData.topMenuItems,
                        currentID: topMenuID,
                        focusedID: 2,
                        onSelect: { id in
                            topMenuID = id
                            onAction("Menu \(id)")
                        }
                    ) {
                        AkaruIconButton(icon: .search, accessibilityLabel: "Search", intent: .graySubtle, size: .sm, glass: true) {
                            onAction("Search")
                        }
                    }
                    .background(theme.background, in: RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous))

                    TopMenu(
                        items: Array(SampleData.topMenuItems.prefix(4)),
                        currentID: topMenuID,
                        isCompact: true,
                        onSelect: { id in
                            topMenuID = id
                            onAction("Compact \(id)")
                        }
                    )
                    .background(theme.background, in: RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous))
                }
            }

            GalleryGroupCard("Vertical IconRail (Classic, Expanded, Floating)") {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(alignment: .top, spacing: 16) {
                        IconRail(
                            topItems: SampleData.navTopItems,
                            bottomItems: SampleData.navBottomItems,
                            currentKey: railKey,
                            edge: .left,
                            look: .classic,
                            isProfileMenuOpen: true,
                            onNavigate: { key in
                                railKey = key
                                onAction("Nav \(key)")
                            }
                        )
                        .frame(height: 500)
                        .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))

                        IconRail(
                            topItems: SampleData.navTopItems,
                            bottomItems: SampleData.navBottomItems,
                            currentKey: railKey,
                            focusedKey: 4,
                            edge: .left,
                            look: .classic,
                            isExpanded: true,
                            onNavigate: { key in
                                railKey = key
                                onAction("Nav \(key)")
                            }
                        )
                        .frame(height: 500)
                        .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))

                        IconRail(
                            topItems: SampleData.navTopItems,
                            bottomItems: SampleData.navBottomItems,
                            currentKey: railKey,
                            focusedKey: 5,
                            edge: .left,
                            look: .floating,
                            isOpaque: true,
                            onNavigate: { key in
                                railKey = key
                                onAction("Nav \(key)")
                            }
                        )
                        .frame(height: 500)
                    }
                }
            }

            GalleryGroupCard("Horizontal Dock & Top Bar") {
                ScrollView(.horizontal, showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 14) {
                        IconRail(
                            topItems: Array(SampleData.navTopItems.prefix(4)),
                            bottomItems: Array(SampleData.navBottomItems.suffix(1)),
                            currentKey: railKey,
                            edge: .top,
                            look: .classic,
                            onNavigate: { key in railKey = key }
                        )
                        .frame(width: 440)
                        .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous))

                        ZStack {
                            if let heroURL = SampleData.artworkURL("hero-1") {
                                AsyncImage(url: heroURL) { phase in
                                    if case .success(let image) = phase {
                                        image.resizable().scaledToFill()
                                    } else {
                                        theme.gray800
                                    }
                                }
                                .frame(width: 440, height: 86)
                                .clipped()
                            }

                            IconRail(
                                topItems: Array(SampleData.navTopItems.prefix(4)),
                                bottomItems: Array(SampleData.navBottomItems.suffix(1)),
                                currentKey: railKey,
                                edge: .bottom,
                                look: .floating,
                                transparency: 0.4,
                                onNavigate: { key in railKey = key }
                            )
                            .frame(width: 440)
                        }
                        .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))
                    }
                }
            }
        }
    }
}
