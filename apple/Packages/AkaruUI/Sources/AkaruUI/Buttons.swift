import SwiftUI

public enum ButtonIntent: Sendable, Hashable {
    case white
    case whiteSubtle
    case grayBasic
    case graySubtle
    case grayOutline
    case primarySubtle
    case danger

    public func fillColor(in theme: Theme, hovered: Bool, pressed: Bool) -> Color {
        switch self {
        case .white:
            theme.ink.opacity(pressed ? 0.78 : hovered ? 0.92 : 1)
        case .whiteSubtle:
            theme.ink.opacity(pressed ? 0.26 : hovered ? 0.20 : 0.14)
        case .graySubtle:
            theme.ink.opacity(pressed ? 0.23 : hovered ? 0.16 : 0.09)
        case .primarySubtle:
            theme.brand50.opacity(pressed ? 0.26 : hovered ? 0.19 : 0.11)
        case .danger:
            hovered ? Hues.red500 : Hues.red600
        case .grayBasic, .grayOutline:
            pressed ? theme.ink.opacity(0.18) : hovered ? theme.subtleHighlight : .clear
        }
    }

    public func inkColor(in theme: Theme) -> Color {
        switch self {
        case .white:
            theme.background
        case .primarySubtle:
            theme.brandText
        default:
            theme.ink
        }
    }
}

public enum AkaruButtonSize: Sendable, Hashable {
    case xs
    case sm
    case md
    case lg
    case xl

    public var height: CGFloat {
        switch self {
        case .xs: AkaruTokens.buttonXs
        case .sm: AkaruTokens.buttonSm
        case .md: AkaruTokens.buttonMd
        case .lg: AkaruTokens.buttonLg
        case .xl: AkaruTokens.buttonXl
        }
    }

    public var horizontalPadding: CGFloat {
        switch self {
        case .xs: 8
        case .sm: 10
        case .md: 12
        case .lg: 16
        case .xl: 24
        }
    }

    public var capsuleHorizontalPadding: CGFloat {
        max(horizontalPadding, height / 2)
    }

    public var fontSize: CGFloat {
        switch self {
        case .xs, .sm: AkaruTypography.textXs
        case .md, .lg: AkaruTypography.textSm
        case .xl: AkaruTypography.textBase
        }
    }
}

private struct AkaruButtonInteractionStyle: ButtonStyle {
    let isEnabled: Bool
    let pressScale: CGFloat
    let hoverScale: CGFloat
    let isHovered: Bool
    let reducedMotion: Bool
    let onPressedChange: (Bool) -> Void

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(
                reducedMotion
                    ? 1
                    : (configuration.isPressed && isEnabled ? pressScale : (isHovered && isEnabled ? hoverScale : 1))
            )
            .animation(
                AkaruMotion.resolving(AkaruMotion.easePress, reducedMotion: reducedMotion),
                value: configuration.isPressed
            )
            .onChange(of: configuration.isPressed) { _, newValue in
                onPressedChange(newValue)
            }
    }
}

@MainActor
public struct AkaruButton: View {
    private let title: String
    private let icon: AkaruIcon?
    private let iconAfter: Bool
    private let intent: ButtonIntent
    private let size: AkaruButtonSize
    private let isFocused: Bool
    private let isEnabled: Bool
    private let rounded: Bool
    private let glass: Bool
    private let paddingX: CGFloat?
    private let action: () -> Void

