import SwiftUI

public enum BadgeTone: Sendable, Hashable {
    case neutral
    case primary
    case info
    case success
    case warning
    case danger
    case custom(foreground: Color, border: Color)

    public func foregroundColor(in theme: Theme) -> Color {
        switch self {
        case .neutral: theme.foreground
        case .primary: theme.brandText
        case .info: Hues.blue300
        case .success: Hues.green300
        case .warning: Hues.amber300
        case .danger: Hues.red300
        case .custom(let foreground, _): foreground
        }
    }

    public func borderColor(in theme: Theme) -> Color {
        switch self {
        case .neutral: theme.gray500
        case .primary: theme.brand500
        case .info: Hues.blue500
        case .success: Hues.green500
        case .warning: Hues.amber500
        case .danger: Hues.red500
        case .custom(_, let border): border
        }
    }
}

public enum BadgeSize: Sendable, Hashable {
    case sm
    case md
    case lg
    case xl

    public var height: CGFloat {
        switch self {
        case .sm: AkaruTokens.badgeSm
        case .md: AkaruTokens.badgeMd
        case .lg: AkaruTokens.badgeLg
        case .xl: AkaruTokens.badgeXl
        }
    }
}

@MainActor
public struct SoftBadge: View {
    private let text: String
    private let tone: BadgeTone
    private let size: BadgeSize

    public init(
        _ text: String,
        tone: BadgeTone = .info,
        size: BadgeSize = .md
    ) {
        self.text = text
        self.tone = tone
        self.size = size
    }

    @Environment(\.akaruTheme) private var theme

    public var body: some View {
        let fg = tone.foregroundColor(in: theme)
        let edge = tone.borderColor(in: theme)
        let horizontalPadding = size == .md ? 10 : max(10, size.height / 2)

        Text(text)
            .font(AkaruTypography.badge)
            .tracking(AkaruTypography.badgeTrackingPoints(for: AkaruTypography.textXs))
            .foregroundStyle(fg)
            .lineLimit(1)
            .fixedSize(horizontal: true, vertical: false)
            .padding(.horizontal, horizontalPadding)
            .frame(height: size.height)
            .background(fg.opacity(0.1), in: Capsule())
            .overlay(
                Capsule()
                    .strokeBorder(edge.opacity(0.4), lineWidth: 1)
            )
    }
}

@MainActor
public struct ScoreBadge: View {
    private let score: Int
    private let text: String
    private let cardCorner: Bool

    public init(
        score: Int,
        text: String,
        cardCorner: Bool = false
    ) {
        self.score = score
        self.text = text
        self.cardCorner = cardCorner
    }

    @Environment(\.akaruTheme) private var theme

    private var fillColor: Color {
        if score >= 82 {
            Hues.indigo600.opacity(0.8)
        } else if score >= 70 {
            Hues.green600.opacity(0.9)
        } else if score >= 60 {
            Hues.lime600.opacity(0.9)
        } else if score >= 40 {
            Hues.amber800.opacity(0.9)
        } else {
            Hues.red600.opacity(0.9)
        }
    }

    private var contentColor: Color {
        OverlayColors.light
    }

    public var body: some View {
        let starIcon: AkaruIcon = score >= 90 ? .starSolid : .star
        let horizontalPadding = cardCorner ? CGFloat(8) : AkaruTokens.badgeLg / 2

        HStack(spacing: 6) {
            AkaruIconView(starIcon, size: 14, tint: contentColor)
            Text(text)
                .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightBold))
                .foregroundStyle(contentColor)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
        }
        .padding(.horizontal, horizontalPadding)
        .frame(minWidth: cardCorner ? AkaruTokens.scoreBadgeWidth : nil)
        .frame(height: cardCorner ? AkaruTokens.scoreBadgeHeight : AkaruTokens.badgeLg)
        .background(fillColor, in: badgeShape)
        .overlay(borderOverlay)
    }

    private var badgeShape: AnyShape {
        if cardCorner {
            AnyShape(
                UnevenRoundedRectangle(
                    topLeadingRadius: AkaruTokens.radius,
                    bottomLeadingRadius: 0,
                    bottomTrailingRadius: 0,
                    topTrailingRadius: 0,
                    style: .continuous
                )
            )
        } else {
            AnyShape(Capsule())
        }
    }

    @ViewBuilder
    private var borderOverlay: some View {
        if cardCorner {
            EmptyView()
        } else {
            Capsule()
                .strokeBorder(theme.border, lineWidth: 1)
        }
    }
}

