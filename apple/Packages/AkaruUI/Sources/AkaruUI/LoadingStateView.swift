import SwiftUI

@MainActor
public struct WaitingIndicator: View {
    private let status: String
    private let isActive: Bool
    private let isFailed: Bool

    public init(
        status: String,
        isActive: Bool = true,
        isFailed: Bool = false
    ) {
        self.status = status
        self.isActive = isActive
        self.isFailed = isFailed
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var pulse = false

    private var dotColor: Color {
        if isFailed { Hues.red400 }
        else if isActive { theme.brand400 }
        else { theme.muted }
    }

    public var body: some View {
        HStack(spacing: 12) {
            Circle()
                .fill(dotColor)
                .frame(width: 10, height: 10)
                .opacity(isActive && !reduceMotion ? (pulse ? 1 : 0.45) : 1)

            Text(status)
                .font(AkaruTypography.font(size: AkaruTypography.textSm))
                .foregroundStyle(isFailed ? Hues.red300 : theme.foreground)
                .fixedSize(horizontal: false, vertical: true)

            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .frame(height: 56)
        .background(
            RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                .fill(theme.gray900)
        )
        .overlay(
            RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous)
                .strokeBorder(theme.border, lineWidth: 1)
        )
        .onAppear {
            guard isActive && !reduceMotion else { return }
            withAnimation(.easeInOut(duration: 0.7).repeatForever(autoreverses: true)) {
                pulse = true
            }
        }
    }
}

@MainActor
public struct RouteLoadingBadge: View {
    private let text: String

    public init(_ text: String = "Loading") {
        self.text = text
    }

    @Environment(\.akaruTheme) private var theme

    public var body: some View {
        Text(text)
            .font(AkaruTypography.font(size: AkaruTypography.textBase))
            .foregroundStyle(theme.foreground)
            .padding(.horizontal, 16)
            .frame(height: 40)
            .background(
                RoundedRectangle(cornerRadius: AkaruTokens.radiusMd, style: .continuous)
                    .fill(theme.gray900)
            )
    }
}

@MainActor
public struct SkeletonBlock: View {
    private let width: CGFloat?
    private let height: CGFloat
    private let cornerRadius: CGFloat

    public init(
        width: CGFloat? = nil,
        height: CGFloat,
        cornerRadius: CGFloat = AkaruTokens.radius
    ) {
        self.width = width
        self.height = height
        self.cornerRadius = cornerRadius
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var pulse = false

    public var body: some View {
        RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
            .fill(theme.subtle)
            .frame(width: width, height: height)
            .opacity(reduceMotion ? 1 : (pulse ? 0.55 : 1))
            .onAppear {
                guard !reduceMotion else { return }
                withAnimation(.easeInOut(duration: 0.9).repeatForever(autoreverses: true)) {
                    pulse = true
                }
            }
    }
}

@MainActor
public struct LoadingStateView: View {
    private let columns: Int
    private let rowCount: Int

    public init(
        columns: Int = 4,
        rowCount: Int = 2
    ) {
        self.columns = max(1, columns)
        self.rowCount = max(1, rowCount)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: AkaruTokens.sectionGap) {
            SkeletonBlock(width: 240, height: 48)

            VStack(spacing: AkaruTokens.gridGap) {
                ForEach(0..<rowCount, id: \.self) { _ in
                    HStack(spacing: AkaruTokens.gridGap) {
                        ForEach(0..<columns, id: \.self) { _ in
                            SkeletonBlock(height: 352)
                                .frame(maxWidth: .infinity)
                        }
                    }
                }
            }
        }
    }
}

#Preview {
    VStack(alignment: .leading, spacing: 20) {
        WaitingIndicator(status: "Waiting for AniList authorization in your browser…")
        RouteLoadingBadge()
        LoadingStateView(columns: 3, rowCount: 1)
    }
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
