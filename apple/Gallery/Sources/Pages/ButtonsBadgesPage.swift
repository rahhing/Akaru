import AkaruUI
import SwiftUI

struct ButtonsBadgesPage: View {
    let onAction: (String) -> Void

    @Environment(\.akaruTheme) private var theme
    @State private var toggleOn = true
    @State private var toggleOff = false

    var body: some View {
        VStack(alignment: .leading, spacing: AkaruTokens.sectionGap) {
            SectionHeader("Buttons & Badges", count: "All intents & states")

            GalleryGroupCard("Button Intents & States") {
                VStack(alignment: .leading, spacing: 12) {
                    FlowWrapLayout(spacing: 8) {
                        AkaruButton("White", icon: .play, intent: .white, size: .md, rounded: true) {
                            onAction("White")
                        }
                        AkaruButton("White Subtle", icon: .play, intent: .whiteSubtle, size: .md) {
                            onAction("White Subtle")
                        }
                        AkaruButton("Primary Subtle", icon: .plus, intent: .primarySubtle, size: .md) {
                            onAction("Primary Subtle")
                        }
                        AkaruButton("Gray Subtle", intent: .graySubtle, size: .md) {
                            onAction("Gray Subtle")
                        }
                        AkaruButton("Gray Outline", intent: .grayOutline, size: .md) {
                            onAction("Gray Outline")
                        }
                        AkaruButton("Gray Basic", icon: .externalLink, iconAfter: true, intent: .grayBasic, size: .md) {
                            onAction("Gray Basic")
                        }
                        AkaruButton("Danger", icon: .trash, intent: .danger, size: .md) {
                            onAction("Danger")
                        }
                        AkaruButton("Focused", intent: .grayOutline, size: .md, isFocused: true) {
                            onAction("Focused")
                        }
                        AkaruButton("Disabled", intent: .graySubtle, size: .md, isEnabled: false) {}
                    }

                    ZStack {
                        if let heroURL = SampleData.artworkURL("hero-1") {
                            AsyncImage(url: heroURL) { phase in
                                if case .success(let image) = phase {
                                    image.resizable().scaledToFill()
                                } else {
                                    theme.gray800
                                }
                            }
                            .frame(height: 68)
                            .clipped()
                        } else {
                            theme.gray800.frame(height: 68)
                        }

                        HStack(spacing: 10) {
                            AkaruButton("Glass Subtle", icon: .sparkles, intent: .graySubtle, size: .md, rounded: true, glass: true) {
                                onAction("Glass Subtle")
                            }
                            AkaruButton("Glass Outline", intent: .grayOutline, size: .md, rounded: true, glass: true) {
                                onAction("Glass Outline")
                            }
                            AkaruIconButton(icon: .settings, accessibilityLabel: "Settings", intent: .graySubtle, glass: true) {
                                onAction("Glass Icon")
                            }
                        }
                    }
                    .clipShape(RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))
                }
            }

            GalleryGroupCard("Button Sizes & PillButton") {
                VStack(alignment: .leading, spacing: 12) {
                    FlowWrapLayout(spacing: 8) {
                        AkaruButton("XS 24", size: .xs) { onAction("XS") }
                        AkaruButton("SM 32", size: .sm) { onAction("SM") }
                        AkaruButton("MD 36", size: .md) { onAction("MD") }
                        AkaruButton("LG 40", size: .lg) { onAction("LG") }
                        AkaruButton("XL 48", size: .xl) { onAction("XL") }
                    }

                    FlowWrapLayout(spacing: 8) {
                        PillButton("Pill Subtle", size: .sm) { onAction("Pill Subtle") }
                        PillButton("Pill Outline", outline: true, size: .sm) { onAction("Pill Outline") }
                        PillButton("Pill MD", outline: false, isFocused: true, size: .md) { onAction("Pill MD") }
                    }
                }
            }

            GalleryGroupCard("Icon Buttons, Download States & Toolbar") {
                VStack(alignment: .leading, spacing: 14) {
                    FlowWrapLayout(spacing: 10) {
                        AkaruIconButton(icon: .play, accessibilityLabel: "Play", intent: .white, size: .md) { onAction("Icon White") }
                        AkaruIconButton(icon: .heart, accessibilityLabel: "Favorite", intent: .primarySubtle, size: .md) { onAction("Icon Primary") }
                        AkaruIconButton(icon: .ellipsis, accessibilityLabel: "More", intent: .grayOutline, size: .md, isFocused: true) { onAction("Icon Focused") }
                        AkaruIconButton(icon: .trash, accessibilityLabel: "Delete", intent: .danger, size: .md) { onAction("Icon Danger") }
                        AkaruIconButton(icon: .close, accessibilityLabel: "Disabled", intent: .graySubtle, size: .md, isEnabled: false) {}
                    }

                    FlowWrapLayout(spacing: 10) {
                        DownloadButton(status: DownloadStatus(phase: .idle)) { onAction("Idle") }
                        DownloadButton(status: DownloadStatus(phase: .queued)) { onAction("Queued") }
                        DownloadButton(status: DownloadStatus(phase: .running, fraction: 0.65)) { onAction("Running") }
                        DownloadButton(status: DownloadStatus(phase: .paused, fraction: 0.4)) { onAction("Paused") }
                        DownloadButton(status: DownloadStatus(phase: .done)) { onAction("Done") }
                        DownloadButton(status: DownloadStatus(phase: .failed)) { onAction("Failed") }
                        DownloadButton(status: DownloadStatus(phase: .rejected)) { onAction("Rejected") }
                    }

                    HStack(spacing: 16) {
                        ToggleSwitch("On", isOn: $toggleOn)
                        ToggleSwitch("Off", isOn: $toggleOff)
                        ToggleSwitch("Focused", isOn: .constant(true), isFocused: true)
                        ToggleSwitch("Disabled", isOn: .constant(false), isEnabled: false)
                    }

                    CapsuleToolbar {
                        AkaruIconButton(icon: .skipBack, accessibilityLabel: "Previous", intent: .grayBasic, size: .sm) { onAction("Prev") }
                        AkaruIconButton(icon: .play, accessibilityLabel: "Play", intent: .grayBasic, size: .sm) { onAction("Play") }
                        AkaruIconButton(icon: .skipForward, accessibilityLabel: "Next", intent: .grayBasic, size: .sm) { onAction("Next") }
                        AkaruIconButton(icon: .captions, accessibilityLabel: "Subtitles", intent: .grayBasic, size: .sm) { onAction("Captions") }
                    }
                }
            }

            GalleryGroupCard("Badges & Scores") {
                VStack(alignment: .leading, spacing: 12) {
                    FlowWrapLayout(spacing: 8) {
                        SoftBadge("Neutral", tone: .neutral, size: .sm)
                        SoftBadge("Primary", tone: .primary, size: .md)
                        SoftBadge("On Plex", tone: .info, size: .md)
                        SoftBadge("Local", tone: .success, size: .md)
                        SoftBadge("Filler", tone: .warning, size: .lg)
                        SoftBadge("Failed", tone: .danger, size: .xl)
                    }

                    FlowWrapLayout(spacing: 8) {
                        ScoreBadge(score: 92, text: "9.2")
                        ScoreBadge(score: 76, text: "7.6")
                        ScoreBadge(score: 64, text: "6.4")
                        ScoreBadge(score: 48, text: "4.8")
                        ScoreBadge(score: 30, text: "3.0")
                        ScoreBadge(score: 88, text: "8.8", cardCorner: true)
                    }

                    FlowWrapLayout(spacing: 8) {
                        AudienceScore(score: 91, text: "9.1")
                        AudienceScore(score: 75, text: "7.5")
                        AudienceScore(score: 63, text: "6.3")
                        AudienceScore(score: 45, text: "4.5")
                        AudienceScore(score: 28, text: "2.8")
                        StatusPill("Available")
                        AiringBadge(releasing: true)
                        AiringBadge(releasing: false)
                    }
                }
            }

            GalleryGroupCard("FocusRing & ButtonRing") {
                HStack(spacing: 20) {
                    Text("FocusRing")
                        .font(AkaruTypography.fieldLabel)
                        .foregroundStyle(theme.ink)
                        .padding(.horizontal, 16)
                        .frame(height: 40)
                        .background(theme.subtle, in: RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous))
                        .overlay {
                            FocusRing(shown: true, radius: AkaruTokens.radius)
                        }

                    Text("ButtonRing")
                        .font(AkaruTypography.fieldLabel)
                        .foregroundStyle(theme.ink)
                        .padding(.horizontal, 16)
                        .frame(height: 40)
                        .background(theme.subtle, in: Capsule())
                        .overlay {
                            ButtonRing(shown: true, radius: 20)
                        }
                }
            }
        }
    }
}

struct FlowWrapLayout: Layout {
    let spacing: CGFloat

    init(spacing: CGFloat = 8) {
        self.spacing = spacing
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let maxWidth = proposal.width ?? .infinity
        var currentX: CGFloat = 0
        var currentY: CGFloat = 0
        var rowHeight: CGFloat = 0
        var totalWidth: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)

            if currentX > 0 && currentX + size.width > maxWidth {
                currentX = 0
                currentY += rowHeight + spacing
                rowHeight = 0
            }

            totalWidth = max(totalWidth, currentX + size.width)
            currentX += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }

        return CGSize(
            width: proposal.width ?? totalWidth,
            height: currentY + rowHeight
        )
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var currentX = bounds.minX
        var currentY = bounds.minY
        var rowHeight: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)

            if currentX > bounds.minX && currentX + size.width > bounds.maxX {
                currentX = bounds.minX
                currentY += rowHeight + spacing
                rowHeight = 0
            }

            subview.place(
                at: CGPoint(x: currentX, y: currentY),
                proposal: ProposedViewSize(size)
            )
            currentX += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }
    }
}
