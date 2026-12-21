import CoreText
import SwiftUI

public enum AkaruTypography {
    public static let fontFamily: String = "Inter"

    private static let fontFileNames: [String] = [
        "Inter-Regular",
        "Inter-Medium",
        "Inter-SemiBold",
        "Inter-Bold",
        "Inter-ExtraBold",
    ]

    private static let fontsRegistered: Bool = {
        for name in fontFileNames {
            if let url = Bundle.module.url(forResource: name, withExtension: "ttf", subdirectory: "Fonts")
                ?? Bundle.module.url(forResource: name, withExtension: "ttf")
            {
                CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
            }
        }
        return true
    }()

    public static func registerFonts() {
        _ = fontsRegistered
    }

    public static let textXs: CGFloat = AkaruTokens.textXs
    public static let textSm: CGFloat = AkaruTokens.textSm
    public static let textBase: CGFloat = AkaruTokens.textBase
    public static let textLg: CGFloat = AkaruTokens.textLg
    public static let textXl: CGFloat = AkaruTokens.textXl
    public static let text2xl: CGFloat = AkaruTokens.text2xl
    public static let text3xl: CGFloat = AkaruTokens.text3xl
    public static let text4xl: CGFloat = AkaruTokens.text4xl
    public static let text5xl: CGFloat = AkaruTokens.text5xl
    public static let textMenu: CGFloat = AkaruTokens.textMenu
    public static let textTab: CGFloat = AkaruTokens.textTab
    public static let textHelp: CGFloat = AkaruTokens.textHelp
    public static let textTitleMd: CGFloat = AkaruTokens.textTitleMd
    public static let textTitleLg: CGFloat = AkaruTokens.textTitleLg
    public static let textEditorialTitle: CGFloat = AkaruTokens.textEditorialTitle
    public static let textSettingsHeading: CGFloat = AkaruTokens.textSettingsHeading

    public static let weightRegularValue: Int = AkaruTokens.weightRegular
    public static let weightMediumValue: Int = AkaruTokens.weightMedium
    public static let weightSemiboldValue: Int = AkaruTokens.weightSemibold
    public static let weightBoldValue: Int = AkaruTokens.weightBold
    public static let weightExtraboldValue: Int = AkaruTokens.weightExtrabold

    public static let weightRegular: Font.Weight = .regular
    public static let weightMedium: Font.Weight = .medium
    public static let weightSemibold: Font.Weight = .semibold
    public static let weightBold: Font.Weight = .bold
    public static let weightExtrabold: Font.Weight = .heavy

    public static let trackingTight: CGFloat = AkaruTokens.trackingTight
    public static let badgeTracking: CGFloat = AkaruTokens.badgeTracking

    public static let heroTitleLineHeight: CGFloat = 32
    public static let topMenuLineHeightMultiplier: CGFloat = 1
    public static let posterTitleLineHeight: CGFloat = 20
    public static let episodeTitleLineHeight: CGFloat = 28
    public static let heroEditorialLineHeight: CGFloat = 41
    public static let heroStandardLineHeight: CGFloat = 37

    public static func font(size: CGFloat, weight: Font.Weight = .regular) -> Font {
        registerFonts()

        return .custom(postScriptName(for: weight), size: size)
    }

    private static func postScriptName(for weight: Font.Weight) -> String {
        switch weight {
        case .heavy, .black:
            "Inter-ExtraBold"
        case .bold:
            "Inter-Bold"
        case .semibold:
            "Inter-SemiBold"
        case .medium:
            "Inter-Medium"
        default:
            "Inter-Regular"
        }
    }

    public static func tightTracking(for size: CGFloat) -> CGFloat {
        trackingTight * size
    }

    public static func badgeTrackingPoints(for size: CGFloat) -> CGFloat {
        badgeTracking * size
    }

    public static let h1Compact = font(size: text4xl, weight: weightExtrabold)
    public static let h1Wide = font(size: text5xl, weight: weightExtrabold)
    public static let h2 = font(size: text3xl, weight: weightBold)
    public static let h3 = font(size: text2xl, weight: weightSemibold)
    public static let h4 = font(size: textXl, weight: weightSemibold)
    public static let h5 = font(size: textLg, weight: weightSemibold)
    public static let h6 = font(size: textBase, weight: weightSemibold)
    public static let topMenu = font(size: textMenu, weight: weightSemibold)
    public static let cardTitle = font(size: textBase, weight: weightMedium)
    public static let meta = font(size: textSm, weight: weightRegular)
    public static let fieldLabel = font(size: textSm, weight: weightSemibold)
    public static let help = font(size: textHelp, weight: weightRegular)
    public static let badge = font(size: textXs, weight: weightSemibold)
}
