import SwiftUI

public enum NavigationEdge: String, Sendable, Hashable {
    case left
    case right
    case top
    case bottom

    public var isHorizontal: Bool {
        self == .top || self == .bottom
    }
}

public enum NavigationLook: String, Sendable, Hashable {
    case classic
    case floating
}

@MainActor
public struct AkaruLogoMark: View {
    private let size: CGFloat

    public init(size: CGFloat = AkaruTokens.railLogoSize) {
        self.size = size
    }

    public var body: some View {
        let cornerRadius = size * 58 / 256

        ZStack {
            RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                .fill(OverlayColors.dark)

            Canvas { context, canvasSize in
                let scale = min(canvasSize.width, canvasSize.height) / 256
                let ringRect = CGRect(
                    x: (128 - 52) * scale,
                    y: (128 - 52) * scale,
                    width: 104 * scale,
                    height: 104 * scale
                )
                let stemRect = CGRect(
                    x: 167 * scale,
                    y: 70 * scale,
                    width: 26 * scale,
                    height: 110 * scale
                )

                context.stroke(
                    Path(ellipseIn: ringRect),
                    with: .color(OverlayColors.light),
                    lineWidth: 26 * scale
                )
                context.fill(
                    Path(roundedRect: stemRect, cornerRadius: 13 * scale),
                    with: .color(OverlayColors.light)
                )
            }
        }
        .frame(width: size, height: size)
        .overlay(
            RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                .strokeBorder(OverlayColors.light.opacity(0.16), lineWidth: 1)
        )
        .accessibilityLabel("akaru")
    }
}

@MainActor
public struct IconRail: View {
    private let topItems: [NavItem]
    private let bottomItems: [NavItem]
    private let currentKey: Int
    private let focusedKey: Int?
    private let edge: NavigationEdge
    private let look: NavigationLook
    private let isExpanded: Bool
    private let isOpaque: Bool
    private let transparency: Double
    private let blurEnabled: Bool
    private let profileName: String
    private let profileInitial: String
    private let isProfileMenuOpen: Bool
    private let onNavigate: (Int) -> Void
    private let onProfileTap: () -> Void

