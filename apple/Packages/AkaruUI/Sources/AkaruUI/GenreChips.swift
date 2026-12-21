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
        GeometryReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: AkaruTokens.chipGap) {
                    ForEach(Array(genres.enumerated()), id: \.offset) { index, genre in
                        chipView(genre: genre, index: index)
                    }
                }
                .padding(.vertical, 16)
                .padding(.horizontal, 8)
                .frame(minWidth: proxy.size.width, alignment: alignment)
            }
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
        }
        .buttonStyle(
            GenreChipButtonStyle(
                isCurrent: isCurrent,
                isFocused: isFocused,
                isHovered: isHovered,
                reducedMotion: reduceMotion
            )
        )
        .akaruHover { hovered in
            hoveredIndex = hovered ? index : (hoveredIndex == index ? nil : hoveredIndex)
        }
    }
}

private struct GenreChipButtonStyle: ButtonStyle {
    let isCurrent: Bool
    let isFocused: Bool
    let isHovered: Bool
    let reducedMotion: Bool

    @Environment(\.akaruTheme) private var theme

    func makeBody(configuration: Configuration) -> some View {
        let fillAlpha: Double = configuration.isPressed
            ? 0.17
            : isCurrent ? 0.11 : (isFocused || isHovered) ? 0.07 : 0
        let borderAlpha: Double = isCurrent ? 0.17 : isHovered ? 0.11 : 0

        configuration.label
            .background(
                Capsule()
                    .fill(theme.ink.opacity(fillAlpha))
            )
            .overlay(
                Capsule()
                    .strokeBorder(theme.ink.opacity(borderAlpha), lineWidth: 1)
            )
            .overlay {
                FocusRing(shown: isFocused, radius: AkaruTokens.chipHeight / 2, spread: 2)
            }
            .animation(
                AkaruMotion.resolving(AkaruMotion.fadeFastAnimation, reducedMotion: reducedMotion),
                value: isCurrent || isHovered || isFocused || configuration.isPressed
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
