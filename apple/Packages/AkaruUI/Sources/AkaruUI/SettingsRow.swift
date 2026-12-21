import SwiftUI

@MainActor
public struct SettingsSectionCard<Content: View>: View {
    private let title: String
    private let intro: String
    private let icon: AkaruIcon
    private let content: Content

    public init(
        title: String,
        intro: String = "",
        icon: AkaruIcon,
        @ViewBuilder content: () -> Content
    ) {
        self.title = title
        self.intro = intro
        self.icon = icon
        self.content = content()
    }

    @Environment(\.akaruTheme) private var theme

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .center, spacing: 11) {
                AkaruIconView(icon, size: 15, tint: theme.brandText)
                    .frame(width: 26, height: 26)
                    .background(
                        RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous)
                            .fill(theme.brand500.opacity(0.15))
                    )

                Text(title)
                    .font(AkaruTypography.h4)
                    .foregroundStyle(theme.ink)
            }
            .frame(height: 26)

            if !intro.isEmpty {
                Text(intro)
                    .font(AkaruTypography.font(size: AkaruTypography.textSm))
                    .foregroundStyle(theme.mutedHighlight)
                    .fixedSize(horizontal: false, vertical: true)
            }

            content
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: AkaruTokens.settingsSectionRadius, style: .continuous)
                .fill(theme.paper.opacity(0.72))
        )
    }
}

@MainActor
public struct SettingsSidebarTab: View {
    private let label: String
    private let icon: AkaruIcon
    private let isCurrent: Bool
    private let isFocused: Bool
    private let action: () -> Void

    public init(
        label: String,
        icon: AkaruIcon,
        isCurrent: Bool = false,
        isFocused: Bool = false,
        action: @escaping () -> Void = {}
    ) {
        self.label = label
        self.icon = icon
        self.isCurrent = isCurrent
        self.isFocused = isFocused
        self.action = action
    }

    @Environment(\.akaruTheme) private var theme
    @State private var isHovered = false

    public var body: some View {
        SwiftUI.Button(action: action) {
            HStack(spacing: 10) {
                AkaruIconView(
                    icon,
                    size: 17,
                    tint: isCurrent ? theme.brandText : theme.mutedHighlight
                )
                Text(label)
                    .font(
                        AkaruTypography.font(
                            size: AkaruTypography.textSm,
                            weight: isCurrent ? AkaruTypography.weightSemibold : AkaruTypography.weightMedium
                        )
                    )
                    .foregroundStyle(isCurrent ? theme.ink : theme.mutedHighlight)
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10)
            .frame(height: AkaruTokens.settingsTabRowHeight)
            .background(
                RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous)
                    .fill(
                        (isCurrent || isFocused)
                            ? theme.subtleHighlight
                            : isHovered ? theme.subtle : .clear
                    )
            )
        }
        .buttonStyle(.plain)
        .akaruHover { hovered in
            isHovered = hovered
        }
    }
}

@MainActor
public struct SettingsRow: View {
    private let row: SettingRowItem
    private let onToggle: ((Bool) -> Void)?
    private let onSelectOption: ((String) -> Void)?
    private let onApplyText: ((String) -> Void)?
    private let onSliderChange: ((Double) -> Void)?
    private let onAction: (() -> Void)?

    public init(
        row: SettingRowItem,
        onToggle: ((Bool) -> Void)? = nil,
        onSelectOption: ((String) -> Void)? = nil,
        onApplyText: ((String) -> Void)? = nil,
        onSliderChange: ((Double) -> Void)? = nil,
        onAction: (() -> Void)? = nil
    ) {
        self.row = row
        self.onToggle = onToggle
        self.onSelectOption = onSelectOption
        self.onApplyText = onApplyText
        self.onSliderChange = onSliderChange
        self.onAction = onAction
    }

    @Environment(\.akaruTheme) private var theme
    @FocusState private var isTextFieldFocused: Bool
    @State private var isHovered = false
    @State private var draftText = ""
    @State private var draftToggle = false
    @State private var draftSlider: Double = 0
    @State private var initializedID = ""

