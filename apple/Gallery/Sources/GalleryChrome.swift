import AkaruUI
import SwiftUI

struct GalleryRootView: View {
    @Bindable var model: GalleryModel

    @Environment(\.akaruTheme) private var theme
    @Environment(\.horizontalSizeClass) private var sizeClass

    var body: some View {
        VStack(spacing: 0) {
            GalleryHeaderBar(model: model, isCompact: sizeClass == .compact)

            Divider()
                .overlay(theme.border)

            ScrollView {
                VStack(alignment: .leading, spacing: AkaruTokens.sectionGap) {
                    pageBody
                }
                .padding(.horizontal, sizeClass == .compact ? AkaruTokens.pagePadding : AkaruTokens.pagePaddingWide)
                .padding(.vertical, 20)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .background(theme.background.ignoresSafeArea())
    }

    @ViewBuilder
    private var pageBody: some View {
        switch model.selectedPage {
        case .tokens:
            TokensPage()
        case .buttonsBadges:
            ButtonsBadgesPage(onAction: model.recordAction)
        case .cardsRails:
            CardsRailsPage(onAction: model.recordAction)
        case .heroBanner:
            HeroBannerPage(onAction: model.recordAction)
        case .navigation:
            NavigationPage(onAction: model.recordAction)
        case .settingsForms:
            SettingsFormsPage(onAction: model.recordAction)
        case .statesToasts:
            StatesToastsPage(onAction: model.recordAction)
        case .themes:
            ThemesPage(selectedTheme: model.selectedTheme, onSelectTheme: model.selectTheme)
        }
    }
}

struct GalleryHeaderBar: View {
    @Bindable var model: GalleryModel
    let isCompact: Bool

    @Environment(\.akaruTheme) private var theme

    var body: some View {
        VStack(spacing: 10) {
            HStack(spacing: 12) {
                AkaruLogoMark(size: 34)

                VStack(alignment: .leading, spacing: 2) {
                    Text("AkaruUI Gallery")
                        .font(AkaruTypography.font(size: AkaruTypography.textLg, weight: AkaruTypography.weightBold))
                        .foregroundStyle(theme.ink)

                    Text("\(model.selectedPage.title) · \(model.selectedTheme.name)")
                        .font(AkaruTypography.font(size: AkaruTypography.textXs))
                        .foregroundStyle(theme.mutedHighlight)
                        .lineLimit(1)
                }

                Spacer(minLength: 0)

                if !model.lastActionMessage.isEmpty && !isCompact {
                    SoftBadge(model.lastActionMessage, tone: .primary, size: .sm)
                }

                themeMenu
            }

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(GalleryPage.allCases) { page in
                        let isSelected = model.selectedPage == page

                        AkaruButton(
                            isCompact ? page.shortTitle : page.title,
                            icon: page.icon,
                            intent: isSelected ? .primarySubtle : .grayBasic,
                            size: .sm,
                            isFocused: false,
                            rounded: true
                        ) {
                            model.selectPage(page)
                        }
                    }
                }
            }
        }
        .padding(.horizontal, isCompact ? AkaruTokens.pagePadding : AkaruTokens.pagePaddingWide)
        .padding(.vertical, 12)
        .background(theme.paper)
    }

    private var themeMenu: some View {
        Menu {
            ForEach(Theme.all, id: \.id) { preset in
                SwiftUI.Button {
                    model.selectTheme(preset)
                } label: {
                    if preset.id == model.selectedTheme.id {
                        Label(preset.name, systemImage: AkaruIcon.check.systemSymbolName)
                    } else {
                        Text(preset.name)
                    }
                }
            }
        } label: {
            HStack(spacing: 8) {
                Circle()
                    .fill(model.selectedTheme.brand500)
                    .frame(width: 10, height: 10)
                Text(model.selectedTheme.name)
                    .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightMedium))
                    .foregroundStyle(theme.ink)
                    .lineLimit(1)
                AkaruIconView(.chevronDown, size: 12, tint: theme.muted)
            }
            .padding(.horizontal, 12)
            .frame(height: AkaruTokens.buttonSm)
            .background(theme.subtle, in: Capsule())
            .overlay(Capsule().strokeBorder(theme.border, lineWidth: 1))
        }
    }
}

struct GalleryGroupCard<Content: View>: View {
    let title: String
    let subtitle: String
    @ViewBuilder let content: Content

    @Environment(\.akaruTheme) private var theme

    init(
        _ title: String,
        subtitle: String = "",
        @ViewBuilder content: () -> Content
    ) {
        self.title = title
        self.subtitle = subtitle
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Text(title)
                    .font(AkaruTypography.h4)
                    .foregroundStyle(theme.ink)

                if !subtitle.isEmpty {
                    Text(subtitle)
                        .font(AkaruTypography.font(size: AkaruTypography.textSm))
                        .foregroundStyle(theme.mutedHighlight)
                }
            }

            content
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                .fill(theme.paper)
        )
        .overlay(
            RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                .strokeBorder(theme.border, lineWidth: 1)
        )
    }
}
