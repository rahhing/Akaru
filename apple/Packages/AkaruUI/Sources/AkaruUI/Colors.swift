import SwiftUI

private extension Color {
    init(redByte: UInt8, greenByte: UInt8, blueByte: UInt8, alpha: Double = 1.0) {
        self.init(
            .sRGB,
            red: Double(redByte) / 255.0,
            green: Double(greenByte) / 255.0,
            blue: Double(blueByte) / 255.0,
            opacity: alpha
        )
    }
}

public enum Hues {
    public static let red50 = Color(redByte: 253, greenByte: 241, blueByte: 241)
    public static let red100 = Color(redByte: 250, greenByte: 219, blueByte: 219)
    public static let red200 = Color(redByte: 241, greenByte: 177, blueByte: 177)
    public static let red300 = Color(redByte: 228, greenByte: 129, blueByte: 129)
    public static let red400 = Color(redByte: 209, greenByte: 71, blueByte: 71)
    public static let red500 = Color(redByte: 138, greenByte: 46, blueByte: 46)
    public static let red600 = Color(redByte: 103, greenByte: 34, blueByte: 34)
    public static let red700 = Color(redByte: 73, greenByte: 24, blueByte: 24)
    public static let red800 = Color(redByte: 46, greenByte: 15, blueByte: 15)
    public static let red900 = Color(redByte: 27, greenByte: 9, blueByte: 9)
    public static let red950 = Color(redByte: 15, greenByte: 5, blueByte: 5)
    public static let orange50 = Color(redByte: 253, greenByte: 247, blueByte: 241)
    public static let orange100 = Color(redByte: 250, greenByte: 233, blueByte: 219)
    public static let orange200 = Color(redByte: 241, greenByte: 206, blueByte: 177)
    public static let orange300 = Color(redByte: 228, greenByte: 173, blueByte: 129)
    public static let orange400 = Color(redByte: 209, greenByte: 133, blueByte: 71)
    public static let orange500 = Color(redByte: 138, greenByte: 87, blueByte: 46)
    public static let orange600 = Color(redByte: 103, greenByte: 65, blueByte: 34)
    public static let orange700 = Color(redByte: 73, greenByte: 46, blueByte: 24)
    public static let orange800 = Color(redByte: 46, greenByte: 29, blueByte: 15)
    public static let orange900 = Color(redByte: 27, greenByte: 17, blueByte: 9)
    public static let orange950 = Color(redByte: 15, greenByte: 10, blueByte: 5)
    public static let yellow50 = Color(redByte: 252, greenByte: 250, blueByte: 243)
    public static let yellow100 = Color(redByte: 247, greenByte: 243, blueByte: 222)
    public static let yellow200 = Color(redByte: 234, greenByte: 226, blueByte: 184)
    public static let yellow300 = Color(redByte: 218, greenByte: 205, blueByte: 138)
    public static let yellow400 = Color(redByte: 198, greenByte: 178, blueByte: 83)
    public static let yellow500 = Color(redByte: 138, greenByte: 122, blueByte: 46)
    public static let yellow600 = Color(redByte: 103, greenByte: 92, blueByte: 34)
    public static let yellow700 = Color(redByte: 73, greenByte: 65, blueByte: 24)
    public static let yellow800 = Color(redByte: 46, greenByte: 41, blueByte: 15)
    public static let yellow900 = Color(redByte: 27, greenByte: 24, blueByte: 9)
    public static let yellow950 = Color(redByte: 15, greenByte: 14, blueByte: 5)
    public static let lime50 = Color(redByte: 248, greenByte: 252, blueByte: 243)
    public static let lime100 = Color(redByte: 235, greenByte: 247, blueByte: 222)
    public static let lime200 = Color(redByte: 211, greenByte: 234, blueByte: 184)
    public static let lime300 = Color(redByte: 181, greenByte: 218, blueByte: 138)
    public static let lime400 = Color(redByte: 144, greenByte: 198, blueByte: 83)
    public static let lime500 = Color(redByte: 95, greenByte: 138, blueByte: 46)
    public static let lime600 = Color(redByte: 71, greenByte: 103, blueByte: 34)
    public static let lime700 = Color(redByte: 50, greenByte: 73, blueByte: 24)
    public static let lime800 = Color(redByte: 32, greenByte: 46, blueByte: 15)
    public static let lime900 = Color(redByte: 18, greenByte: 27, blueByte: 9)
    public static let lime950 = Color(redByte: 11, greenByte: 15, blueByte: 5)
    public static let green50 = Color(redByte: 243, greenByte: 252, blueByte: 247)
    public static let green100 = Color(redByte: 222, greenByte: 247, blueByte: 234)
    public static let green200 = Color(redByte: 184, greenByte: 234, blueByte: 207)
    public static let green300 = Color(redByte: 138, greenByte: 218, blueByte: 176)
    public static let green400 = Color(redByte: 83, greenByte: 198, blueByte: 136)
    public static let green500 = Color(redByte: 46, greenByte: 138, blueByte: 89)
    public static let green600 = Color(redByte: 34, greenByte: 103, blueByte: 67)
    public static let green700 = Color(redByte: 24, greenByte: 73, blueByte: 47)
    public static let green800 = Color(redByte: 15, greenByte: 46, blueByte: 30)
    public static let green900 = Color(redByte: 9, greenByte: 27, blueByte: 17)
    public static let green950 = Color(redByte: 5, greenByte: 15, blueByte: 10)
    public static let emerald50 = Color(redByte: 243, greenByte: 252, blueByte: 251)
    public static let emerald100 = Color(redByte: 222, greenByte: 247, blueByte: 243)
    public static let emerald200 = Color(redByte: 184, greenByte: 234, blueByte: 227)
    public static let emerald300 = Color(redByte: 138, greenByte: 218, blueByte: 206)
    public static let emerald400 = Color(redByte: 83, greenByte: 198, blueByte: 180)
    public static let emerald500 = Color(redByte: 46, greenByte: 138, blueByte: 125)
    public static let emerald600 = Color(redByte: 34, greenByte: 103, blueByte: 94)
    public static let emerald700 = Color(redByte: 24, greenByte: 73, blueByte: 66)
    public static let emerald800 = Color(redByte: 15, greenByte: 46, blueByte: 42)
    public static let emerald900 = Color(redByte: 9, greenByte: 27, blueByte: 24)
    public static let emerald950 = Color(redByte: 5, greenByte: 15, blueByte: 14)
    public static let blue50 = Color(redByte: 243, greenByte: 247, blueByte: 252)
    public static let blue100 = Color(redByte: 222, greenByte: 233, blueByte: 247)
    public static let blue200 = Color(redByte: 184, greenByte: 205, blueByte: 234)
    public static let blue300 = Color(redByte: 138, greenByte: 172, blueByte: 218)
    public static let blue400 = Color(redByte: 83, greenByte: 130, blueByte: 198)
    public static let blue500 = Color(redByte: 46, greenByte: 84, blueByte: 138)
    public static let blue600 = Color(redByte: 34, greenByte: 63, blueByte: 103)
    public static let blue700 = Color(redByte: 24, greenByte: 44, blueByte: 73)
    public static let blue800 = Color(redByte: 15, greenByte: 28, blueByte: 46)
    public static let blue900 = Color(redByte: 9, greenByte: 16, blueByte: 27)
    public static let blue950 = Color(redByte: 5, greenByte: 9, blueByte: 15)
    public static let purple50 = Color(redByte: 249, greenByte: 243, blueByte: 252)
    public static let purple100 = Color(redByte: 239, greenByte: 222, blueByte: 247)
    public static let purple200 = Color(redByte: 217, greenByte: 184, blueByte: 234)
    public static let purple300 = Color(redByte: 192, greenByte: 138, blueByte: 218)
    public static let purple400 = Color(redByte: 159, greenByte: 83, blueByte: 198)
    public static let purple500 = Color(redByte: 107, greenByte: 46, blueByte: 138)
    public static let purple600 = Color(redByte: 80, greenByte: 34, blueByte: 103)
    public static let purple700 = Color(redByte: 57, greenByte: 24, blueByte: 73)
    public static let purple800 = Color(redByte: 36, greenByte: 15, blueByte: 46)
    public static let purple900 = Color(redByte: 21, greenByte: 9, blueByte: 27)
    public static let purple950 = Color(redByte: 12, greenByte: 5, blueByte: 15)
    public static let indigo50 = Color(redByte: 238, greenByte: 242, blueByte: 255)
    public static let indigo100 = Color(redByte: 224, greenByte: 231, blueByte: 255)
    public static let indigo200 = Color(redByte: 199, greenByte: 210, blueByte: 254)
    public static let indigo300 = Color(redByte: 165, greenByte: 180, blueByte: 252)
    public static let indigo400 = Color(redByte: 129, greenByte: 140, blueByte: 248)
    public static let indigo500 = Color(redByte: 99, greenByte: 102, blueByte: 241)
    public static let indigo600 = Color(redByte: 79, greenByte: 70, blueByte: 229)
    public static let indigo700 = Color(redByte: 67, greenByte: 56, blueByte: 202)
    public static let indigo800 = Color(redByte: 55, greenByte: 48, blueByte: 163)
    public static let indigo900 = Color(redByte: 49, greenByte: 46, blueByte: 129)
    public static let indigo950 = Color(redByte: 30, greenByte: 27, blueByte: 75)
    public static let amber50 = Color(redByte: 255, greenByte: 251, blueByte: 235)
    public static let amber100 = Color(redByte: 254, greenByte: 243, blueByte: 199)
    public static let amber200 = Color(redByte: 253, greenByte: 230, blueByte: 138)
    public static let amber300 = Color(redByte: 252, greenByte: 211, blueByte: 77)
    public static let amber400 = Color(redByte: 251, greenByte: 191, blueByte: 36)
    public static let amber500 = Color(redByte: 245, greenByte: 158, blueByte: 11)
    public static let amber600 = Color(redByte: 217, greenByte: 119, blueByte: 6)
    public static let amber700 = Color(redByte: 180, greenByte: 83, blueByte: 9)
    public static let amber800 = Color(redByte: 146, greenByte: 64, blueByte: 14)
    public static let amber900 = Color(redByte: 120, greenByte: 53, blueByte: 15)
    public static let amber950 = Color(redByte: 69, greenByte: 26, blueByte: 3)
    public static let zinc50 = Color(redByte: 250, greenByte: 250, blueByte: 250)
    public static let zinc100 = Color(redByte: 244, greenByte: 244, blueByte: 245)
    public static let zinc200 = Color(redByte: 228, greenByte: 228, blueByte: 231)
    public static let zinc300 = Color(redByte: 212, greenByte: 212, blueByte: 216)
    public static let zinc400 = Color(redByte: 161, greenByte: 161, blueByte: 170)
    public static let zinc500 = Color(redByte: 113, greenByte: 113, blueByte: 122)
    public static let zinc600 = Color(redByte: 82, greenByte: 82, blueByte: 91)
    public static let zinc700 = Color(redByte: 63, greenByte: 63, blueByte: 70)
    public static let zinc800 = Color(redByte: 39, greenByte: 39, blueByte: 42)
    public static let zinc900 = Color(redByte: 24, greenByte: 24, blueByte: 27)
    public static let zinc950 = Color(redByte: 9, greenByte: 9, blueByte: 11)
    public static let pink50 = Color(redByte: 253, greenByte: 242, blueByte: 248)
    public static let pink100 = Color(redByte: 252, greenByte: 231, blueByte: 243)
    public static let pink200 = Color(redByte: 251, greenByte: 207, blueByte: 232)
    public static let pink300 = Color(redByte: 249, greenByte: 168, blueByte: 212)
    public static let pink400 = Color(redByte: 244, greenByte: 114, blueByte: 182)
    public static let pink500 = Color(redByte: 236, greenByte: 72, blueByte: 153)
    public static let pink600 = Color(redByte: 219, greenByte: 39, blueByte: 119)
    public static let pink700 = Color(redByte: 190, greenByte: 24, blueByte: 93)
    public static let pink800 = Color(redByte: 157, greenByte: 23, blueByte: 77)
    public static let pink900 = Color(redByte: 131, greenByte: 24, blueByte: 67)
    public static let pink950 = Color(redByte: 80, greenByte: 7, blueByte: 36)
}