    public init(
        topItems: [NavItem],
        bottomItems: [NavItem],
        currentKey: Int,
        focusedKey: Int? = nil,
        edge: NavigationEdge = .left,
        look: NavigationLook = .classic,
        isExpanded: Bool = false,
        isOpaque: Bool = false,
        transparency: Double = 0,
        blurEnabled: Bool = true,
        profileName: String = "Profile",
        profileInitial: String = "A",
        isProfileMenuOpen: Bool = false,
        onNavigate: @escaping (Int) -> Void = { _ in },
        onProfileTap: @escaping () -> Void = {}
    ) {
        self.topItems = topItems
        self.bottomItems = bottomItems
        self.currentKey = currentKey
        self.focusedKey = focusedKey
        self.edge = edge
        self.look = look
        self.isExpanded = isExpanded
        self.isOpaque = isOpaque
        self.transparency = transparency
        self.blurEnabled = blurEnabled
        self.profileName = profileName
        self.profileInitial = profileInitial
        self.isProfileMenuOpen = isProfileMenuOpen
        self.onNavigate = onNavigate
        self.onProfileTap = onProfileTap
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var hoveredKey: Int?
    @State private var isAvatarHovered = false

    private var visibleTopItems: [NavItem] {
        topItems.filter { !$0.hidden }
    }

    private var visibleBottomItems: [NavItem] {
        bottomItems.filter { !$0.hidden }
    }

    private var blending: Double {
        isOpaque ? 0 : min(max(transparency, 0), 1)
    }

    private var railWidth: CGFloat {
        isExpanded && !edge.isHorizontal ? AkaruTokens.railExpandedWidth : AkaruTokens.railWidth
    }

    public var body: some View {
        Group {
            if edge.isHorizontal {
                horizontalBody
            } else {
                verticalBody
            }
        }
        .animation(
            AkaruMotion.resolving(
                .easeOut(duration: isExpanded ? AkaruMotion.railExpandWidthDuration : AkaruMotion.railCollapseWidthDuration),
                reducedMotion: reduceMotion
            ),
            value: isExpanded
        )
    }

    private var verticalBody: some View {
        let margin: CGFloat = look == .floating ? 18 : 12

        return VStack(alignment: isExpanded ? .leading : .center, spacing: 4) {
            AkaruLogoMark()
                .padding(.bottom, 6)

            ForEach(visibleTopItems) { item in
                railItemButton(item)
            }

            Spacer(minLength: 8)

            ForEach(visibleBottomItems) { item in
                railItemButton(item)
            }

            avatarButton
                .padding(.top, 6)
        }
        .padding(.vertical, margin)
        .padding(.horizontal, isExpanded ? AkaruTokens.railPadding : 16)
        .frame(width: railWidth)
        .frame(maxHeight: .infinity)
        .background(verticalBackground)
        .overlay(alignment: edge == .left ? .trailing : .leading) {
            if look == .classic && blending < 1 {
                Rectangle()
                    .fill(theme.border.opacity(1 - blending))
                    .frame(width: 1)
            }
        }
        .shadow(
            color: OverlayColors.dark.opacity(isExpanded ? 0.6 : 0),
            radius: isExpanded ? 16 : 0
        )
    }

    private var horizontalBody: some View {
        let isFloatingDock = look == .floating

        return HStack(spacing: AkaruTokens.railItemGap) {
            AkaruLogoMark()
                .padding(.trailing, 6)

            ForEach(visibleTopItems) { item in
                railItemButton(item)
            }

            Spacer(minLength: 8)

            ForEach(visibleBottomItems) { item in
                railItemButton(item)
            }

            avatarButton
                .padding(.leading, 6)
        }
        .padding(.horizontal, isFloatingDock ? AkaruTokens.railDockCapPadding : AkaruTokens.railPadding)
        .frame(height: isFloatingDock ? AkaruTokens.railBarHeight - 10 : AkaruTokens.railBarHeight)
        .background(horizontalBackground)
        .padding(.horizontal, isFloatingDock ? AkaruTokens.railDockGutter : 0)
        .padding(.vertical, isFloatingDock ? 5 : 0)
        .overlay(alignment: edge == .top ? .bottom : .top) {
            if look == .classic && blending < 1 {
                Rectangle()
                    .fill(theme.border.opacity(1 - blending))
                    .frame(height: 1)
            }
        }
    }

    @ViewBuilder
    private var verticalBackground: some View {
        let baseMaterial = (isExpanded || isOpaque) ? theme.paper : theme.background

        if look == .floating {
            let strength = 1 - blending
            let tint = theme.background.opacity(0.38 * strength)
            ZStack {
                if !isOpaque && blurEnabled && blending > 0 {
                    Rectangle().fill(.ultraThinMaterial)
                }
                if isOpaque {
                    RoundedRectangle(cornerRadius: 23, style: .continuous)
                        .fill(theme.paperLighter)
                        .overlay(
                            RoundedRectangle(cornerRadius: 23, style: .continuous)
                                .strokeBorder(theme.border, lineWidth: 1)
                        )
                        .shadow(color: OverlayColors.dark.opacity(0.19), radius: 6, y: 3)
                        .padding(8)
                } else {
                    LinearGradient(
                        stops: [
                            .init(color: tint, location: 0),
                            .init(color: tint, location: 0.48),
                            .init(color: .clear, location: 1),
                        ],
                        startPoint: edge == .left ? .leading : .trailing,
                        endPoint: edge == .left ? .trailing : .leading
                    )
                }
            }
        } else {
            ZStack {
                if blurEnabled && blending > 0 {
                    Rectangle().fill(.ultraThinMaterial)
                }
                baseMaterial.opacity(blending > 0 ? 1 - blending : 1)
            }
        }
    }

    @ViewBuilder
    private var horizontalBackground: some View {
        let baseMaterial = isOpaque ? theme.paper : theme.background

        if look == .floating {
            let strength = 1 - blending
            ZStack {
                if !isOpaque && blurEnabled && blending > 0 {
                    Capsule().fill(.ultraThinMaterial)
                }
                Capsule()
                    .fill(theme.paperLighter.opacity(isOpaque ? 1 : 0.45 * strength))
                Capsule()
                    .strokeBorder(
                        isOpaque ? theme.ink.opacity(0.13) : theme.ink.opacity(0.09 * strength),
                        lineWidth: 1
                    )
            }
            .shadow(
                color: OverlayColors.dark.opacity(0.19 * strength),
                radius: 8,
                y: 2
            )
        } else {
            ZStack {
                if blurEnabled && blending > 0 {
                    Rectangle().fill(.ultraThinMaterial)
                }
                baseMaterial.opacity(blending > 0 ? 1 - blending : 1)
            }
        }
    }

    private func railItemButton(_ item: NavItem) -> some View {
        let isCurrent = item.key == currentKey
        let isFocused = item.key == focusedKey
        let isHovered = item.key == hoveredKey
        let isLit = isCurrent || isFocused || isHovered
        let itemCornerRadius = look == .floating
            ? AkaruTokens.railItemHeight / 2
            : AkaruTokens.railItemRadius

        let backgroundColor: Color = switch look {
        case .classic:
            (isCurrent || isFocused)
                ? theme.subtleHighlight
                : isHovered ? theme.subtle : .clear
        case .floating:
            isCurrent
                ? theme.brand500.opacity(0.22)
                : (isFocused || isHovered) ? theme.subtle : .clear
        }

        let iconTint: Color = isCurrent
            ? (look == .classic ? theme.ink : theme.brandText)
            : isLit ? theme.foreground : theme.mutedHighlight

        return SwiftUI.Button {
            onNavigate(item.key)
        } label: {
            ZStack(alignment: .topTrailing) {
                HStack(spacing: 0) {
                    AkaruIconView(item.icon, size: AkaruTokens.railIconSize, tint: iconTint)
                        .frame(width: AkaruTokens.railItemWidth, height: AkaruTokens.railItemHeight)

                    if isExpanded && !edge.isHorizontal {
                        Text(item.label)
                            .font(AkaruTypography.font(size: AkaruTypography.textSm))
                            .foregroundStyle(isLit ? theme.foreground : theme.mutedHighlight)
                            .lineLimit(1)
                        Spacer(minLength: 0)
                    }
                }
                .frame(
                    width: isExpanded && !edge.isHorizontal ? nil : AkaruTokens.railItemWidth,
                    height: AkaruTokens.railItemHeight
                )
                .frame(maxWidth: isExpanded && !edge.isHorizontal ? .infinity : nil, alignment: .leading)
                .background(
                    RoundedRectangle(cornerRadius: itemCornerRadius, style: .continuous)
                        .fill(backgroundColor)
                )
                .overlay {
                    if look == .floating && isFocused {
                        RoundedRectangle(cornerRadius: itemCornerRadius, style: .continuous)
                            .strokeBorder(theme.ring, lineWidth: 1)
                    }
                }

                if !item.badge.isEmpty {
                    railBadge(item.badge, tone: item.badgeTone)
                        .offset(x: 4, y: -4)
                }
            }
            .animation(
                AkaruMotion.resolving(AkaruMotion.fadeFastAnimation, reducedMotion: reduceMotion),
                value: isLit
            )
        }
        .buttonStyle(.plain)
        .akaruHover { hovered in
            hoveredKey = hovered ? item.key : (hoveredKey == item.key ? nil : hoveredKey)
        }
        .accessibilityLabel(item.label)
        .accessibilityValue(item.badge)
    }

    private func railBadge(_ text: String, tone: RailNavBadgeTone) -> some View {
        let backgroundColor: Color = switch tone {
        case .brand: theme.brand600
        case .warning: Hues.amber300
        case .alert: Hues.red500
        }
        let textColor: Color = tone == .warning
            ? Color(.sRGB, red: 41 / 255, green: 27 / 255, blue: 8 / 255, opacity: 1)
            : OverlayColors.light

        return Text(text)
            .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightSemibold))
            .foregroundStyle(textColor)
            .padding(.horizontal, 5)
            .frame(minWidth: AkaruTokens.badgeSm)
            .frame(height: AkaruTokens.badgeSm)
            .background(backgroundColor, in: Capsule())
    }

    private var avatarButton: some View {
        SwiftUI.Button(action: onProfileTap) {
            ZStack {
                Circle()
                    .fill(
                        LinearGradient(
                            colors: [theme.brand400, theme.brand700],
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        )
                    )
                Text(String(profileInitial.prefix(1)).uppercased())
                    .font(AkaruTypography.font(size: AkaruTokens.buttonSm * 0.42, weight: AkaruTypography.weightSemibold))
                    .foregroundStyle(theme.ink)
            }
            .frame(width: AkaruTokens.buttonSm, height: AkaruTokens.buttonSm)
            .overlay {
                Circle()
                    .strokeBorder(theme.ring, lineWidth: 2)
                    .padding(-3)
                    .opacity(isAvatarHovered || isProfileMenuOpen ? 1 : 0)
                    .animation(
                        AkaruMotion.resolving(AkaruMotion.fadeFastAnimation, reducedMotion: reduceMotion),
                        value: isAvatarHovered || isProfileMenuOpen
                    )
            }
        }
        .buttonStyle(.plain)
        .akaruHover { hovered in
            isAvatarHovered = hovered
        }
        .accessibilityLabel(profileName)
    }
}