    public var body: some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(row.label)
                    .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightMedium))
                    .foregroundStyle(theme.ink)

                if !row.detail.isEmpty {
                    Text(row.detail)
                        .font(AkaruTypography.font(size: AkaruTypography.textXs))
                        .foregroundStyle(theme.mutedHighlight)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }

            Spacer(minLength: 0)

            trailingControl
        }
        .padding(13)
        .frame(minHeight: AkaruTokens.settingsRowMinHeight)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(isHovered ? theme.gray900 : theme.ink.opacity(0.025))
        )
        .opacity(row.isEnabled ? 1 : 0.5)
        .akaruHover { hovered in
            isHovered = hovered
        }
        .onAppear {
            syncDraftState()
        }
        .onChange(of: row) { _, _ in
            syncDraftState()
        }
    }

    private func syncDraftState() {
        switch row.kind {
        case .toggle(let isOn):
            draftToggle = isOn
        case .textField(let value, _):
            if initializedID != row.id {
                draftText = value
                initializedID = row.id
            }
        case .slider(let value, _, _, _):
            draftSlider = value
        case .picker, .action:
            break
        }
    }

    @ViewBuilder
    private var trailingControl: some View {
        switch row.kind {
        case .toggle:
            ToggleSwitch(
                row.label,
                isOn: Binding(
                    get: { draftToggle },
                    set: { next in
                        draftToggle = next
                        onToggle?(next)
                    }
                ),
                isEnabled: row.isEnabled
            )

        case .picker(let selected, let options):
            Menu {
                ForEach(options, id: \.self) { option in
                    SwiftUI.Button {
                        onSelectOption?(option)
                    } label: {
                        if option == selected {
                            Label(option, systemImage: AkaruIcon.check.systemSymbolName)
                        } else {
                            Text(option)
                        }
                    }
                }
            } label: {
                HStack(spacing: 8) {
                    Text(selected)
                        .font(AkaruTypography.font(size: AkaruTypography.textSm))
                        .foregroundStyle(theme.ink)
                        .lineLimit(1)
                    AkaruIconView(.chevronDown, size: 14, tint: theme.muted)
                }
                .padding(.horizontal, 12)
                .frame(minWidth: 140)
                .frame(height: AkaruTokens.buttonLg)
                .background(
                    RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                        .fill(theme.ink.opacity(0.035))
                )
                .overlay(
                    RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                        .strokeBorder(theme.border, lineWidth: 1)
                )
            }
            .disabled(!row.isEnabled)

        case .textField(_, let applyLabel):
            HStack(spacing: 8) {
                TextField("", text: $draftText)
                    .textFieldStyle(.plain)
                    .focused($isTextFieldFocused)
                    .font(AkaruTypography.font(size: AkaruTypography.textSm))
                    .foregroundStyle(theme.ink)
                    .padding(.horizontal, 12)
                    .frame(width: 114, height: AkaruTokens.buttonLg)
                    .background(
                        RoundedRectangle(cornerRadius: 9, style: .continuous)
                            .fill(theme.ink.opacity(isTextFieldFocused ? 0.06 : 0.035))
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 9, style: .continuous)
                            .strokeBorder(
                                isTextFieldFocused ? theme.brandText.opacity(0.65) : theme.ink.opacity(0.12),
                                lineWidth: 1
                            )
                    )
                    .disabled(!row.isEnabled)

                AkaruButton(applyLabel, intent: .grayOutline, size: .lg, isEnabled: row.isEnabled) {
                    onApplyText?(draftText)
                }
            }

        case .action(let label):
            AkaruButton(label, intent: .grayOutline, size: .md, isEnabled: row.isEnabled) {
                onAction?()
            }

        case .slider(_, let range, let step, let valueLabel):
            HStack(spacing: 10) {
                #if os(tvOS)
                HStack(spacing: 6) {
                    AkaruIconButton(
                        icon: .minus,
                        accessibilityLabel: "Decrease \(row.label)",
                        intent: .grayOutline,
                        size: .sm,
                        isEnabled: row.isEnabled && draftSlider > range.lowerBound
                    ) {
                        let next = max(range.lowerBound, draftSlider - step)
                        draftSlider = next
                        onSliderChange?(next)
                    }
                    AkaruIconButton(
                        icon: .plus,
                        accessibilityLabel: "Increase \(row.label)",
                        intent: .grayOutline,
                        size: .sm,
                        isEnabled: row.isEnabled && draftSlider < range.upperBound
                    ) {
                        let next = min(range.upperBound, draftSlider + step)
                        draftSlider = next
                        onSliderChange?(next)
                    }
                }
                #else
                Slider(
                    value: Binding(
                        get: { draftSlider },
                        set: { next in
                            draftSlider = next
                            onSliderChange?(next)
                        }
                    ),
                    in: range,
                    step: step
                )
                .tint(theme.brand500)
                .frame(width: 140)
                .disabled(!row.isEnabled)
                #endif

                Text(valueLabel)
                    .font(AkaruTypography.font(size: AkaruTypography.textSm))
                    .foregroundStyle(theme.mutedHighlight)
                    .frame(width: 56, alignment: .trailing)
            }
        }
    }
}

#Preview {
    VStack(spacing: 16) {
        SettingsSectionCard(
            title: "Appearance",
            intro: "Choose how the navigation bar looks and where it sits.",
            icon: .sparkles
        ) {
            SettingsRow(
                row: SettingRowItem(
                    id: "expand-nav",
                    label: "Expand sidebar on hover",
                    detail: "Widen the icon rail to show labels when hovered.",
                    kind: .toggle(isOn: true)
                )
            )
            SettingsRow(
                row: SettingRowItem(
                    id: "banner-type",
                    label: "Home screen banner",
                    detail: "Pick where Home banner artwork comes from.",
                    kind: .picker(selected: "Dynamic", options: ["Dynamic", "Custom", "None"])
                )
            )
            SettingsRow(
                row: SettingRowItem(
                    id: "transparency",
                    label: "Navigation transparency",
                    kind: .slider(value: 35, range: 0...100, step: 5, valueLabel: "35%")
                )
            )
            SettingsRow(
                row: SettingRowItem(
                    id: "shortcut",
                    label: "Spotlight shortcut",
                    kind: .action(label: "Cmd+J")
                )
            )
        }
    }
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