    public init(
        _ title: String,
        icon: AkaruIcon? = nil,
        iconAfter: Bool = false,
        intent: ButtonIntent = .graySubtle,
        size: AkaruButtonSize = .md,
        isFocused: Bool = false,
        isEnabled: Bool = true,
        rounded: Bool = false,
        glass: Bool = false,
        paddingX: CGFloat? = nil,
        action: @escaping () -> Void
    ) {
        self.title = title
        self.icon = icon
        self.iconAfter = iconAfter
        self.intent = intent
        self.size = size
        self.isFocused = isFocused
        self.isEnabled = isEnabled
        self.rounded = rounded
        self.glass = glass
        self.paddingX = paddingX
        self.action = action
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isHovered = false
    @State private var isPressed = false

    public var body: some View {
        let radius = rounded ? size.height / 2 : AkaruTokens.radius + 1
        let resolvedPaddingX = paddingX ?? (rounded ? size.capsuleHorizontalPadding : size.horizontalPadding)
        let ink = intent.inkColor(in: theme)
        let fill = intent.fillColor(in: theme, hovered: isHovered && isEnabled, pressed: isPressed && isEnabled)

        SwiftUI.Button {
            if isEnabled {
                action()
            }
        } label: {
            HStack(spacing: 8) {
                if let icon, !iconAfter {
                    AkaruIconView(icon, size: size.height * 0.45, tint: ink)
                }
                if !title.isEmpty {
                    Text(title)
                        .font(AkaruTypography.font(size: size.fontSize, weight: AkaruTypography.weightMedium))
                        .foregroundStyle(ink)
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)
                }
                if let icon, iconAfter {
                    AkaruIconView(icon, size: size.height * 0.45, tint: ink)
                }
            }
            .padding(.horizontal, resolvedPaddingX)
            .frame(height: size.height)
            .background {
                if glass {
                    ZStack {
                        RoundedRectangle(cornerRadius: radius, style: .continuous)
                            .fill(.ultraThinMaterial)
                        RoundedRectangle(cornerRadius: radius, style: .continuous)
                            .fill(fill)
                        RoundedRectangle(cornerRadius: radius, style: .continuous)
                            .strokeBorder(
                                theme.gray400.opacity(isHovered && isEnabled ? 0.3 : 0.16),
                                lineWidth: 1
                            )
                    }
                } else {
                    RoundedRectangle(cornerRadius: radius, style: .continuous)
                        .fill(fill)
                }
            }
            .overlay {
                if intent == .grayOutline {
                    RoundedRectangle(cornerRadius: radius, style: .continuous)
                        .strokeBorder(theme.ink.opacity(isHovered && isEnabled ? 0.25 : 0.13), lineWidth: 1)
                }
            }
            .overlay {
                ButtonRing(shown: isFocused, radius: radius)
            }
            .opacity(isEnabled ? 1 : 0.5)
        }
        .buttonStyle(
            AkaruButtonInteractionStyle(
                isEnabled: isEnabled,
                pressScale: 0.985,
                hoverScale: 1,
                isHovered: isHovered,
                reducedMotion: reduceMotion
            ) { pressed in
                isPressed = pressed
            }
        )
        .disabled(!isEnabled)
        .akaruHover { hovered in
            isHovered = hovered
        }
        .animation(
            AkaruMotion.resolving(AkaruMotion.easePress, reducedMotion: reduceMotion),
            value: isHovered
        )
    }
}

@MainActor
public struct AkaruIconButton: View {
    private let icon: AkaruIcon
    private let accessibilityLabel: String
    private let intent: ButtonIntent
    private let size: AkaruButtonSize
    private let iconSize: CGFloat?
    private let iconTint: Color?
    private let isFocused: Bool
    private let isEnabled: Bool
    private let glass: Bool
    private let action: () -> Void

    public init(
        icon: AkaruIcon,
        accessibilityLabel: String,
        intent: ButtonIntent = .graySubtle,
        size: AkaruButtonSize = .lg,
        iconSize: CGFloat? = nil,
        iconTint: Color? = nil,
        isFocused: Bool = false,
        isEnabled: Bool = true,
        glass: Bool = false,
        action: @escaping () -> Void
    ) {
        self.icon = icon
        self.accessibilityLabel = accessibilityLabel
        self.intent = intent
        self.size = size
        self.iconSize = iconSize
        self.iconTint = iconTint
        self.isFocused = isFocused
        self.isEnabled = isEnabled
        self.glass = glass
        self.action = action
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isHovered = false
    @State private var isPressed = false

    public var body: some View {
        let diameter = size.height
        let fill = intent.fillColor(in: theme, hovered: isHovered && isEnabled, pressed: isPressed && isEnabled)
        let resolvedTint = iconTint ?? intent.inkColor(in: theme)

        SwiftUI.Button {
            if isEnabled {
                action()
            }
        } label: {
            AkaruIconView(icon, size: iconSize ?? diameter * 0.5, tint: resolvedTint)
                .frame(width: diameter, height: diameter)
                .background {
                    if glass {
                        ZStack {
                            Circle().fill(.ultraThinMaterial)
                            Circle().fill(fill)
                            Circle().strokeBorder(
                                theme.gray400.opacity(isHovered && isEnabled ? 0.3 : 0.16),
                                lineWidth: 1
                            )
                        }
                    } else {
                        Circle().fill(fill)
                    }
                }
                .overlay {
                    if intent == .grayOutline {
                        Circle()
                            .strokeBorder(theme.ink.opacity(isHovered && isEnabled ? 0.25 : 0.13), lineWidth: 1)
                    }
                }
                .overlay {
                    ButtonRing(shown: isFocused, radius: diameter / 2)
                }
                .opacity(isEnabled ? 1 : 0.5)
        }
        .buttonStyle(
            AkaruButtonInteractionStyle(
                isEnabled: isEnabled,
                pressScale: 0.97,
                hoverScale: 1,
                isHovered: isHovered,
                reducedMotion: reduceMotion
            ) { pressed in
                isPressed = pressed
            }
        )
        .disabled(!isEnabled)
        .accessibilityLabel(accessibilityLabel)
        .akaruHover { hovered in
            isHovered = hovered
        }
        .animation(
            AkaruMotion.resolving(AkaruMotion.easePress, reducedMotion: reduceMotion),
            value: isHovered
        )
    }
}

@MainActor
public struct PillButton: View {
    private let title: String
    private let outline: Bool
    private let isFocused: Bool
    private let size: AkaruButtonSize
    private let action: () -> Void

