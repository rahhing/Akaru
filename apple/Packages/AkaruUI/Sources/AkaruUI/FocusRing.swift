import SwiftUI

@MainActor
public struct FocusRing: View {
    private let shown: Bool
    private let radius: CGFloat
    private let spread: CGFloat
    private let lineWidth: CGFloat
    private let color: Color?

    public init(
        shown: Bool,
        radius: CGFloat = AkaruTokens.radius,
        spread: CGFloat = 3,
        lineWidth: CGFloat = 2,
        color: Color? = nil
    ) {
        self.shown = shown
        self.radius = radius
        self.spread = spread
        self.lineWidth = lineWidth
        self.color = color
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public var body: some View {
        RoundedRectangle(cornerRadius: radius + spread, style: .continuous)
            .strokeBorder(color ?? theme.ring, lineWidth: lineWidth)
            .padding(-spread)
            .opacity(shown ? 1 : 0)
            .animation(
                AkaruMotion.resolving(AkaruMotion.fadeFastAnimation, reducedMotion: reduceMotion),
                value: shown
            )
            .allowsHitTesting(false)
    }
}

@MainActor
public struct ButtonRing: View {
    private let shown: Bool
    private let radius: CGFloat

    public init(shown: Bool, radius: CGFloat) {
        self.shown = shown
        self.radius = radius
    }

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public var body: some View {
        RoundedRectangle(cornerRadius: radius + 3, style: .continuous)
            .strokeBorder(theme.ink.opacity(0.4), lineWidth: 1)
            .padding(-3)
            .opacity(shown ? 1 : 0)
            .animation(
                AkaruMotion.resolving(AkaruMotion.fadeFastAnimation, reducedMotion: reduceMotion),
                value: shown
            )
            .allowsHitTesting(false)
    }
}

public extension View {
    @ViewBuilder
    func akaruHover(_ perform: @escaping (Bool) -> Void) -> some View {
        #if os(tvOS)
        self
        #else
        onHover(perform: perform)
        #endif
    }
}
