import SwiftUI

@MainActor
public struct EmptyStateView: View {
    private let icon: AkaruIcon
    private let heading: String
    private let message: String
    private let actionTitle: String?
    private let onAction: (() -> Void)?

    public init(
        icon: AkaruIcon = .film,
        heading: String = "Nothing to see",
        message: String = "",
        actionTitle: String? = nil,
        onAction: (() -> Void)? = nil
    ) {
        self.icon = icon
        self.heading = heading
        self.message = message
        self.actionTitle = actionTitle
        self.onAction = onAction
    }

    @Environment(\.akaruTheme) private var theme

    public var body: some View {
        VStack(spacing: 10) {
            AkaruIconView(icon, size: 40, tint: theme.muted)

            Text(heading)
                .font(AkaruTypography.h4)
                .foregroundStyle(theme.ink)
                .multilineTextAlignment(.center)

            if !message.isEmpty {
                Text(message)
                    .font(AkaruTypography.font(size: AkaruTypography.textSm))
                    .foregroundStyle(theme.muted)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 420)
            }

            if let actionTitle, !actionTitle.isEmpty, let onAction {
                AkaruButton(actionTitle, intent: .grayOutline, size: .md, action: onAction)
                    .padding(.top, 4)
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, minHeight: 196)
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
    VStack(spacing: 16) {
        EmptyStateView(
            icon: .downloads,
            heading: "No downloads queued",
            message: "Queued episodes, chapters, and offline sync transfers appear here."
        )
        EmptyStateView(
            icon: .libraries,
            heading: "Nothing to see",
            message: "Connect a media server or add a local folder to browse your collection.",
            actionTitle: "Add media source",
            onAction: {}
        )
    }
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
