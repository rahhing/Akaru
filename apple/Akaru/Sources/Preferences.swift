import AkaruKit
import AkaruUI
import SwiftUI

extension ThemePreset {
    static let presets: [Self] = [.default, .midnight, .deepPurple, .desertFlower, .pink, .sun, .jjk, .rainforest, .mono, .oled, .ember, .glacier, .forest, .plum, .paper]

    var theme: Theme {
        switch self {
        case .default, .custom: .default
        case .midnight: .midnight
        case .deepPurple: .deepPurple
        case .desertFlower: .desertFlower
        case .pink: .pink
        case .sun: .sun
        case .jjk: .jjk
        case .rainforest: .rainforest
        case .mono: .mono
        case .oled: .oled
        case .ember: .ember
        case .glacier: .glacier
        case .forest: .forest
        case .plum: .plum
        case .paper: .paper
        }
    }
}

struct Preferences: View {
    @Environment(Session.self) private var session
    @Environment(\.akaruTheme) private var theme
    @State private var draft: ProfileSettings?
    @State private var saving = false

    var body: some View {
        Form {
            Section {
                Button(session.profile?.displayName ?? "Profiles", systemImage: "person.crop.circle") { session.showProfiles = true }
                NavigationLink(value: Destination.servers) { Label("Media servers", systemImage: "server.rack") }
            }
            .listRowBackground(theme.paper)

            if let value = Binding($draft) {
                Section("Appearance") {
                    Picker("Theme", selection: value.interface.theme.preset) {
                        ForEach(ThemePreset.presets, id: \.self) { preset in
                            Text(preset.theme.name).tag(preset)
                        }
                    }
                    Picker("Media cards", selection: value.appearance.mediaCardSize) {
                        Text("Compact").tag(CardSize.compact)
                        Text("Default").tag(CardSize.default)
                        Text("Large").tag(CardSize.large)
                    }
                    Picker("Navigation", selection: value.appearance.navigationStyle) {
                        Text("Classic").tag(AkaruKit.NavigationStyle.classic)
                        Text("Floating").tag(AkaruKit.NavigationStyle.floating)
                    }
                    Toggle("Opaque sidebar", isOn: value.interface.navigation.disableSidebarTransparency)
                    Toggle("Blur navigation", isOn: value.appearance.navigationBlur)
                    Toggle("Rotate featured titles", isOn: value.interface.accessibility.heroRotation)
                    Toggle("Show Home banner", isOn: Binding(
                        get: { value.wrappedValue.interface.banners.home != .none },
                        set: { value.wrappedValue.interface.banners.home = $0 ? .dynamic : .none }
                    ))
                }
                .listRowBackground(theme.paper)

                Section("Content") {
                    Toggle("Hide spoilers", isOn: value.interface.content.hideSpoilers)
                    Toggle("Hide episode images", isOn: value.interface.content.hideSpoilerThumbnails)
                    Toggle("Hide episode titles", isOn: value.interface.content.hideSpoilerTitles)
                    Toggle("Hide episode summaries", isOn: value.interface.content.hideSpoilerDescriptions)
                    Toggle("Hide audience scores", isOn: value.interface.content.hideAudienceScore)
                    Toggle("Allow adult content", isOn: value.interface.content.adultContent)
                    Toggle("Blur adult content", isOn: value.interface.content.blurAdultContent)
                }
                .listRowBackground(theme.paper)

                Section("Playback") {
                    Toggle("Enable subtitles", isOn: value.player.subtitlesEnabled)
                    TextField("Subtitle language", text: value.player.subtitleLanguage)
                    TextField("Audio language", text: value.player.audioLanguage)
                    Stepper("Volume \(value.wrappedValue.player.volume)%", value: value.player.volume, in: 0...100, step: 5)
                    Stepper("Speed \(value.wrappedValue.player.speedPercent)%", value: value.player.speedPercent, in: 25...300, step: 25)
                    Stepper("Subtitle scale \(value.wrappedValue.player.subtitleScalePercent)%", value: value.player.subtitleScalePercent, in: 50...200, step: 5)
                    Toggle("Show video details", isOn: value.player.showVideoDetails)
                }
                .listRowBackground(theme.paper)
            }
        }
        .disabled(saving)
        .onAppear { draft = session.settings }
        .scrollContentBackground(.hidden)
        .background(theme.background)
        .toolbar {
            if draft != session.settings {
                Button("Save") { save() }.disabled(saving)
            }
        }
    }

    private func save() {
        guard var settings = draft else { return }

        saving = true
        settings.interface.theme.scheme = settings.interface.theme.preset.theme.isDark ? .dark : .light

        Task {
            defer { saving = false }

            do {
                try await session.core.setSettings(settings: settings)
                session.settings = try session.core.settings()
                draft = session.settings
                if session.demo { try await session.catalog.setSettings(settings: settings) }
                session.revision += 1
            } catch {
                session.failure = error.localizedDescription
            }
        }
    }
}