@MainActor
public struct AudienceScore: View {
    private let score: Int
    private let text: String

    public init(score: Int, text: String) {
        self.score = score
        self.text = text
    }

    private var toneColor: Color {
        if score >= 82 {
            Hues.indigo300
        } else if score >= 70 {
            Color(.sRGB, red: 87 / 255, green: 161 / 255, blue: 129 / 255, opacity: 1)
        } else if score >= 60 {
            Color(.sRGB, red: 160 / 255, green: 185 / 255, blue: 116 / 255, opacity: 1)
        } else if score >= 40 {
            Color(.sRGB, red: 157 / 255, green: 135 / 255, blue: 65 / 255, opacity: 1)
        } else {
            Color(.sRGB, red: 180 / 255, green: 93 / 255, blue: 93 / 255, opacity: 1)
        }
    }

    public var body: some View {
        HStack(spacing: 6) {
            AkaruIconView(.heart, size: 12, tint: toneColor)
            Text(text)
                .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightSemibold))
                .tracking(AkaruTypography.badgeTrackingPoints(for: AkaruTypography.textSm))
                .foregroundStyle(toneColor)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
        }
        .padding(.horizontal, AkaruTokens.badgeLg / 2)
        .frame(height: AkaruTokens.badgeLg)
        .background(Color(.sRGB, red: 0, green: 0, blue: 0, opacity: 0.2), in: Capsule())
    }
}

@MainActor
public struct StatusPill: View {
    private let text: String

    public init(_ text: String) {
        self.text = text
    }

    public var body: some View {
        Text(text)
            .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium))
            .foregroundStyle(OverlayColors.light)
            .lineLimit(1)
            .fixedSize(horizontal: true, vertical: false)
            .padding(.horizontal, 8)
            .frame(height: AkaruTokens.badgeMd)
            .background(
                Color(.sRGB, red: 16 / 255, green: 16 / 255, blue: 22 / 255, opacity: 220 / 255),
                in: Capsule()
            )
    }
}

@MainActor
public struct AiringBadge: View {
    private let releasing: Bool

    public init(releasing: Bool = true) {
        self.releasing = releasing
    }

    public var body: some View {
        AkaruIconView(.signalTower, size: 14, tint: OverlayColors.light)
            .frame(width: AkaruTokens.badgeLg, height: AkaruTokens.badgeLg)
            .background(releasing ? Hues.indigo500 : Hues.zinc600, in: Circle())
    }
}

#Preview {
    VStack(alignment: .leading, spacing: 12) {
        HStack(spacing: 8) {
            SoftBadge("On Plex", tone: .info)
            SoftBadge("Local", tone: .success)
            SoftBadge("Filler", tone: .warning)
            SoftBadge("Failed", tone: .danger)
            SoftBadge("HDR", tone: .primary)
        }
        HStack(spacing: 8) {
            ScoreBadge(score: 92, text: "9.2")
            ScoreBadge(score: 76, text: "7.6")
            ScoreBadge(score: 64, text: "6.4")
            ScoreBadge(score: 48, text: "4.8")
            ScoreBadge(score: 30, text: "3.0")
            ScoreBadge(score: 85, text: "8.5", cardCorner: true)
        }
        HStack(spacing: 8) {
            AudienceScore(score: 84, text: "8.4")
            AudienceScore(score: 75, text: "7.5")
            StatusPill("Available")
            AiringBadge(releasing: true)
            AiringBadge(releasing: false)
        }
    }
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
