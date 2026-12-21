import SwiftUI

@MainActor
public struct SegmentedControl: View {
    private let items: [String]
    @Binding private var selectedIndex: Int
    private let outlined: Bool
    private let glass: Bool
    private let focusedIndex: Int?
    private let onSelect: ((Int) -> Void)?

    public init(
        items: [String],
        selectedIndex: Binding<Int>,
        outlined: Bool = true,
        glass: Bool = false,
        focusedIndex: Int? = nil,
        onSelect: ((Int) -> Void)? = nil
    ) {
        self.items = items
        self._selectedIndex = selectedIndex
        self.outlined = outlined
        self.glass = glass
        self.focusedIndex = focusedIndex
        self.onSelect = onSelect
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Namespace private var pillNamespace
    @State private var hoveredIndex: Int?

    public var body: some View {
        HStack(spacing: 0) {
            ForEach(Array(items.enumerated()), id: \.offset) { index, label in
                segmentButton(label: label, index: index)
            }
        }
        .padding(2)
        .frame(height: AkaruTokens.chipHeight + 2)
        .background {
            if glass {
                ZStack {
                    Capsule().fill(.ultraThinMaterial)
                    Capsule().fill(theme.background.opacity(0.28))
                }
            } else {
                Capsule().fill(.clear)
            }
        }
        .overlay {
            if outlined {
                Capsule()
                    .strokeBorder(theme.ink.opacity(glass ? 0.13 : 0.08), lineWidth: 1)
            }
        }
    }

    private func segmentButton(label: String, index: Int) -> some View {
        let isCurrent = index == selectedIndex
        let isFocused = index == focusedIndex
        let isHovered = index == hoveredIndex

        let segmentHeight = AkaruTokens.chipHeight - 2

        return SwiftUI.Button {
            withAnimation(AkaruMotion.resolving(AkaruMotion.springPill, reducedMotion: reduceMotion)) {
                selectedIndex = index
            }
            onSelect?(index)
        } label: {
            Text(label)
                .font(
                    AkaruTypography.font(
                        size: AkaruTypography.textSm,
                        weight: isCurrent ? AkaruTypography.weightSemibold : AkaruTypography.weightMedium
                    )
                )
                .foregroundStyle(
                    (isCurrent || isFocused)
                        ? theme.ink
                        : isHovered ? theme.foreground : theme.muted
                )
                .padding(.horizontal, AkaruTokens.segmentPaddingX)
                .frame(height: segmentHeight)
                .background {
                    if isCurrent {
                        Capsule()
                            .fill(theme.ink.opacity(glass ? 0.16 : 0.09))
                            .overlay {
                                if outlined {
                                    Capsule()
                                        .strokeBorder(theme.ink.opacity(0.09), lineWidth: 1)
                                }
                            }
                            .matchedGeometryEffect(id: "activeSegmentPill", in: pillNamespace)
                    }
                }
                .overlay {
                    FocusRing(shown: isFocused, radius: segmentHeight / 2, spread: 0)
                }
        }
        .buttonStyle(
            SegmentedTriggerButtonStyle(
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

private struct SegmentedTriggerButtonStyle: ButtonStyle {
    let isCurrent: Bool
    let isFocused: Bool
    let isHovered: Bool
    let reducedMotion: Bool

    @Environment(\.akaruTheme) private var theme

    func makeBody(configuration: Configuration) -> some View {
        let fillAlpha: Double = configuration.isPressed
            ? 0.13
            : (isFocused || (isHovered && !isCurrent)) ? 0.08 : 0

        configuration.label
            .background(
                Capsule()
                    .fill(theme.ink.opacity(fillAlpha))
            )
            .animation(
                AkaruMotion.resolving(AkaruMotion.fadeFastAnimation, reducedMotion: reducedMotion),
                value: isHovered || isFocused || configuration.isPressed
            )
    }
}

#Preview {
    @Previewable @State var tab = 0
    VStack(spacing: 20) {
        SegmentedControl(items: ["Anime", "Schedule", "Manga", "Movies & TV"], selectedIndex: $tab)
        SegmentedControl(items: ["Queue", "Saved", "Rules"], selectedIndex: $tab, glass: true)
    }
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
