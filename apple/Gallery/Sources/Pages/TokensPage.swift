import AkaruUI
import SwiftUI

struct TokensPage: View {
    @Environment(\.akaruTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: AkaruTokens.sectionGap) {
            SectionHeader("Tokens & Typography", count: "Inter + Scale")

            GalleryGroupCard("Surface & Semantic Colors") {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 110), spacing: 10)], spacing: 10) {
                    swatchCell("background", color: theme.background)
                    swatchCell("paper", color: theme.paper)
                    swatchCell("paperLighter", color: theme.paperLighter)
                    swatchCell("popup", color: theme.popup)
                    swatchCell("hoverFrom", color: theme.hoverFrom)
                    swatchCell("ink", color: theme.ink)
                    swatchCell("foreground", color: theme.foreground)
                    swatchCell("muted", color: theme.muted)
                    swatchCell("subtle", color: theme.subtle)
                    swatchCell("brandText", color: theme.brandText)
                    swatchCell("ring", color: theme.ring)
                    swatchCell("mediaAccent", color: theme.mediaAccent)
                    swatchCell("statusSuccess", color: theme.statusSuccess)
                    swatchCell("statusError", color: theme.statusError)
                }
            }

            GalleryGroupCard("Brand & Gray Scales") {
                VStack(alignment: .leading, spacing: 10) {
                    scaleRow(
                        "Brand",
                        colors: [
                            theme.brand50, theme.brand100, theme.brand200, theme.brand300,
                            theme.brand400, theme.brand500, theme.brand600, theme.brand700,
                            theme.brand800, theme.brand900, theme.brand950,
                        ]
                    )

                    scaleRow(
                        "Gray",
                        colors: [
                            theme.gray50, theme.gray100, theme.gray200, theme.gray300,
                            theme.gray400, theme.gray500, theme.gray600, theme.gray700,
                            theme.gray800, theme.gray900, theme.gray950,
                        ]
                    )

                    scaleRow(
                        "Hues",
                        colors: [
                            Hues.red400, Hues.orange400, Hues.amber400, Hues.yellow400,
                            Hues.lime400, Hues.green400, Hues.emerald400, Hues.blue400,
                            Hues.indigo400, Hues.purple400, Hues.pink400,
                        ]
                    )
                }
            }

            GalleryGroupCard("Typography Scale") {
                VStack(alignment: .leading, spacing: 10) {
                    typeSample("h1Compact (36pt / 800)", font: AkaruTypography.h1Compact, tracking: AkaruTypography.tightTracking(for: AkaruTypography.text4xl))
                    typeSample("h2 (30pt / 700)", font: AkaruTypography.h2, tracking: AkaruTypography.tightTracking(for: AkaruTypography.text3xl))
                    typeSample("h3 (24pt / 600)", font: AkaruTypography.h3)
                    typeSample("h4 (20pt / 600)", font: AkaruTypography.h4)
                    typeSample("topMenu (18.4pt / 600)", font: AkaruTypography.topMenu)
                    typeSample("cardTitle (16pt / 500)", font: AkaruTypography.cardTitle)
                    typeSample("meta (14pt / 400)", font: AkaruTypography.meta, color: theme.muted)
                    typeSample("help (13.28pt / 400)", font: AkaruTypography.help, color: theme.mutedHighlight)
                    typeSample("badge (12pt / 600)", font: AkaruTypography.badge, tracking: AkaruTypography.badgeTrackingPoints(for: AkaruTypography.textXs))
                }
            }

            GalleryGroupCard("Radii & Icons") {
                VStack(alignment: .leading, spacing: 12) {
                    HStack(spacing: 10) {
                        radiusBox("md 6", radius: AkaruTokens.radiusMd)
                        radiusBox("base 8", radius: AkaruTokens.radius)
                        radiusBox("lg 12", radius: AkaruTokens.radiusLg)
                        radiusBox("xl 16", radius: AkaruTokens.radiusXl)
                        radiusBox("2xl 24", radius: AkaruTokens.radius2xl)
                    }

                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 42), spacing: 8)], spacing: 8) {
                        ForEach(
                            [
                                AkaruIcon.home, .libraries, .schedule, .lists, .discover, .search,
                                .extensions, .downloads, .settings, .play, .pause, .skipBack,
                                .skipForward, .heart, .star, .starSolid, .signalTower, .sparkles,
                            ],
                            id: \.self
                        ) { icon in
                            AkaruIconView(icon, size: 18, tint: theme.foreground)
                                .frame(width: 36, height: 36)
                                .background(theme.subtle, in: RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous))
                        }
                    }
                }
            }
        }
    }

    private func swatchCell(_ label: String, color: Color) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous)
                .fill(color)
                .frame(height: 36)
                .overlay(
                    RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous)
                        .strokeBorder(theme.border, lineWidth: 1)
                )

            Text(label)
                .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium))
                .foregroundStyle(theme.foreground)
                .lineLimit(1)
        }
    }

    private func scaleRow(_ title: String, colors: [Color]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title)
                .font(AkaruTypography.fieldLabel)
                .foregroundStyle(theme.foreground)

            HStack(spacing: 4) {
                ForEach(Array(colors.enumerated()), id: \.offset) { _, color in
                    RoundedRectangle(cornerRadius: 4, style: .continuous)
                        .fill(color)
                        .frame(maxWidth: .infinity)
                        .frame(height: 26)
                }
            }
        }
    }

    private func typeSample(
        _ text: String,
        font: Font,
        tracking: CGFloat = 0,
        color: Color? = nil
    ) -> some View {
        Text(text)
            .font(font)
            .tracking(tracking)
            .foregroundStyle(color ?? theme.ink)
            .lineLimit(1)
    }

    private func radiusBox(_ label: String, radius: CGFloat) -> some View {
        Text(label)
            .font(AkaruTypography.font(size: AkaruTypography.textXs))
            .foregroundStyle(theme.foreground)
            .frame(maxWidth: .infinity)
            .frame(height: 44)
            .background(theme.subtle, in: RoundedRectangle(cornerRadius: radius, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: radius, style: .continuous)
                    .strokeBorder(theme.border, lineWidth: 1)
            )
    }
}
