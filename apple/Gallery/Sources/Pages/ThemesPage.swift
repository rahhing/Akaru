import AkaruUI
import SwiftUI

struct ThemesPage: View {
    let selectedTheme: Theme
    let onSelectTheme: (Theme) -> Void

    @Environment(\.akaruTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: AkaruTokens.sectionGap) {
            SectionHeader("Theme Presets", count: "\(Theme.all.count)")

            LazyVGrid(columns: [GridItem(.adaptive(minimum: 220), spacing: 14)], spacing: 14) {
                ForEach(Theme.all, id: \.id) { preset in
                    themeCard(for: preset)
                }
            }
        }
    }

    private func themeCard(for preset: Theme) -> some View {
        let isSelected = preset.id == selectedTheme.id

        return SwiftUI.Button {
            onSelectTheme(preset)
        } label: {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(preset.name)
                            .font(AkaruTypography.font(size: AkaruTypography.textBase, weight: AkaruTypography.weightSemibold))
                            .foregroundStyle(preset.ink)

                        Text(preset.isDark ? "Dark" : "Light")
                            .font(AkaruTypography.font(size: AkaruTypography.textXs))
                            .foregroundStyle(preset.muted)
                    }

                    Spacer(minLength: 0)

                    Circle()
                        .fill(preset.brand500)
                        .frame(width: 20, height: 20)
                        .overlay(
                            Circle()
                                .strokeBorder(preset.ring, lineWidth: isSelected ? 2 : 0)
                        )
                }

                HStack(spacing: 8) {
                    Text("Action")
                        .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium))
                        .foregroundStyle(preset.brandText)
                        .padding(.horizontal, 10)
                        .frame(height: 26)
                        .background(preset.brand50.opacity(0.11), in: Capsule())

                    ScoreBadge(score: 91, text: "9.1")
                        .akaruTheme(preset)

                    Spacer(minLength: 0)
                }

                HStack(spacing: 4) {
                    colorChip(preset.background)
                    colorChip(preset.paper)
                    colorChip(preset.foreground)
                    colorChip(preset.brand300)
                    colorChip(preset.brand500)
                    colorChip(preset.brand700)
                }
            }
            .padding(14)
            .background(preset.background, in: RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                    .strokeBorder(isSelected ? theme.ring : preset.border, lineWidth: isSelected ? 2 : 1)
            )
        }
        .buttonStyle(.plain)
    }

    private func colorChip(_ color: Color) -> some View {
        RoundedRectangle(cornerRadius: 4, style: .continuous)
            .fill(color)
            .frame(maxWidth: .infinity)
            .frame(height: 16)
            .overlay(
                RoundedRectangle(cornerRadius: 4, style: .continuous)
                    .strokeBorder(theme.border, lineWidth: 0.5)
            )
    }
}