    public init(
        _ title: String,
        outline: Bool = false,
        isFocused: Bool = false,
        size: AkaruButtonSize = .sm,
        action: @escaping () -> Void
    ) {
        self.title = title
        self.outline = outline
        self.isFocused = isFocused
        self.size = size
        self.action = action
    }

    public var body: some View {
        AkaruButton(
            title,
            intent: outline ? .grayOutline : .graySubtle,
            size: size,
            isFocused: isFocused,
            rounded: true,
            paddingX: size == .sm ? 10 : 12,
            action: action
        )
    }
}

@MainActor
public struct ToggleSwitch: View {
    private let label: String
    @Binding private var isOn: Bool
    private let isFocused: Bool
    private let isEnabled: Bool

    public init(
        _ label: String,
        isOn: Binding<Bool>,
        isFocused: Bool = false,
        isEnabled: Bool = true
    ) {
        self.label = label
        self._isOn = isOn
        self.isFocused = isFocused
        self.isEnabled = isEnabled
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isHovered = false

    public var body: some View {
        SwiftUI.Button {
            if isEnabled {
                isOn.toggle()
            }
        } label: {
            ZStack(alignment: isOn ? .trailing : .leading) {
                Capsule()
                    .fill(isOn ? theme.brand600 : theme.subtle)
                    .overlay(
                        Capsule()
                            .strokeBorder(
                                isFocused
                                    ? theme.ring
                                    : theme.ink.opacity(isHovered && isEnabled ? 0.24 : 0.12),
                                lineWidth: 1
                            )
                    )
                Circle()
                    .fill(isOn ? theme.background : theme.mutedHighlight)
                    .frame(width: 20, height: 20)
                    .padding(4)
            }
            .frame(width: 48, height: 28)
            .opacity(isEnabled ? 1 : 0.5)
        }
        .buttonStyle(.plain)
        .disabled(!isEnabled)
        .accessibilityLabel(label)
        .accessibilityValue(isOn ? "On" : "Off")
        .akaruHover { hovered in
            isHovered = hovered
        }
        .animation(
            AkaruMotion.resolving(.easeOut(duration: AkaruMotion.toggleSwitchThumbDuration), reducedMotion: reduceMotion),
            value: isOn
        )
    }
}

@MainActor
public struct CapsuleToolbar<Content: View>: View {
    private let spacing: CGFloat
    private let content: Content

    public init(
        spacing: CGFloat = 6,
        @ViewBuilder content: () -> Content
    ) {
        self.spacing = spacing
        self.content = content()
    }

    @Environment(\.akaruTheme) private var theme

    public var body: some View {
        HStack(spacing: spacing) {
            content
        }
        .padding(.horizontal, AkaruTokens.capsuleToolbarPadding)
        .frame(height: AkaruTokens.capsuleToolbarHeight)
        .background(theme.popup, in: Capsule())
        .overlay(
            Capsule()
                .strokeBorder(theme.border, lineWidth: 1)
        )
        .shadow(color: OverlayColors.dark.opacity(0.4), radius: 24)
    }
}

@MainActor
public struct DownloadButton: View {
    private let status: DownloadStatus
    private let accessibilityLabel: String
    private let isEnabled: Bool
    private let isFocused: Bool
    private let action: () -> Void

