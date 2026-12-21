import SwiftUI

@MainActor
public struct ToastCard: View {
    private let notice: NoticeItem
    private let isFloating: Bool
    private let onAction: (() -> Void)?
    private let onDismiss: (() -> Void)?

    public init(
        notice: NoticeItem,
        isFloating: Bool = true,
        onAction: (() -> Void)? = nil,
        onDismiss: (() -> Void)? = nil
    ) {
        self.notice = notice
        self.isFloating = isFloating
        self.onAction = onAction
        self.onDismiss = onDismiss
    }

    @Environment(\.akaruTheme) private var theme

    private var accentColor: Color {
        switch notice.tone {
        case .warning:
            theme.isDark ? Hues.amber300 : Hues.amber800
        case .success:
            theme.isDark ? Hues.green300 : Hues.green700
        case .error:
            theme.isDark ? Hues.red300 : Hues.red700
        case .info:
            theme.isDark ? Hues.blue300 : Hues.blue700
        }
    }

    private var surfaceColor: Color {
        switch notice.tone {
        case .warning:
            theme.isDark
                ? Color(.sRGB, red: 36 / 255, green: 26 / 255, blue: 16 / 255, opacity: 1)
                : Color(.sRGB, red: 255 / 255, green: 246 / 255, blue: 232 / 255, opacity: 1)
        case .success:
            theme.isDark
                ? Color(.sRGB, red: 19 / 255, green: 37 / 255, blue: 27 / 255, opacity: 1)
                : Color(.sRGB, red: 237 / 255, green: 249 / 255, blue: 240 / 255, opacity: 1)
        case .error:
            theme.isDark
                ? Color(.sRGB, red: 43 / 255, green: 23 / 255, blue: 27 / 255, opacity: 1)
                : Color(.sRGB, red: 255 / 255, green: 242 / 255, blue: 243 / 255, opacity: 1)
        case .info:
            theme.isDark
                ? Color(.sRGB, red: 21 / 255, green: 28 / 255, blue: 41 / 255, opacity: 1)
                : Color(.sRGB, red: 241 / 255, green: 246 / 255, blue: 255 / 255, opacity: 1)
        }
    }

    private var icon: AkaruIcon {
        switch notice.tone {
        case .success: .circleCheck
        case .warning, .error: .noticeWarning
        case .info: .noticeInfo
        }
    }

    private var isCooldownEnded: Bool {
        notice.statusText == "Cooldown ended"
    }

    private var isActiveNonFloating: Bool {
        !isFloating && notice.statusText != nil && !isCooldownEnded
    }

    public var body: some View {
        HStack(alignment: .top, spacing: 10) {
            AkaruIconView(icon, size: 18, tint: accentColor)

            VStack(alignment: .leading, spacing: 5) {
                Text(notice.heading)
                    .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightSemibold))
                    .foregroundStyle(theme.ink)
                    .lineLimit(3)

                if !notice.detail.isEmpty {
                    Text(notice.detail)
                        .font(AkaruTypography.font(size: AkaruTypography.textXs))
                        .foregroundStyle(theme.foreground)
                        .fixedSize(horizontal: false, vertical: true)
                }

                if let statusText = notice.statusText, !statusText.isEmpty {
                    Text(statusText)
                        .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium))
                        .foregroundStyle(isCooldownEnded ? theme.mutedHighlight : accentColor)
                }

                if let actionTitle = notice.actionTitle, !actionTitle.isEmpty, let onAction {
                    AkaruButton(actionTitle, intent: .graySubtle, size: .xs, action: onAction)
                }
            }

            Spacer(minLength: 0)

            if isFloating, let onDismiss {
                AkaruIconButton(
                    icon: .close,
                    accessibilityLabel: "Dismiss notification",
                    intent: .grayBasic,
                    size: .xs,
                    action: onDismiss
                )
            }
        }
        .padding(AkaruTokens.toastPadding)
        .background(
            RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                .fill(isFloating ? surfaceColor : (isActiveNonFloating ? accentColor.opacity(0.08) : theme.subtle))
        )
        .overlay {
            if isFloating {
                RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                    .strokeBorder(accentColor.opacity(0.24), lineWidth: 1)
            }
        }
        .shadow(
            color: isFloating ? OverlayColors.dark.opacity(0.4) : .clear,
            radius: isFloating ? 10 : 0,
            y: isFloating ? 6 : 0
        )
    }
}

@MainActor
public struct ToastStack: View {
    private let notices: [NoticeItem]
    private let maxVisible: Int
    private let onAction: (NoticeItem) -> Void
    private let onDismiss: (NoticeItem) -> Void

    public init(
        notices: [NoticeItem],
        maxVisible: Int = 4,
        onAction: @escaping (NoticeItem) -> Void = { _ in },
        onDismiss: @escaping (NoticeItem) -> Void = { _ in }
    ) {
        self.notices = notices
        self.maxVisible = maxVisible
        self.onAction = onAction
        self.onDismiss = onDismiss
    }

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public var body: some View {
        VStack(spacing: AkaruTokens.toastSpacing) {
            ForEach(Array(notices.prefix(maxVisible))) { notice in
                ToastCard(
                    notice: notice,
                    isFloating: true,
                    onAction: notice.actionTitle == nil ? nil : { onAction(notice) },
                    onDismiss: { onDismiss(notice) }
                )
                .transition(.opacity.combined(with: .scale(scale: 0.96)))
            }
        }
        .frame(maxWidth: AkaruTokens.toastWidth)
        .animation(
            AkaruMotion.resolving(.easeInOut(duration: AkaruMotion.modal), reducedMotion: reduceMotion),
            value: notices
        )
    }
}

#Preview {
    ToastStack(
        notices: [
            NoticeItem(
                id: 1,
                heading: "Library scan complete",
                detail: "Matched 14 new episodes in Anime.",
                tone: .success,
                actionTitle: "Open title"
            ),
            NoticeItem(
                id: 2,
                heading: "AniList rate limit reached",
                detail: "Cooling down before retrying.",
                tone: .warning,
                statusText: "22s remaining"
            ),
            NoticeItem(
                id: 3,
                heading: "Server unreachable",
                detail: "Could not connect to media server.",
                tone: .error
            ),
            NoticeItem(
                id: 4,
                heading: "Sync queued",
                detail: "Changes will upload when online.",
                tone: .info
            ),
        ]
    )
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
