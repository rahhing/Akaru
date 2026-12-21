import SwiftUI

@MainActor
public struct GenreChips: View {
    private let genres: [String]
    @Binding private var selectedIndex: Int
    private let alignment: Alignment
    private let focusedIndex: Int?
    private let onSelect: ((Int) -> Void)?

    public init(
        genres: [String],
        selectedIndex: Binding<Int>,
        alignment: Alignment = .center,
        focusedIndex: Int? = nil,
        onSelect: ((Int) -> Void)? = nil
    ) {
        self.genres = genres
        self._selectedIndex = selectedIndex
        self.alignment = alignment
        self.focusedIndex = focusedIndex
        self.onSelect = onSelect
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var hoveredIndex: Int?

    public var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: AkaruTokens.chipGap) {
                ForEach(Array(genres.enumerated()), id: \.offset) { index, genre in
                    chipView(genre: genre, index: index)
                }
            }
            .padding(.vertical, 16)
            .padding(.horizontal, 8)
            .frame(maxWidth: .infinity, alignment: alignment)
        }
        .frame(height: AkaruTokens.chipHeight + 32)
    }

    private func chipView(genre: String, index: Int) -> some View {
        let isCurrent = index == selectedIndex
        let isFocused = index == focusedIndex
        let isHovered = index == hoveredIndex

        return SwiftUI.Button {
            selectedIndex = index
            onSelect?(index)
        } label: {
            Text(genre)
                .font(
                    AkaruTypography.font(
                        size: AkaruTypography.textBase,
                        weight: isCurrent ? AkaruTypography.weightSemibold : AkaruTypography.weightMedium
                    )
                )
                .foregroundStyle(
                    isCurrent
                        ? theme.ink
                        : (isHovered || isFocused) ? theme.foreground : theme.muted
                )
                .padding(.horizontal, AkaruTokens.chipPadding)
                .frame(height: AkaruTokens.chipHeight)
                .background(
                    Capsule()
                        .fill(theme.ink.opacity(isCurrent ? 0.11 : (isFocused || isHovered) ? 0.07 : 0))
                )
                .overlay(
                    Capsule()
                        .strokeBorder(
                            theme.ink.opacity(isCurrent ? 0.17 : isHovered ? 0.11 : 0),
                            lineWidth: 1
                        )
                )
                .overlay {
                    FocusRing(shown: isFocused, radius: AkaruTokens.chipHeight / 2, spread: 2)
                }
                .animation(
                    AkaruMotion.resolving(AkaruMotion.fadeFastAnimation, reducedMotion: reduceMotion),
                    value: isCurrent
                )
        }
        .buttonStyle(GenreChipButtonStyle())
        .akaruHover { hovered in
            hoveredIndex = hovered ? index : (hoveredIndex == index ? nil : hoveredIndex)
        }
    }
}

private struct GenreChipButtonStyle: ButtonStyle {
    @Environment(\.akaruTheme) private var theme

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(
                Capsule()
                    .fill(theme.ink.opacity(configuration.isPressed ? 0.17 : 0))
            )
    }
}

#Preview {
    @Previewable @State var selected = 0
    GenreChips(
        genres: ["All", "Action", "Adventure", "Comedy", "Drama", "Fantasy", "Sci-Fi", "Slice of Life"],
        selectedIndex: $selected
    )
    .padding(.horizontal, 16)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
