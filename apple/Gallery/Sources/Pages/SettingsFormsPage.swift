import AkaruUI
import SwiftUI

struct SettingsFormsPage: View {
    let onAction: (String) -> Void

    @Environment(\.akaruTheme) private var theme
    @State private var activeTab = 0
    @State private var expandNav = true
    @State private var blurEnabled = false
    @State private var bannerMode = "Dynamic"
    @State private var serverHost = "media.local"
    @State private var transparency: Double = 35

    var body: some View {
        VStack(alignment: .leading, spacing: AkaruTokens.sectionGap) {
            SectionHeader("Settings & Forms")

            GalleryGroupCard("SettingsSidebarTab") {
                VStack(spacing: 5) {
                    SettingsSidebarTab(
                        label: "Appearance",
                        icon: .sparkles,
                        isCurrent: activeTab == 0
                    ) {
                        activeTab = 0
                    }

                    SettingsSidebarTab(
                        label: "Playback",
                        icon: .play,
                        isCurrent: activeTab == 1,
                        isFocused: true
                    ) {
                        activeTab = 1
                    }

                    SettingsSidebarTab(
                        label: "Library & Sync",
                        icon: .libraries,
                        isCurrent: activeTab == 2
                    ) {
                        activeTab = 2
                    }
                }
                .padding(12)
                .frame(maxWidth: AkaruTokens.settingsTabWidth)
                .background(theme.background, in: RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))
            }

            SettingsSectionCard(
                title: "Appearance",
                intro: "Choose how the navigation bar looks, where artwork appears, and how transparent surfaces behave.",
                icon: .sparkles
            ) {
                VStack(spacing: 8) {
                    SettingsRow(
                        row: SettingRowItem(
                            id: "expand-nav",
                            label: "Expand sidebar on hover",
                            detail: "Widen the icon rail to show labels when hovered.",
                            kind: .toggle(isOn: expandNav)
                        ),
                        onToggle: { next in
                            expandNav = next
                            onAction("Expand: \(next)")
                        }
                    )

                    SettingsRow(
                        row: SettingRowItem(
                            id: "blur-nav",
                            label: "Reduce motion override",
                            detail: "Disable spring transitions across navigation surfaces.",
                            kind: .toggle(isOn: blurEnabled)
                        ),
                        onToggle: { next in
                            blurEnabled = next
                            onAction("Blur: \(next)")
                        }
                    )

                    SettingsRow(
                        row: SettingRowItem(
                            id: "banner-mode",
                            label: "Home screen banner",
                            detail: "Pick where Home banner artwork comes from.",
                            kind: .picker(selected: bannerMode, options: ["Dynamic", "Custom", "None"])
                        ),
                        onSelectOption: { option in
                            bannerMode = option
                            onAction("Banner: \(option)")
                        }
                    )

                    SettingsRow(
                        row: SettingRowItem(
                            id: "server-host",
                            label: "Server address",
                            detail: "Hostname for local media syncing.",
                            kind: .textField(value: serverHost, applyLabel: "Apply")
                        ),
                        onApplyText: { value in
                            serverHost = value
                            onAction("Host: \(value)")
                        }
                    )

                    SettingsRow(
                        row: SettingRowItem(
                            id: "transparency",
                            label: "Navigation transparency",
                            detail: "Adjust glass blending strength.",
                            kind: .slider(
                                value: transparency,
                                range: 0...100,
                                step: 5,
                                valueLabel: transparency == 0 ? "Solid" : "\(Int(transparency))%"
                            )
                        ),
                        onSliderChange: { value in
                            transparency = value
                        }
                    )

                    SettingsRow(
                        row: SettingRowItem(
                            id: "spotlight-key",
                            label: "Spotlight shortcut",
                            detail: "Open quick search from anywhere.",
                            kind: .action(label: "Cmd+J")
                        ),
                        onAction: {
                            onAction("Shortcut")
                        }
                    )

                    SettingsRow(
                        row: SettingRowItem(
                            id: "disabled-row",
                            label: "Hardware acceleration",
                            detail: "Managed by the active platform decoder.",
                            kind: .toggle(isOn: true),
                            isEnabled: false
                        )
                    )
                }
            }
        }
    }
}