public enum OverlayColors {
    public static let light = Color(redByte: 255, greenByte: 255, blueByte: 255)
    public static let dark = Color(redByte: 0, greenByte: 0, blueByte: 0)
    public static let fade = Color(redByte: 12, greenByte: 12, blueByte: 12)
}

public enum ThemeScheme: Sendable, Hashable {
    case dark
    case light
}

public struct Theme: Sendable, Hashable {
    public let id: String
    public let name: String
    public let scheme: ThemeScheme
    public let statusSuccess: Color
    public let statusError: Color
    public let background: Color
    public let foreground: Color
    public let paper: Color
    public let paperLighter: Color
    public let popup: Color
    public let hoverFrom: Color
    public let ink: Color
    public let border: Color
    public let muted: Color
    public let mutedHighlight: Color
    public let subtle: Color
    public let subtleHighlight: Color
    public let brandText: Color
    public let ring: Color
    public let mediaAccent: Color
    public let gray50: Color
    public let gray100: Color
    public let gray200: Color
    public let gray300: Color
    public let gray400: Color
    public let gray500: Color
    public let gray600: Color
    public let gray700: Color
    public let gray800: Color
    public let gray900: Color
    public let gray950: Color
    public let brand50: Color
    public let brand100: Color
    public let brand200: Color
    public let brand300: Color
    public let brand400: Color
    public let brand500: Color
    public let brand600: Color
    public let brand700: Color
    public let brand800: Color
    public let brand900: Color
    public let brand950: Color

    public var isDark: Bool {
        scheme == .dark
    }

