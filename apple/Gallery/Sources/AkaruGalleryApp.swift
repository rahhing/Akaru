import AkaruUI
import Observation
import SwiftUI

enum GalleryPage: String, CaseIterable, Identifiable, Sendable {
    case tokens = "01-tokens"
    case buttonsBadges = "02-buttons-badges"
    case cardsRails = "03-cards-rails"
    case heroBanner = "04-hero-banner"
    case navigation = "05-navigation"
    case settingsForms = "06-settings-forms"
    case statesToasts = "07-states-toasts"
    case themes = "08-themes"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .tokens: "Tokens & Type"
        case .buttonsBadges: "Buttons & Badges"
        case .cardsRails: "Cards & Rails"
        case .heroBanner: "Hero & Chips"
        case .navigation: "Navigation"
        case .settingsForms: "Settings"
        case .statesToasts: "States & Toasts"
        case .themes: "Themes"
        }
    }

    var shortTitle: String {
        switch self {
        case .tokens: "Tokens"
        case .buttonsBadges: "Buttons"
        case .cardsRails: "Cards"
        case .heroBanner: "Hero"
        case .navigation: "Nav"
        case .settingsForms: "Settings"
        case .statesToasts: "States"
        case .themes: "Themes"
        }
    }

    var icon: AkaruIcon {
        switch self {
        case .tokens: .type
        case .buttonsBadges: .zap
        case .cardsRails: .libraries
        case .heroBanner: .sparkles
        case .navigation: .columns2
        case .settingsForms: .settings
        case .statesToasts: .bell
        case .themes: .image
        }
    }
}

@MainActor
@Observable
final class GalleryModel {
    var selectedPage: GalleryPage
    var selectedTheme: Theme
    var isScreenshotMode: Bool
    var lastActionMessage: String

    init(arguments: [String] = ProcessInfo.processInfo.arguments) {
        self.selectedPage = Self.initialPage(from: arguments)
        self.selectedTheme = Self.initialTheme(from: arguments)
        self.isScreenshotMode = arguments.contains("--screenshot")
        self.lastActionMessage = ""
    }

    func selectPage(_ page: GalleryPage) {
        selectedPage = page
    }

    func selectTheme(_ theme: Theme) {
        selectedTheme = theme
    }

    func handleURL(_ url: URL) {
        guard url.scheme == "akarugallery" else {
            return
        }

        let slug = url.host == "page" ? url.pathComponents.dropFirst().first : url.host
        if let slug, let page = GalleryPage(rawValue: slug) {
            selectedPage = page
        }

        if let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
           let themeID = components.queryItems?.first(where: { $0.name == "theme" })?.value,
           let theme = Theme.all.first(where: { $0.id == themeID })
        {
            selectedTheme = theme
        }
    }

    func recordAction(_ message: String) {
        lastActionMessage = message
    }

    private static func value(after flag: String, in arguments: [String]) -> String? {
        guard let index = arguments.firstIndex(of: flag), arguments.indices.contains(index + 1) else {
            return nil
        }

        return arguments[index + 1]
    }

    private static func initialPage(from arguments: [String]) -> GalleryPage {
        guard let raw = value(after: "--page", in: arguments) else {
            return .tokens
        }

        return GalleryPage(rawValue: raw) ?? .tokens
    }

    private static func initialTheme(from arguments: [String]) -> Theme {
        guard let id = value(after: "--theme", in: arguments) else {
            return .default
        }

        return Theme.all.first(where: { $0.id == id }) ?? .default
    }
}

@main
struct AkaruGalleryApp: App {
    @State private var model = GalleryModel()

    var body: some Scene {
        WindowGroup {
            GalleryRootView(model: model)
                .akaruTheme(model.selectedTheme)
                .preferredColorScheme(model.selectedTheme.isDark ? .dark : .light)
                .onOpenURL { url in
                    model.handleURL(url)
                }
        }
    }
}