#Preview {
    HStack(spacing: 24) {
        IconRail(
            topItems: [
                NavItem(key: 0, label: "Home", icon: .home),
                NavItem(key: 1, label: "Libraries", icon: .libraries),
                NavItem(key: 4, label: "Schedule", icon: .schedule, badge: "3"),
                NavItem(key: 5, label: "My lists", icon: .lists),
                NavItem(key: 6, label: "Discover", icon: .discover),
                NavItem(key: 7, label: "Search", icon: .search),
            ],
            bottomItems: [
                NavItem(key: 20, label: "Extensions", icon: .extensions, badge: "2"),
                NavItem(key: 21, label: "Downloads", icon: .downloads),
                NavItem(key: 22, label: "Settings", icon: .settings),
            ],
            currentKey: 0
        )
        IconRail(
            topItems: [
                NavItem(key: 0, label: "Home", icon: .home),
                NavItem(key: 1, label: "Libraries", icon: .libraries),
                NavItem(key: 5, label: "My lists", icon: .lists),
                NavItem(key: 6, label: "Discover", icon: .discover),
            ],
            bottomItems: [
                NavItem(key: 22, label: "Settings", icon: .settings),
            ],
            currentKey: 1,
            look: .floating,
            isExpanded: true
        )
    }
    .frame(height: 540)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
