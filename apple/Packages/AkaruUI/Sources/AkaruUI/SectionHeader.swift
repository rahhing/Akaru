import SwiftUI

@MainActor
public struct SectionHeader<Trailing: View>: View {
    private let title: String
    private let count: String?
    private let trailing: Trailing

    public init(
        _ title: String,
        count: String? = nil,
        @ViewBuilder trailing: () -> Trailing
    ) {
        self.title = title
        self.count = count
        self.trailing = trailing()
    }

    @Environment(\.akaruTheme) private var theme

    public var body: some View {
        HStack(alignment: .center, spacing: 12) {
            Text(title)
                .font(AkaruTypography.h2)
                .tracking(AkaruTypography.tightTracking(for: AkaruTypography.text3xl))
                .foregroundStyle(theme.ink)
                .lineLimit(1)

            if let count, !count.isEmpty {
                Text(count)
                    .font(AkaruTypography.font(size: AkaruTypography.textBase))
                    .foregroundStyle(theme.muted)
                    .lineLimit(1)
            }

            Spacer(minLength: 0)

            trailing
        }
    }
}

public extension SectionHeader where Trailing == EmptyView {
    init(_ title: String, count: String? = nil) {
        self.init(title, count: count) {
            EmptyView()
        }
    }
}

#Preview {
    VStack(spacing: 24) {
        SectionHeader("Continue Watching")
        SectionHeader("Currently watching", count: "12") {
            AkaruButton("Show all", intent: .grayBasic, size: .xs) {}
        }
    }
    .padding(24)
    .background(Theme.default.background)
    .akaruTheme(.default)
}
