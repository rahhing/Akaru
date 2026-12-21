import SwiftUI

@MainActor
public struct ErrorStateView: View {
    private let title: String
    private let message: String
    private let detail: String?
    private let retryLabel: String?
    private let secondaryLabel: String?
    private let onRetry: (() -> Void)?
    private let onSecondary: (() -> Void)?

    public init(
        title: String = "Oops!",
        message: String,
        detail: String? = nil,
        retryLabel: String? = "Retry",
        secondaryLabel: String? = nil,
        onRetry: (() -> Void)? = nil,
        onSecondary: (() -> Void)? = nil
    ) {
        self.title = title
        self.message = message
        self.detail = detail
        self.retryLabel = retryLabel
        self.secondaryLabel = secondaryLabel
        self.onRetry = onRetry
        self.onSecondary = onSecondary
    }

    @Environment(\.akaruTheme) private var theme

    public var body: some View {
        VStack(spacing: 12) {
            AkaruIconView(.noticeWarning, size: 44, tint: Hues.red400)

            Text(title)
                .font(AkaruTypography.h3)
                .foregroundStyle(theme.ink)
                .multilineTextAlignment(.center)

            Text(message)
                .font(AkaruTypography.font(size: AkaruTypography.textSm))
                .foregroundStyle(theme.muted)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 420)

            if let detail, !detail.isEmpty {
                Text(detail)
                    .font(AkaruTypography.font(size: AkaruTypography.textXs))
                    .foregroundStyle(theme.mutedHighlight)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 420)
            }

            if (retryLabel != nil && onRetry != nil) || (secondaryLabel != nil && onSecondary != nil) {
                HStack(spacing: 8) {
                    if let secondaryLabel, let onSecondary {
                        AkaruButton(secondaryLabel, intent: .grayOutline, size: .md, action: onSecondary)
                    }
                    if let retryLabel, let onRetry {
                        AkaruButton(retryLabel, intent: .primarySubtle, size: .md, action: onRetry)
                    }
                }
                .padding(.top, 4)
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, minHeight: 220)
        .background(
            RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                .fill(theme.paper)
        )
        .overlay(
            RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                .strokeBorder(theme.border, lineWidth: 1)
        )
    }
}

#Preview {
    ErrorStateView(
        title: "Oops!",
        message: "Could not load metadata from the media server.",
        detail: "The server did not respond within 10 seconds.",
        secondaryLabel: "Choose source",
        onRetry: {},
        onSecondary: {}
    )
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