    public init(
        id: String,
        name: String,
        scheme: ThemeScheme,
        statusSuccess: Color = Hues.green500,
        statusError: Color = Hues.red400,
        background: Color,
        foreground: Color,
        paper: Color,
        paperLighter: Color,
        popup: Color,
        hoverFrom: Color,
        ink: Color,
        border: Color,
        muted: Color,
        mutedHighlight: Color,
        subtle: Color,
        subtleHighlight: Color,
        brandText: Color,
        ring: Color,
        mediaAccent: Color,
        gray50: Color,
        gray100: Color,
        gray200: Color,
        gray300: Color,
        gray400: Color,
        gray500: Color,
        gray600: Color,
        gray700: Color,
        gray800: Color,
        gray900: Color,
        gray950: Color,
        brand50: Color,
        brand100: Color,
        brand200: Color,
        brand300: Color,
        brand400: Color,
        brand500: Color,
        brand600: Color,
        brand700: Color,
        brand800: Color,
        brand900: Color,
        brand950: Color
    ) {
        self.id = id
        self.name = name
        self.scheme = scheme
        self.statusSuccess = statusSuccess
        self.statusError = statusError
        self.background = background
        self.foreground = foreground
        self.paper = paper
        self.paperLighter = paperLighter
        self.popup = popup
        self.hoverFrom = hoverFrom
        self.ink = ink
        self.border = border
        self.muted = muted
        self.mutedHighlight = mutedHighlight
        self.subtle = subtle
        self.subtleHighlight = subtleHighlight
        self.brandText = brandText
        self.ring = ring
        self.mediaAccent = mediaAccent
        self.gray50 = gray50
        self.gray100 = gray100
        self.gray200 = gray200
        self.gray300 = gray300
        self.gray400 = gray400
        self.gray500 = gray500
        self.gray600 = gray600
        self.gray700 = gray700
        self.gray800 = gray800
        self.gray900 = gray900
        self.gray950 = gray950
        self.brand50 = brand50
        self.brand100 = brand100
        self.brand200 = brand200
        self.brand300 = brand300
        self.brand400 = brand400
        self.brand500 = brand500
        self.brand600 = brand600
        self.brand700 = brand700
        self.brand800 = brand800
        self.brand900 = brand900
        self.brand950 = brand950
    }

