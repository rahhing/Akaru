import AkaruPlayer
import AkaruUI
import SwiftUI

private struct SampleStream: Identifiable, Hashable {
    let id: String
    let title: String
    let subtitle: String
    let urlString: String
    let startPosition: TimeInterval
    let markers: [PlayerMarker]

    static let bigBuckBunny = SampleStream(
        id: "bbb",
        title: "Big Buck Bunny",
        subtitle: "Blender Foundation · 1080p HLS",
        urlString: "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8",
        startPosition: 28,
        markers: [
            PlayerMarker(title: "Intro", startTime: 0, endTime: 22, kind: .intro),
            PlayerMarker(title: "Credits", startTime: 560, endTime: 596, kind: .credits),
        ]
    )

    static let appleBipBop = SampleStream(
        id: "bipbop",
        title: "Apple HLS Test",
        subtitle: "Advanced fMP4 · Multi-Audio & Subtitles",
        urlString: "https://devstreaming-cdn.apple.com/videos/streaming/examples/img_bipbop_adv_example_fmp4/master.m3u8",
        startPosition: 0,
        markers: []
    )

    static let all: [SampleStream] = [.bigBuckBunny, .appleBipBop]
}

@MainActor
struct HarnessRootView: View {
    @State private var player = MPVPlayer()
    @State private var activeStream: SampleStream? = .bigBuckBunny
    @State private var lastProgressSummary: String = "No progress events yet"

    var body: some View {
        Group {
            if activeStream != nil {
                PlayerView(player: player)
                    .transition(.opacity)
            } else {
                launcherView
            }
        }
        .akaruTheme(.default)
        .onAppear {
            configureCallbacks()
            if let initial = activeStream {
                startStream(initial)
            }
        }
    }

    private var launcherView: some View {
        NavigationStack {
            List {
                Section("Test Streams") {
                    ForEach(SampleStream.all) { stream in
                        Button {
                            activeStream = stream
                            startStream(stream)
                        } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(stream.title)
                                    .font(AkaruTypography.h5)
                                    .foregroundStyle(OverlayColors.light)

                                Text(stream.subtitle)
                                    .font(AkaruTypography.meta)
                                    .foregroundStyle(OverlayColors.light.opacity(0.6))
                            }
                            .padding(.vertical, 6)
                        }
                    }
                }

                Section("Last Progress Report") {
                    Text(lastProgressSummary)
                        .font(AkaruTypography.meta.monospacedDigit())
                        .foregroundStyle(OverlayColors.light.opacity(0.8))
                }
            }
            .navigationTitle("AkaruPlayer Harness")
        }
    }

    private func configureCallbacks() {
        player.progressReportInterval = 10
        player.onProgress = { event in
            let timestamp = MPVUtilities.formatTimestamp(event.position)
            let total = MPVUtilities.formatTimestamp(event.duration)
            lastProgressSummary = "\(event.reason.rawValue): \(timestamp) / \(total)"
        }
        player.onClose = {
            activeStream = nil
        }
    }

    private func startStream(_ stream: SampleStream) {
        guard let url = URL(string: stream.urlString) else {
            return
        }

        player.load(
            url: url,
            title: stream.title,
            subtitle: stream.subtitle,
            startPosition: stream.startPosition,
            markers: stream.markers
        )
    }
}
