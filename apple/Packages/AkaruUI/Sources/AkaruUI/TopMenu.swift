import SwiftUI

@MainActor
public struct TopMenu<Trailing: View>: View {
    private let items: [TopMenuOption]
    private let currentID: Int
    private let focusedID: Int?
    private let isCompact: Bool
    private let onSelect: (Int) -> Void
    private let trailing: Trailing

    public init(
        items: [TopMenuOption],
        currentID: Int,
        focusedID: Int? = nil,
        isCompact: Bool = false,
        onSelect: @escaping (Int) -> Void = { _ in },
        @ViewBuilder trailing: () -> Trailing
    ) {
        self.items = items
        self.currentID = currentID
        self.focusedID = focusedID
        self.isCompact = isCompact
        self.onSelect = onSelect
        self.trailing = trailing()
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var hoveredID: Int?

    public var body: some View {
        HStack(alignment: .center, spacing: AkaruTokens.topBarGap) {
            ViewThatFits(in: .horizontal) {
                itemRow(compact: isCompact)
                itemRow(compact: true)
                overflowMenu
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            trailing
        }
        .padding(.horizontal, AkaruTokens.topBarPadding)
        .frame(height: AkaruTokens.topBarHeight)
    }

    private func itemRow(compact: Bool) -> some View {
        HStack(spacing: 0) {
            ForEach(items) { item in
                menuButton(item, compact: compact)
            }
        }
        .fixedSize(horizontal: true, vertical: false)
    }

    private var overflowMenu: some View {
        Menu {
            Picker(selection: Binding(get: { currentID }, set: { onSelect($0) })) {
                ForEach(items) { item in
                    Text(item.label).tag(item.id)
                }
            } label: {
                EmptyView()
            }
        } label: {
            HStack(spacing: 6) {
                Text(items.first { $0.id == currentID }?.label ?? items.first?.label ?? "")
                    .font(AkaruTypography.topMenu)
                    .foregroundStyle(theme.ink)
                    .lineLimit(1)
                AkaruIconView(.chevronDown, size: 16, tint: theme.muted)
            }
            .padding(.horizontal, AkaruTokens.topMenuCompactItemPadding)
            .frame(height: AkaruTokens.topMenuItemHeight)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Navigation")
    }

    private func menuButton(_ item: TopMenuOption, compact: Bool) -> some View {
        let isCurrent = item.id == currentID
        let isFocused = item.id == focusedID
        let isHovered = item.id == hoveredID
        let horizontalPadding = compact
            ? AkaruTokens.topMenuCompactItemPadding
            : AkaruTokens.topMenuItemPadding

        return SwiftUI.Button {
            onSelect(item.id)
        } label: {
            Text(item.label)
                .font(AkaruTypography.topMenu)
                .foregroundStyle(
                    isCurrent
                        ? theme.ink
                        : (isHovered || isFocused) ? theme.foreground : theme.muted
                )
                .lineLimit(1)
                .fixedSize()
                .padding(.horizontal, horizontalPadding)
                .frame(height: AkaruTokens.topMenuItemHeight)
                .background(
                    RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous)
                        .fill(isFocused ? theme.subtle : .clear)
                )
                .animation(
                    AkaruMotion.resolving(AkaruMotion.fadeFastAnimation, reducedMotion: reduceMotion),
                    value: isCurrent || isHovered || isFocused
                )
        }
        .buttonStyle(.plain)
        .akaruHover { hovered in
            hoveredID = hovered ? item.id : (hoveredID == item.id ? nil : hoveredID)
        }
    }
}

public extension TopMenu where Trailing == EmptyView {
    init(
        items: [TopMenuOption],
        currentID: Int,
        focusedID: Int? = nil,
        isCompact: Bool = false,
        onSelect: @escaping (Int) -> Void = { _ in }
    ) {
        self.init(
            items: items,
            currentID: currentID,
            focusedID: focusedID,
            isCompact: isCompact,
            onSelect: onSelect
        ) {
            EmptyView()
        }
    }
}

#Preview {
    VStack(spacing: 16) {
        TopMenu(
            items: [
                TopMenuOption(id: 0, label: "Home"),
                TopMenuOption(id: 1, label: "Libraries"),
                TopMenuOption(id: 2, label: "Schedule"),
                TopMenuOption(id: 3, label: "My lists"),
                TopMenuOption(id: 4, label: "Discover"),
            ],
            currentID: 0
        ) {
            AkaruIconButton(icon: .search, accessibilityLabel: "Search", intent: .graySubtle, size: .sm, glass: true) {}
        }
        TopMenu(
            items: [
                TopMenuOption(id: 0, label: "Home"),
                TopMenuOption(id: 1, label: "Libraries"),
                TopMenuOption(id: 2, label: "Discover"),
            ],
            currentID: 2,
            isCompact: true
        )
    }
    .background(Theme.default.background)
    .akaruTheme(.default)
}