    public static let `default` = Theme(
        id: "default",
        name: "Default",
        scheme: .dark,
        background: Color(redByte: 7, greenByte: 7, blueByte: 7),
        foreground: Color(redByte: 209, greenByte: 209, blueByte: 209),
        paper: Color(redByte: 11, greenByte: 11, blueByte: 11),
        paperLighter: Color(redByte: 13, greenByte: 13, blueByte: 13),
        popup: Color(redByte: 11, greenByte: 11, blueByte: 11),
        hoverFrom: Color(redByte: 16, greenByte: 16, blueByte: 16),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.10),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 199, greenByte: 194, blueByte: 255),
        ring: Color(redByte: 212, greenByte: 208, blueByte: 255),
        mediaAccent: Color(redByte: 255, greenByte: 255, blueByte: 255),
        gray50: Color(redByte: 230, greenByte: 230, blueByte: 230),
        gray100: Color(redByte: 225, greenByte: 225, blueByte: 225),
        gray200: Color(redByte: 209, greenByte: 209, blueByte: 209),
        gray300: Color(redByte: 202, greenByte: 202, blueByte: 202),
        gray400: Color(redByte: 143, greenByte: 143, blueByte: 143),
        gray500: Color(redByte: 90, greenByte: 90, blueByte: 90),
        gray600: Color(redByte: 72, greenByte: 72, blueByte: 72),
        gray700: Color(redByte: 40, greenByte: 40, blueByte: 40),
        gray800: Color(redByte: 20, greenByte: 20, blueByte: 20),
        gray900: Color(redByte: 16, greenByte: 16, blueByte: 16),
        gray950: Color(redByte: 11, greenByte: 11, blueByte: 11),
        brand50: Color(redByte: 242, greenByte: 240, blueByte: 255),
        brand100: Color(redByte: 238, greenByte: 235, blueByte: 255),
        brand200: Color(redByte: 212, greenByte: 208, blueByte: 255),
        brand300: Color(redByte: 199, greenByte: 194, blueByte: 255),
        brand400: Color(redByte: 159, greenByte: 146, blueByte: 255),
        brand500: Color(redByte: 97, greenByte: 82, blueByte: 223),
        brand600: Color(redByte: 82, greenByte: 67, blueByte: 203),
        brand700: Color(redByte: 63, greenByte: 46, blueByte: 178),
        brand800: Color(redByte: 49, greenByte: 40, blueByte: 135),
        brand900: Color(redByte: 35, greenByte: 28, blueByte: 107),
        brand950: Color(redByte: 26, greenByte: 20, blueByte: 79)
    )

    public static let midnight = Theme(
        id: "midnight",
        name: "Midnight",
        scheme: .dark,
        background: Color(redByte: 0, greenByte: 0, blueByte: 0),
        foreground: Color(redByte: 179, greenByte: 180, blueByte: 182),
        paper: Color(redByte: 3, greenByte: 3, blueByte: 3),
        paperLighter: Color(redByte: 5, greenByte: 5, blueByte: 5),
        popup: Color(redByte: 4, greenByte: 4, blueByte: 4),
        hoverFrom: Color(redByte: 6, greenByte: 6, blueByte: 7),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 149, greenByte: 133, blueByte: 212),
        ring: Color(redByte: 182, greenByte: 169, blueByte: 226),
        mediaAccent: Color(redByte: 86, greenByte: 73, blueByte: 187),
        gray50: Color(redByte: 201, greenByte: 203, blueByte: 205),
        gray100: Color(redByte: 192, greenByte: 194, blueByte: 196),
        gray200: Color(redByte: 179, greenByte: 180, blueByte: 182),
        gray300: Color(redByte: 157, greenByte: 158, blueByte: 159),
        gray400: Color(redByte: 126, greenByte: 128, blueByte: 129),
        gray500: Color(redByte: 94, greenByte: 94, blueByte: 95),
        gray600: Color(redByte: 63, greenByte: 63, blueByte: 64),
        gray700: Color(redByte: 37, greenByte: 38, blueByte: 38),
        gray800: Color(redByte: 11, greenByte: 11, blueByte: 11),
        gray900: Color(redByte: 5, greenByte: 5, blueByte: 5),
        gray950: Color(redByte: 2, greenByte: 2, blueByte: 2),
        brand50: Color(redByte: 239, greenByte: 235, blueByte: 249),
        brand100: Color(redByte: 215, greenByte: 207, blueByte: 239),
        brand200: Color(redByte: 182, greenByte: 169, blueByte: 226),
        brand300: Color(redByte: 149, greenByte: 133, blueByte: 212),
        brand400: Color(redByte: 115, greenByte: 98, blueByte: 198),
        brand500: Color(redByte: 86, greenByte: 73, blueByte: 187),
        brand600: Color(redByte: 74, greenByte: 62, blueByte: 156),
        brand700: Color(redByte: 62, greenByte: 52, blueByte: 127),
        brand800: Color(redByte: 51, greenByte: 42, blueByte: 99),
        brand900: Color(redByte: 39, greenByte: 33, blueByte: 72),
        brand950: Color(redByte: 28, greenByte: 23, blueByte: 46)
    )

    public static let deepPurple = Theme(
        id: "deep-purple",
        name: "Deep purple",
        scheme: .dark,
        background: Color(redByte: 10, greenByte: 5, blueByte: 13),
        foreground: Color(redByte: 181, greenByte: 182, blueByte: 184),
        paper: Color(redByte: 13, greenByte: 8, blueByte: 16),
        paperLighter: Color(redByte: 15, greenByte: 10, blueByte: 17),
        popup: Color(redByte: 14, greenByte: 9, blueByte: 16),
        hoverFrom: Color(redByte: 15, greenByte: 11, blueByte: 18),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 178, greenByte: 145, blueByte: 221),
        ring: Color(redByte: 203, greenByte: 178, blueByte: 232),
        mediaAccent: Color(redByte: 134, greenByte: 89, blueByte: 201),
        gray50: Color(redByte: 204, greenByte: 204, blueByte: 206),
        gray100: Color(redByte: 195, greenByte: 195, blueByte: 198),
        gray200: Color(redByte: 181, greenByte: 182, blueByte: 184),
        gray300: Color(redByte: 160, greenByte: 160, blueByte: 162),
        gray400: Color(redByte: 130, greenByte: 129, blueByte: 133),
        gray500: Color(redByte: 98, greenByte: 97, blueByte: 100),
        gray600: Color(redByte: 67, greenByte: 66, blueByte: 70),
        gray700: Color(redByte: 42, greenByte: 40, blueByte: 44),
        gray800: Color(redByte: 18, greenByte: 15, blueByte: 20),
        gray900: Color(redByte: 15, greenByte: 10, blueByte: 17),
        gray950: Color(redByte: 12, greenByte: 7, blueByte: 15),
        brand50: Color(redByte: 244, greenByte: 238, blueByte: 250),
        brand100: Color(redByte: 226, greenByte: 212, blueByte: 242),
        brand200: Color(redByte: 203, greenByte: 178, blueByte: 232),
        brand300: Color(redByte: 178, greenByte: 145, blueByte: 221),
        brand400: Color(redByte: 154, greenByte: 113, blueByte: 210),
        brand500: Color(redByte: 134, greenByte: 89, blueByte: 201),
        brand600: Color(redByte: 113, greenByte: 76, blueByte: 168),
        brand700: Color(redByte: 93, greenByte: 63, blueByte: 136),
        brand800: Color(redByte: 73, greenByte: 51, blueByte: 106),
        brand900: Color(redByte: 54, greenByte: 38, blueByte: 76),
        brand950: Color(redByte: 37, greenByte: 27, blueByte: 49)
    )

    public static let desertFlower = Theme(
        id: "desert-flower",
        name: "Desert flower",
        scheme: .dark,
        background: Color(redByte: 9, greenByte: 14, blueByte: 17),
        foreground: Color(redByte: 181, greenByte: 183, blueByte: 185),
        paper: Color(redByte: 12, greenByte: 16, blueByte: 19),
        paperLighter: Color(redByte: 14, greenByte: 18, blueByte: 20),
        popup: Color(redByte: 13, greenByte: 17, blueByte: 20),
        hoverFrom: Color(redByte: 15, greenByte: 18, blueByte: 21),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 217, greenByte: 178, blueByte: 143),
        ring: Color(redByte: 230, greenByte: 201, blueByte: 177),
        mediaAccent: Color(redByte: 192, greenByte: 139, blueByte: 87),
        gray50: Color(redByte: 203, greenByte: 206, blueByte: 208),
        gray100: Color(redByte: 195, greenByte: 197, blueByte: 199),
        gray200: Color(redByte: 181, greenByte: 183, blueByte: 185),
        gray300: Color(redByte: 159, greenByte: 162, blueByte: 164),
        gray400: Color(redByte: 130, greenByte: 132, blueByte: 135),
        gray500: Color(redByte: 97, greenByte: 100, blueByte: 102),
        gray600: Color(redByte: 67, greenByte: 70, blueByte: 72),
        gray700: Color(redByte: 42, greenByte: 45, blueByte: 47),
        gray800: Color(redByte: 18, greenByte: 21, blueByte: 23),
        gray900: Color(redByte: 14, greenByte: 18, blueByte: 20),
        gray950: Color(redByte: 11, greenByte: 16, blueByte: 18),
        brand50: Color(redByte: 250, greenByte: 243, blueByte: 237),
        brand100: Color(redByte: 241, greenByte: 225, blueByte: 211),
        brand200: Color(redByte: 230, greenByte: 201, blueByte: 177),
        brand300: Color(redByte: 217, greenByte: 178, blueByte: 143),
        brand400: Color(redByte: 203, greenByte: 156, blueByte: 111),
        brand500: Color(redByte: 192, greenByte: 139, blueByte: 87),
        brand600: Color(redByte: 161, greenByte: 117, blueByte: 74),
        brand700: Color(redByte: 131, greenByte: 95, blueByte: 62),
        brand800: Color(redByte: 102, greenByte: 75, blueByte: 49),
        brand900: Color(redByte: 74, greenByte: 55, blueByte: 38),
        brand950: Color(redByte: 48, greenByte: 37, blueByte: 26)
    )

    public static let pink = Theme(
        id: "pink",
        name: "Pink",
        scheme: .dark,
        background: Color(redByte: 15, greenByte: 6, blueByte: 12),
        foreground: Color(redByte: 182, greenByte: 182, blueByte: 184),
        paper: Color(redByte: 17, greenByte: 9, blueByte: 15),
        paperLighter: Color(redByte: 19, greenByte: 11, blueByte: 16),
        popup: Color(redByte: 18, greenByte: 10, blueByte: 15),
        hoverFrom: Color(redByte: 19, greenByte: 12, blueByte: 17),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 214, greenByte: 147, blueByte: 177),
        ring: Color(redByte: 228, greenByte: 180, blueByte: 200),
        mediaAccent: Color(redByte: 187, greenByte: 88, blueByte: 137),
        gray50: Color(redByte: 204, greenByte: 204, blueByte: 206),
        gray100: Color(redByte: 195, greenByte: 195, blueByte: 197),
        gray200: Color(redByte: 182, greenByte: 182, blueByte: 184),
        gray300: Color(redByte: 161, greenByte: 160, blueByte: 162),
        gray400: Color(redByte: 132, greenByte: 130, blueByte: 132),
        gray500: Color(redByte: 100, greenByte: 97, blueByte: 100),
        gray600: Color(redByte: 70, greenByte: 66, blueByte: 69),
        gray700: Color(redByte: 45, greenByte: 41, blueByte: 44),
        gray800: Color(redByte: 22, greenByte: 16, blueByte: 20),
        gray900: Color(redByte: 19, greenByte: 11, blueByte: 16),
        gray950: Color(redByte: 17, greenByte: 8, blueByte: 14),
        brand50: Color(redByte: 249, greenByte: 238, blueByte: 243),
        brand100: Color(redByte: 240, greenByte: 213, blueByte: 224),
        brand200: Color(redByte: 228, greenByte: 180, blueByte: 200),
        brand300: Color(redByte: 214, greenByte: 147, blueByte: 177),
        brand400: Color(redByte: 199, greenByte: 114, blueByte: 154),
        brand500: Color(redByte: 187, greenByte: 88, blueByte: 137),
        brand600: Color(redByte: 157, greenByte: 75, blueByte: 115),
        brand700: Color(redByte: 127, greenByte: 63, blueByte: 94),
        brand800: Color(redByte: 99, greenByte: 51, blueByte: 74),
        brand900: Color(redByte: 72, greenByte: 39, blueByte: 54),
        brand950: Color(redByte: 47, greenByte: 27, blueByte: 36)
    )

    public static let sun = Theme(
        id: "sun",
        name: "Sun",
        scheme: .dark,
        background: Color(redByte: 11, greenByte: 8, blueByte: 3),
        foreground: Color(redByte: 181, greenByte: 182, blueByte: 182),
        paper: Color(redByte: 14, greenByte: 11, blueByte: 6),
        paperLighter: Color(redByte: 15, greenByte: 13, blueByte: 8),
        popup: Color(redByte: 15, greenByte: 12, blueByte: 7),
        hoverFrom: Color(redByte: 16, greenByte: 14, blueByte: 9),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 220, greenByte: 170, blueByte: 112),
        ring: Color(redByte: 233, greenByte: 195, blueByte: 155),
        mediaAccent: Color(redByte: 193, greenByte: 126, blueByte: 33),
        gray50: Color(redByte: 204, greenByte: 204, blueByte: 205),
        gray100: Color(redByte: 195, greenByte: 195, blueByte: 196),
        gray200: Color(redByte: 181, greenByte: 182, blueByte: 182),
        gray300: Color(redByte: 160, greenByte: 160, blueByte: 160),
        gray400: Color(redByte: 130, greenByte: 130, blueByte: 130),
        gray500: Color(redByte: 98, greenByte: 98, blueByte: 96),
        gray600: Color(redByte: 68, greenByte: 67, blueByte: 65),
        gray700: Color(redByte: 43, greenByte: 42, blueByte: 39),
        gray800: Color(redByte: 19, greenByte: 17, blueByte: 13),
        gray900: Color(redByte: 15, greenByte: 13, blueByte: 8),
        gray950: Color(redByte: 13, greenByte: 10, blueByte: 5),
        brand50: Color(redByte: 251, greenByte: 242, blueByte: 232),
        brand100: Color(redByte: 244, greenByte: 222, blueByte: 199),
        brand200: Color(redByte: 233, greenByte: 195, blueByte: 155),
        brand300: Color(redByte: 220, greenByte: 170, blueByte: 112),
        brand400: Color(redByte: 205, greenByte: 145, blueByte: 69),
        brand500: Color(redByte: 193, greenByte: 126, blueByte: 33),
        brand600: Color(redByte: 162, greenByte: 106, blueByte: 31),
        brand700: Color(redByte: 132, greenByte: 87, blueByte: 28),
        brand800: Color(redByte: 103, greenByte: 69, blueByte: 25),
        brand900: Color(redByte: 75, greenByte: 51, blueByte: 21),
        brand950: Color(redByte: 49, greenByte: 34, blueByte: 17)
    )

    public static let jjk = Theme(
        id: "jjk",
        name: "JJK",
        scheme: .dark,
        background: Color(redByte: 12, greenByte: 13, blueByte: 16),
        foreground: Color(redByte: 181, greenByte: 183, blueByte: 185),
        paper: Color(redByte: 15, greenByte: 15, blueByte: 18),
        paperLighter: Color(redByte: 16, greenByte: 17, blueByte: 20),
        popup: Color(redByte: 15, greenByte: 16, blueByte: 19),
        hoverFrom: Color(redByte: 17, greenByte: 18, blueByte: 20),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 187, greenByte: 111, blueByte: 100),
        ring: Color(redByte: 211, greenByte: 154, blueByte: 145),
        mediaAccent: Color(redByte: 140, greenByte: 29, blueByte: 29),
        gray50: Color(redByte: 204, greenByte: 206, blueByte: 208),
        gray100: Color(redByte: 195, greenByte: 197, blueByte: 199),
        gray200: Color(redByte: 181, greenByte: 183, blueByte: 185),
        gray300: Color(redByte: 160, greenByte: 162, blueByte: 164),
        gray400: Color(redByte: 131, greenByte: 132, blueByte: 134),
        gray500: Color(redByte: 99, greenByte: 100, blueByte: 102),
        gray600: Color(redByte: 68, greenByte: 69, blueByte: 71),
        gray700: Color(redByte: 43, greenByte: 44, blueByte: 46),
        gray800: Color(redByte: 20, greenByte: 20, blueByte: 23),
        gray900: Color(redByte: 16, greenByte: 17, blueByte: 20),
        gray950: Color(redByte: 14, greenByte: 15, blueByte: 17),
        brand50: Color(redByte: 246, greenByte: 232, blueByte: 230),
        brand100: Color(redByte: 232, greenByte: 198, blueByte: 192),
        brand200: Color(redByte: 211, greenByte: 154, blueByte: 145),
        brand300: Color(redByte: 187, greenByte: 111, blueByte: 100),
        brand400: Color(redByte: 161, greenByte: 67, blueByte: 58),
        brand500: Color(redByte: 140, greenByte: 29, blueByte: 29),
        brand600: Color(redByte: 118, greenByte: 28, blueByte: 26),
        brand700: Color(redByte: 97, greenByte: 26, blueByte: 23),
        brand800: Color(redByte: 77, greenByte: 24, blueByte: 20),
        brand900: Color(redByte: 58, greenByte: 21, blueByte: 16),
        brand950: Color(redByte: 39, greenByte: 17, blueByte: 10)
    )

    public static let rainforest = Theme(
        id: "rainforest",
        name: "Rainforest",
        scheme: .dark,
        background: Color(redByte: 5, greenByte: 13, blueByte: 12),
        foreground: Color(redByte: 180, greenByte: 183, blueByte: 184),
        paper: Color(redByte: 8, greenByte: 15, blueByte: 15),
        paperLighter: Color(redByte: 10, greenByte: 17, blueByte: 16),
        popup: Color(redByte: 9, greenByte: 16, blueByte: 15),
        hoverFrom: Color(redByte: 11, greenByte: 18, blueByte: 17),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 122, greenByte: 188, blueByte: 145),
        ring: Color(redByte: 163, greenByte: 209, blueByte: 178),
        mediaAccent: Color(redByte: 29, greenByte: 151, blueByte: 90),
        gray50: Color(redByte: 202, greenByte: 206, blueByte: 206),
        gray100: Color(redByte: 193, greenByte: 197, blueByte: 197),
        gray200: Color(redByte: 180, greenByte: 183, blueByte: 184),
        gray300: Color(redByte: 158, greenByte: 162, blueByte: 162),
        gray400: Color(redByte: 128, greenByte: 132, blueByte: 132),
        gray500: Color(redByte: 96, greenByte: 100, blueByte: 100),
        gray600: Color(redByte: 65, greenByte: 69, blueByte: 69),
        gray700: Color(redByte: 40, greenByte: 44, blueByte: 44),
        gray800: Color(redByte: 15, greenByte: 20, blueByte: 20),
        gray900: Color(redByte: 10, greenByte: 17, blueByte: 16),
        gray950: Color(redByte: 7, greenByte: 15, blueByte: 14),
        brand50: Color(redByte: 235, greenByte: 245, blueByte: 237),
        brand100: Color(redByte: 204, greenByte: 229, blueByte: 212),
        brand200: Color(redByte: 163, greenByte: 209, blueByte: 178),
        brand300: Color(redByte: 122, greenByte: 188, blueByte: 145),
        brand400: Color(redByte: 76, greenByte: 167, blueByte: 113),
        brand500: Color(redByte: 29, greenByte: 151, blueByte: 90),
        brand600: Color(redByte: 31, greenByte: 127, blueByte: 77),
        brand700: Color(redByte: 30, greenByte: 104, blueByte: 63),
        brand800: Color(redByte: 28, greenByte: 81, blueByte: 51),
        brand900: Color(redByte: 24, greenByte: 60, blueByte: 39),
        brand950: Color(redByte: 20, greenByte: 39, blueByte: 27)
    )

    public static let mono = Theme(
        id: "mono",
        name: "Mono",
        scheme: .dark,
        background: Color(redByte: 0, greenByte: 0, blueByte: 0),
        foreground: Color(redByte: 179, greenByte: 180, blueByte: 182),
        paper: Color(redByte: 3, greenByte: 3, blueByte: 3),
        paperLighter: Color(redByte: 5, greenByte: 5, blueByte: 5),
        popup: Color(redByte: 4, greenByte: 4, blueByte: 4),
        hoverFrom: Color(redByte: 6, greenByte: 6, blueByte: 7),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 247, greenByte: 248, blueByte: 250),
        ring: Color(redByte: 250, greenByte: 250, blueByte: 251),
        mediaAccent: Color(redByte: 243, greenByte: 244, blueByte: 247),
        gray50: Color(redByte: 201, greenByte: 203, blueByte: 205),
        gray100: Color(redByte: 192, greenByte: 194, blueByte: 196),
        gray200: Color(redByte: 179, greenByte: 180, blueByte: 182),
        gray300: Color(redByte: 157, greenByte: 158, blueByte: 159),
        gray400: Color(redByte: 126, greenByte: 128, blueByte: 129),
        gray500: Color(redByte: 94, greenByte: 94, blueByte: 95),
        gray600: Color(redByte: 63, greenByte: 63, blueByte: 64),
        gray700: Color(redByte: 37, greenByte: 38, blueByte: 38),
        gray800: Color(redByte: 11, greenByte: 11, blueByte: 11),
        gray900: Color(redByte: 5, greenByte: 5, blueByte: 5),
        gray950: Color(redByte: 2, greenByte: 2, blueByte: 2),
        brand50: Color(redByte: 254, greenByte: 254, blueByte: 254),
        brand100: Color(redByte: 252, greenByte: 252, blueByte: 253),
        brand200: Color(redByte: 250, greenByte: 250, blueByte: 251),
        brand300: Color(redByte: 247, greenByte: 248, blueByte: 250),
        brand400: Color(redByte: 245, greenByte: 246, blueByte: 248),
        brand500: Color(redByte: 243, greenByte: 244, blueByte: 247),
        brand600: Color(redByte: 202, greenByte: 203, blueByte: 206),
        brand700: Color(redByte: 163, greenByte: 164, blueByte: 166),
        brand800: Color(redByte: 126, greenByte: 126, blueByte: 128),
        brand900: Color(redByte: 90, greenByte: 91, blueByte: 92),
        brand950: Color(redByte: 57, greenByte: 57, blueByte: 58)
    )

    public static let oled = Theme(
        id: "oled",
        name: "OLED",
        scheme: .dark,
        background: Color(redByte: 0, greenByte: 0, blueByte: 0),
        foreground: Color(redByte: 179, greenByte: 180, blueByte: 182),
        paper: Color(redByte: 3, greenByte: 3, blueByte: 3),
        paperLighter: Color(redByte: 5, greenByte: 5, blueByte: 5),
        popup: Color(redByte: 4, greenByte: 4, blueByte: 4),
        hoverFrom: Color(redByte: 6, greenByte: 6, blueByte: 7),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 243, greenByte: 243, blueByte: 243),
        ring: Color(redByte: 247, greenByte: 247, blueByte: 247),
        mediaAccent: Color(redByte: 237, greenByte: 237, blueByte: 237),
        gray50: Color(redByte: 201, greenByte: 203, blueByte: 205),
        gray100: Color(redByte: 192, greenByte: 194, blueByte: 196),
        gray200: Color(redByte: 179, greenByte: 180, blueByte: 182),
        gray300: Color(redByte: 157, greenByte: 158, blueByte: 159),
        gray400: Color(redByte: 126, greenByte: 128, blueByte: 129),
        gray500: Color(redByte: 94, greenByte: 94, blueByte: 95),
        gray600: Color(redByte: 63, greenByte: 63, blueByte: 64),
        gray700: Color(redByte: 37, greenByte: 38, blueByte: 38),
        gray800: Color(redByte: 11, greenByte: 11, blueByte: 11),
        gray900: Color(redByte: 5, greenByte: 5, blueByte: 5),
        gray950: Color(redByte: 2, greenByte: 2, blueByte: 2),
        brand50: Color(redByte: 253, greenByte: 253, blueByte: 253),
        brand100: Color(redByte: 250, greenByte: 250, blueByte: 250),
        brand200: Color(redByte: 247, greenByte: 247, blueByte: 247),
        brand300: Color(redByte: 243, greenByte: 243, blueByte: 243),
        brand400: Color(redByte: 240, greenByte: 240, blueByte: 240),
        brand500: Color(redByte: 237, greenByte: 237, blueByte: 237),
        brand600: Color(redByte: 197, greenByte: 197, blueByte: 197),
        brand700: Color(redByte: 159, greenByte: 159, blueByte: 159),
        brand800: Color(redByte: 123, greenByte: 123, blueByte: 123),
        brand900: Color(redByte: 88, greenByte: 88, blueByte: 88),
        brand950: Color(redByte: 56, greenByte: 56, blueByte: 56)
    )

    public static let ember = Theme(
        id: "ember",
        name: "Ember",
        scheme: .dark,
        background: Color(redByte: 20, greenByte: 17, blueByte: 15),
        foreground: Color(redByte: 183, greenByte: 184, blueByte: 185),
        paper: Color(redByte: 22, greenByte: 19, blueByte: 17),
        paperLighter: Color(redByte: 23, greenByte: 20, blueByte: 19),
        popup: Color(redByte: 22, greenByte: 20, blueByte: 18),
        hoverFrom: Color(redByte: 23, greenByte: 21, blueByte: 19),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 255, greenByte: 173, blueByte: 143),
        ring: Color(redByte: 255, greenByte: 198, blueByte: 177),
        mediaAccent: Color(redByte: 255, greenByte: 126, blueByte: 87),
        gray50: Color(redByte: 205, greenByte: 206, blueByte: 207),
        gray100: Color(redByte: 196, greenByte: 197, blueByte: 199),
        gray200: Color(redByte: 183, greenByte: 184, blueByte: 185),
        gray300: Color(redByte: 162, greenByte: 162, blueByte: 163),
        gray400: Color(redByte: 134, greenByte: 133, blueByte: 134),
        gray500: Color(redByte: 103, greenByte: 102, blueByte: 102),
        gray600: Color(redByte: 73, greenByte: 72, blueByte: 71),
        gray700: Color(redByte: 49, greenByte: 47, blueByte: 46),
        gray800: Color(redByte: 26, greenByte: 23, blueByte: 22),
        gray900: Color(redByte: 23, greenByte: 20, blueByte: 19),
        gray950: Color(redByte: 21, greenByte: 18, blueByte: 17),
        brand50: Color(redByte: 255, greenByte: 242, blueByte: 237),
        brand100: Color(redByte: 255, greenByte: 224, blueByte: 211),
        brand200: Color(redByte: 255, greenByte: 198, blueByte: 177),
        brand300: Color(redByte: 255, greenByte: 173, blueByte: 143),
        brand400: Color(redByte: 255, greenByte: 146, blueByte: 111),
        brand500: Color(redByte: 255, greenByte: 126, blueByte: 87),
        brand600: Color(redByte: 213, greenByte: 107, blueByte: 74),
        brand700: Color(redByte: 172, greenByte: 88, blueByte: 62),
        brand800: Color(redByte: 133, greenByte: 69, blueByte: 49),
        brand900: Color(redByte: 96, greenByte: 52, blueByte: 38),
        brand950: Color(redByte: 61, greenByte: 35, blueByte: 26)
    )

    public static let glacier = Theme(
        id: "glacier",
        name: "Glacier",
        scheme: .dark,
        background: Color(redByte: 14, greenByte: 19, blueByte: 25),
        foreground: Color(redByte: 182, greenByte: 185, blueByte: 188),
        paper: Color(redByte: 16, greenByte: 21, blueByte: 27),
        paperLighter: Color(redByte: 18, greenByte: 22, blueByte: 28),
        popup: Color(redByte: 17, greenByte: 21, blueByte: 27),
        hoverFrom: Color(redByte: 18, greenByte: 23, blueByte: 28),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 175, greenByte: 216, blueByte: 255),
        ring: Color(redByte: 201, greenByte: 228, blueByte: 255),
        mediaAccent: Color(redByte: 124, greenByte: 196, blueByte: 255),
        gray50: Color(redByte: 204, greenByte: 207, blueByte: 209),
        gray100: Color(redByte: 195, greenByte: 198, blueByte: 200),
        gray200: Color(redByte: 182, greenByte: 185, blueByte: 188),
        gray300: Color(redByte: 160, greenByte: 164, blueByte: 167),
        gray400: Color(redByte: 131, greenByte: 135, blueByte: 139),
        gray500: Color(redByte: 99, greenByte: 103, blueByte: 108),
        gray600: Color(redByte: 69, greenByte: 73, blueByte: 78),
        gray700: Color(redByte: 44, greenByte: 48, blueByte: 54),
        gray800: Color(redByte: 21, greenByte: 25, blueByte: 30),
        gray900: Color(redByte: 18, greenByte: 22, blueByte: 28),
        gray950: Color(redByte: 16, greenByte: 20, blueByte: 26),
        brand50: Color(redByte: 243, greenByte: 249, blueByte: 255),
        brand100: Color(redByte: 225, greenByte: 240, blueByte: 255),
        brand200: Color(redByte: 201, greenByte: 228, blueByte: 255),
        brand300: Color(redByte: 175, greenByte: 216, blueByte: 255),
        brand400: Color(redByte: 147, greenByte: 205, blueByte: 255),
        brand500: Color(redByte: 124, greenByte: 196, blueByte: 255),
        brand600: Color(redByte: 105, greenByte: 164, blueByte: 212),
        brand700: Color(redByte: 87, greenByte: 133, blueByte: 171),
        brand800: Color(redByte: 69, greenByte: 103, blueByte: 132),
        brand900: Color(redByte: 52, greenByte: 74, blueByte: 94),
        brand950: Color(redByte: 35, greenByte: 48, blueByte: 59)
    )

    public static let forest = Theme(
        id: "forest",
        name: "Forest",
        scheme: .dark,
        background: Color(redByte: 14, greenByte: 20, blueByte: 17),
        foreground: Color(redByte: 182, greenByte: 185, blueByte: 185),
        paper: Color(redByte: 16, greenByte: 22, blueByte: 19),
        paperLighter: Color(redByte: 18, greenByte: 23, blueByte: 20),
        popup: Color(redByte: 17, greenByte: 22, blueByte: 20),
        hoverFrom: Color(redByte: 18, greenByte: 23, blueByte: 21),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 164, greenByte: 229, blueByte: 193),
        ring: Color(redByte: 193, greenByte: 237, blueByte: 212),
        mediaAccent: Color(redByte: 107, greenByte: 214, blueByte: 160),
        gray50: Color(redByte: 204, greenByte: 207, blueByte: 208),
        gray100: Color(redByte: 195, greenByte: 198, blueByte: 199),
        gray200: Color(redByte: 182, greenByte: 185, blueByte: 185),
        gray300: Color(redByte: 160, greenByte: 164, blueByte: 164),
        gray400: Color(redByte: 131, greenByte: 135, blueByte: 135),
        gray500: Color(redByte: 99, greenByte: 104, blueByte: 102),
        gray600: Color(redByte: 69, greenByte: 74, blueByte: 72),
        gray700: Color(redByte: 44, greenByte: 49, blueByte: 47),
        gray800: Color(redByte: 21, greenByte: 26, blueByte: 23),
        gray900: Color(redByte: 18, greenByte: 23, blueByte: 20),
        gray950: Color(redByte: 16, greenByte: 21, blueByte: 18),
        brand50: Color(redByte: 241, greenByte: 251, blueByte: 245),
        brand100: Color(redByte: 221, greenByte: 245, blueByte: 231),
        brand200: Color(redByte: 193, greenByte: 237, blueByte: 212),
        brand300: Color(redByte: 164, greenByte: 229, blueByte: 193),
        brand400: Color(redByte: 133, greenByte: 221, blueByte: 174),
        brand500: Color(redByte: 107, greenByte: 214, blueByte: 160),
        brand600: Color(redByte: 91, greenByte: 179, blueByte: 134),
        brand700: Color(redByte: 76, greenByte: 145, blueByte: 109),
        brand800: Color(redByte: 61, greenByte: 112, blueByte: 85),
        brand900: Color(redByte: 46, greenByte: 81, blueByte: 62),
        brand950: Color(redByte: 32, greenByte: 52, blueByte: 41)
    )

    public static let plum = Theme(
        id: "plum",
        name: "Plum",
        scheme: .dark,
        background: Color(redByte: 21, greenByte: 17, blueByte: 24),
        foreground: Color(redByte: 183, greenByte: 184, blueByte: 187),
        paper: Color(redByte: 23, greenByte: 19, blueByte: 26),
        paperLighter: Color(redByte: 24, greenByte: 20, blueByte: 27),
        popup: Color(redByte: 23, greenByte: 20, blueByte: 26),
        hoverFrom: Color(redByte: 24, greenByte: 21, blueByte: 27),
        ink: Color(redByte: 255, greenByte: 255, blueByte: 255),
        border: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        muted: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.40),
        mutedHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.60),
        subtle: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.06),
        subtleHighlight: Color(redByte: 255, greenByte: 255, blueByte: 255, alpha: 0.08),
        brandText: Color(redByte: 238, greenByte: 190, blueByte: 246),
        ring: Color(redByte: 243, greenByte: 210, blueByte: 249),
        mediaAccent: Color(redByte: 226, greenByte: 155, blueByte: 240),
        gray50: Color(redByte: 205, greenByte: 206, blueByte: 209),
        gray100: Color(redByte: 196, greenByte: 197, blueByte: 200),
        gray200: Color(redByte: 183, greenByte: 184, blueByte: 187),
        gray300: Color(redByte: 163, greenByte: 162, blueByte: 167),
        gray400: Color(redByte: 134, greenByte: 133, blueByte: 138),
        gray500: Color(redByte: 103, greenByte: 102, blueByte: 107),
        gray600: Color(redByte: 74, greenByte: 72, blueByte: 77),
        gray700: Color(redByte: 50, greenByte: 47, blueByte: 53),
        gray800: Color(redByte: 26, greenByte: 23, blueByte: 29),
        gray900: Color(redByte: 24, greenByte: 20, blueByte: 27),
        gray950: Color(redByte: 22, greenByte: 18, blueByte: 25),
        brand50: Color(redByte: 253, greenByte: 245, blueByte: 254),
        brand100: Color(redByte: 249, greenByte: 230, blueByte: 252),
        brand200: Color(redByte: 243, greenByte: 210, blueByte: 249),
        brand300: Color(redByte: 238, greenByte: 190, blueByte: 246),
        brand400: Color(redByte: 231, greenByte: 170, blueByte: 242),
        brand500: Color(redByte: 226, greenByte: 155, blueByte: 240),
        brand600: Color(redByte: 189, greenByte: 130, blueByte: 200),
        brand700: Color(redByte: 152, greenByte: 106, blueByte: 161),
        brand800: Color(redByte: 118, greenByte: 83, blueByte: 124),
        brand900: Color(redByte: 85, greenByte: 61, blueByte: 89),
        brand950: Color(redByte: 54, greenByte: 40, blueByte: 57)
    )

    public static let paper = Theme(
        id: "paper",
        name: "Paper",
        scheme: .light,
        background: Color(redByte: 248, greenByte: 245, blueByte: 239),
        foreground: Color(redByte: 56, greenByte: 53, blueByte: 63),
        paper: Color(redByte: 242, greenByte: 239, blueByte: 233),
        paperLighter: Color(redByte: 236, greenByte: 233, blueByte: 228),
        popup: Color(redByte: 239, greenByte: 236, blueByte: 231),
        hoverFrom: Color(redByte: 233, greenByte: 230, blueByte: 225),
        ink: Color(redByte: 23, greenByte: 20, blueByte: 33),
        border: Color(redByte: 23, greenByte: 20, blueByte: 33, alpha: 0.16),
        muted: Color(redByte: 23, greenByte: 20, blueByte: 33, alpha: 0.70),
        mutedHighlight: Color(redByte: 23, greenByte: 20, blueByte: 33, alpha: 0.82),
        subtle: Color(redByte: 23, greenByte: 20, blueByte: 33, alpha: 0.08),
        subtleHighlight: Color(redByte: 23, greenByte: 20, blueByte: 33, alpha: 0.12),
        brandText: Color(redByte: 64, greenByte: 48, blueByte: 125),
        ring: Color(redByte: 66, greenByte: 50, blueByte: 130),
        mediaAccent: Color(redByte: 87, greenByte: 64, blueByte: 181),
        gray50: Color(redByte: 38, greenByte: 34, blueByte: 46),
        gray100: Color(redByte: 45, greenByte: 42, blueByte: 53),
        gray200: Color(redByte: 56, greenByte: 53, blueByte: 63),
        gray300: Color(redByte: 75, greenByte: 72, blueByte: 81),
        gray400: Color(redByte: 103, greenByte: 100, blueByte: 107),
        gray500: Color(redByte: 137, greenByte: 134, blueByte: 138),
        gray600: Color(redByte: 173, greenByte: 169, blueByte: 171),
        gray700: Color(redByte: 200, greenByte: 197, blueByte: 196),
        gray800: Color(redByte: 221, greenByte: 217, blueByte: 214),
        gray900: Color(redByte: 231, greenByte: 228, blueByte: 224),
        gray950: Color(redByte: 239, greenByte: 236, blueByte: 231),
        brand50: Color(redByte: 45, greenByte: 35, blueByte: 80),
        brand100: Color(redByte: 56, greenByte: 42, blueByte: 105),
        brand200: Color(redByte: 66, greenByte: 50, blueByte: 130),
        brand300: Color(redByte: 71, greenByte: 53, blueByte: 142),
        brand400: Color(redByte: 79, greenByte: 59, blueByte: 161),
        brand500: Color(redByte: 87, greenByte: 64, blueByte: 181),
        brand600: Color(redByte: 110, greenByte: 85, blueByte: 190),
        brand700: Color(redByte: 131, greenByte: 107, blueByte: 200),
        brand800: Color(redByte: 161, greenByte: 140, blueByte: 213),
        brand900: Color(redByte: 197, greenByte: 183, blueByte: 229),
        brand950: Color(redByte: 217, greenByte: 206, blueByte: 238)
    )

    public static let all: [Theme] = [
        .`default`,
        .midnight,
        .deepPurple,
        .desertFlower,
        .pink,
        .sun,
        .jjk,
        .rainforest,
        .mono,
        .oled,
        .ember,
        .glacier,
        .forest,
        .plum,
        .paper,
    ]
}

private struct AkaruThemeKey: EnvironmentKey {
    static let defaultValue: Theme = .`default`
}

public extension EnvironmentValues {
    var akaruTheme: Theme {
        get { self[AkaruThemeKey.self] }
        set { self[AkaruThemeKey.self] = newValue }
    }
}

public extension View {
    func akaruTheme(_ theme: Theme) -> some View {
        environment(\.akaruTheme, theme)
    }
}