    public init(
        status: DownloadStatus,
        accessibilityLabel: String = "Download",
        isEnabled: Bool = true,
        isFocused: Bool = false,
        action: @escaping () -> Void
    ) {
        self.status = status
        self.accessibilityLabel = accessibilityLabel
        self.isEnabled = isEnabled
        self.isFocused = isFocused
        self.action = action
    }

    @Environment(\.akaruTheme) private var theme

    private var isFailed: Bool {
        status.phase == .failed || status.phase == .rejected
    }

    private var isDone: Bool {
        status.phase == .done
    }

    private var isQueued: Bool {
        status.phase == .queued
    }

    private var isRunning: Bool {
        status.phase == .running
    }

    private var isPaused: Bool {
        status.phase == .paused
    }

    private var icon: AkaruIcon {
        if isDone { .circleCheck }
        else if isFailed { .refresh }
        else if isPaused { .play }
        else { .downloads }
    }

    private var iconTint: Color {
        if isDone { Hues.green400 }
        else if isFailed { Hues.red400 }
        else if isQueued { theme.mutedHighlight }
        else { theme.ink }
    }

    public var body: some View {
        ZStack {
            AkaruIconButton(
                icon: icon,
                accessibilityLabel: accessibilityLabel,
                intent: .grayBasic,
                size: .sm,
                iconSize: isDone ? 22 : 16,
                iconTint: iconTint,
                isFocused: isFocused,
                isEnabled: isEnabled,
                action: action
            )

            if isQueued || isRunning || isPaused {
                Circle()
                    .strokeBorder(theme.muted.opacity(isQueued ? 0.5 : 0.3), lineWidth: 2)
                    .allowsHitTesting(false)
            }

            if (isRunning || isPaused) && status.fraction > 0 {
                Circle()
                    .trim(from: 0, to: min(max(status.fraction, 0), 0.9999))
                    .stroke(
                        theme.brandText,
                        style: StrokeStyle(lineWidth: 2, lineCap: .round)
                    )
                    .rotationEffect(.degrees(-90))
                    .padding(1)
                    .allowsHitTesting(false)
            }
        }
        .frame(width: AkaruTokens.buttonSm, height: AkaruTokens.buttonSm)
    }
}

#Preview {
    VStack(alignment: .leading, spacing: 16) {
        HStack(spacing: 10) {
            AkaruButton("Watch now", icon: .play, intent: .white, size: .lg, rounded: true) {}
            AkaruButton("Continue", icon: .play, intent: .whiteSubtle, size: .md) {}
            AkaruButton("Add to list", icon: .plus, intent: .primarySubtle, size: .md) {}
            AkaruButton("Preview", intent: .grayOutline, size: .sm, rounded: true) {}
            AkaruButton("Delete", icon: .trash, intent: .danger, size: .sm) {}
            AkaruButton("Disabled", intent: .graySubtle, size: .md, isEnabled: false) {}
        }
        HStack(spacing: 10) {
            AkaruIconButton(icon: .play, accessibilityLabel: "Play", intent: .white) {}
            AkaruIconButton(icon: .settings, accessibilityLabel: "Settings", intent: .graySubtle, glass: true) {}
            AkaruIconButton(icon: .close, accessibilityLabel: "Close", intent: .grayOutline, isFocused: true) {}
            PillButton("Preview", outline: true) {}
            DownloadButton(status: DownloadStatus(phase: .idle)) {}
            DownloadButton(status: DownloadStatus(phase: .queued)) {}
            DownloadButton(status: DownloadStatus(phase: .running, fraction: 0.65)) {}
            DownloadButton(status: DownloadStatus(phase: .done)) {}
            DownloadButton(status: DownloadStatus(phase: .failed)) {}
        }
        CapsuleToolbar {
            AkaruIconButton(icon: .skipBack, accessibilityLabel: "Previous", intent: .grayBasic, size: .sm) {}
            AkaruIconButton(icon: .play, accessibilityLabel: "Play", intent: .grayBasic, size: .sm) {}
            AkaruIconButton(icon: .skipForward, accessibilityLabel: "Next", intent: .grayBasic, size: .sm) {}
        }
    }
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
