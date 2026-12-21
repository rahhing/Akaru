import AkaruUI
import SwiftUI

#if os(iOS)
import UIKit
#endif

@MainActor
public struct PlayerView: View {
    @Bindable private var player: MPVPlayer
    private let allowsExternalSubtitleInput: Bool
    private let prefersLandscape: Bool

    @Environment(\.akaruTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase

    @State private var controlsVisible = true
    @State private var autoHideTask: Task<Void, Never>?
    @State private var isScrubbing = false
    @State private var scrubFraction: Double = 0
    @State private var skipFeedbackSide: SkipSide?
    @State private var skipFeedbackAmount: Int = 0
    @State private var skipFeedbackTask: Task<Void, Never>?
    @State private var showExternalSubtitlePrompt = false
    @State private var externalSubtitleURLText = ""
    @State private var externalSubtitleTitleText = ""

    private enum SkipSide {
        case backward
        case forward
    }

    public init(
        player: MPVPlayer,
        allowsExternalSubtitleInput: Bool = true,
        prefersLandscape: Bool = true
    ) {
        self.player = player
        self.allowsExternalSubtitleInput = allowsExternalSubtitleInput
        self.prefersLandscape = prefersLandscape
    }

    public var body: some View {
        GeometryReader { geometry in
            let isCompactWidth = geometry.size.width < 600

            ZStack {
                OverlayColors.dark
                    .ignoresSafeArea()

                PlayerSurface(player: player)
                    .ignoresSafeArea()

                gestureSurface(in: geometry.size)

                skipFeedbackOverlay

                bufferingOverlay

                if let errorMessage = player.errorMessage, player.status == .failed {
                    errorBanner(errorMessage)
                }

                chromeOverlay(isCompactWidth: isCompactWidth)
                    .opacity(controlsVisible ? 1 : 0)
                    .allowsHitTesting(controlsVisible)
                    .accessibilityHidden(!controlsVisible)
                    .animation(
                        AkaruMotion.resolving(AkaruMotion.zoomAnimation, reducedMotion: reduceMotion),
                        value: controlsVisible
                    )
            }
        }
        #if os(iOS)
        .statusBarHidden(!controlsVisible)
        #endif
        .onAppear {
            requestPreferredOrientationIfNeeded()
            scheduleAutoHide()
        }
        .onDisappear {
            autoHideTask?.cancel()
            skipFeedbackTask?.cancel()
        }
        .onChange(of: player.isPaused) { _, paused in
            if paused {
                autoHideTask?.cancel()
                controlsVisible = true
            } else if controlsVisible {
                scheduleAutoHide()
            }
        }
        .onChange(of: scenePhase) { _, phase in
            #if os(iOS)
            switch phase {
            case .background:
                player.enterBackground()
            case .active:
                player.enterForeground()
            default:
                break
            }
            #endif
        }
        .alert("Add External Subtitle", isPresented: $showExternalSubtitlePrompt) {
            TextField("Subtitle URL (.srt, .ass, .vtt)", text: $externalSubtitleURLText)
            TextField("Title (optional)", text: $externalSubtitleTitleText)
            Button("Cancel", role: .cancel) {
                externalSubtitleURLText = ""
                externalSubtitleTitleText = ""
            }
            Button("Add") {
                if let url = URL(string: externalSubtitleURLText.trimmingCharacters(in: .whitespacesAndNewlines)) {
                    let subtitleTitle = externalSubtitleTitleText.trimmingCharacters(in: .whitespacesAndNewlines)
                    player.addExternalSubtitle(
                        url: url,
                        title: subtitleTitle.isEmpty ? nil : subtitleTitle
                    )
                }
                externalSubtitleURLText = ""
                externalSubtitleTitleText = ""
            }
        }
    }

    private func gestureSurface(in size: CGSize) -> some View {
        HStack(spacing: 0) {
            Color.clear
                .contentShape(Rectangle())
                .onTapGesture(count: 2) {
                    performSkip(.backward)
                }
                .onTapGesture(count: 1) {
                    toggleControls()
                }

            Color.clear
                .contentShape(Rectangle())
                .onTapGesture(count: 2) {
                    player.togglePause()
                    revealControls()
                }
                .onTapGesture(count: 1) {
                    toggleControls()
                }

            Color.clear
                .contentShape(Rectangle())
                .onTapGesture(count: 2) {
                    performSkip(.forward)
                }
                .onTapGesture(count: 1) {
                    toggleControls()
                }
        }
        .frame(width: size.width, height: size.height)
        .ignoresSafeArea()
        .simultaneousGesture(
            MagnificationGesture()
                .onEnded { scale in
                    if scale > 1.15 {
                        player.setVideoFill(true)
                    } else if scale < 0.85 {
                        player.setVideoFill(false)
                    }
                }
        )
    }

    @ViewBuilder
    private var skipFeedbackOverlay: some View {
        if let skipFeedbackSide {
            HStack {
                if skipFeedbackSide == .forward {
                    Spacer()
                }

                VStack(spacing: 6) {
                    Image(systemName: skipFeedbackSide == .backward ? "gobackward.10" : "goforward.10")
                        .font(.system(size: 28, weight: .semibold))
                        .foregroundStyle(OverlayColors.light)

                    Text("\(skipFeedbackSide == .backward ? "-" : "+")\(skipFeedbackAmount)s")
                        .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightSemibold))
                        .foregroundStyle(OverlayColors.light)
                }
                .padding(.horizontal, 22)
                .padding(.vertical, 16)
                .background(OverlayColors.dark.opacity(0.65), in: RoundedRectangle(cornerRadius: AkaruTokens.radiusXl, style: .continuous))
                .padding(.horizontal, 48)

                if skipFeedbackSide == .backward {
                    Spacer()
                }
            }
            .allowsHitTesting(false)
            .transition(.opacity)
        }
    }

    @ViewBuilder
    private var bufferingOverlay: some View {
        if player.isBuffering || player.status == .loading {
            VStack(spacing: 10) {
                ProgressView()
                    .progressViewStyle(.circular)
                    .tint(OverlayColors.light)
                    .scaleEffect(1.2)

                if let percent = player.bufferingPercent, percent > 0, percent < 100 {
                    Text("Buffering \(percent)%")
                        .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium))
                        .foregroundStyle(OverlayColors.light.opacity(0.85))
                }
            }
            .padding(16)
            .background(OverlayColors.dark.opacity(0.55), in: RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))
            .allowsHitTesting(false)
        }
    }

    private func errorBanner(_ message: String) -> some View {
        VStack(spacing: 8) {
            AkaruIconView(.noticeWarning, size: 28, tint: Hues.red300)

            Text(message)
                .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightMedium))
                .foregroundStyle(OverlayColors.light)
                .multilineTextAlignment(.center)
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
        .background(OverlayColors.dark.opacity(0.78), in: RoundedRectangle(cornerRadius: AkaruTokens.radiusLg, style: .continuous))
        .padding(.horizontal, 24)
    }

    private func chromeOverlay(isCompactWidth: Bool) -> some View {
        ZStack {
            VStack(spacing: 0) {
                LinearGradient(
                    colors: [OverlayColors.dark.opacity(0.65), .clear],
                    startPoint: .top,
                    endPoint: .bottom
                )
                .frame(height: 120)

                Spacer(minLength: 0)

                LinearGradient(
                    colors: [.clear, OverlayColors.dark.opacity(0.7)],
                    startPoint: .top,
                    endPoint: .bottom
                )
                .frame(height: 160)
            }
            .ignoresSafeArea()
            .allowsHitTesting(false)

            VStack(spacing: 0) {
                topBar(isCompactWidth: isCompactWidth)

                Spacer(minLength: 0)

                centreControls(isCompactWidth: isCompactWidth)

                Spacer(minLength: 0)

                bottomBar(isCompactWidth: isCompactWidth)
            }
            .padding(.horizontal, isCompactWidth ? 16 : 24)
            .padding(.vertical, isCompactWidth ? 12 : 18)
        }
    }

    private func topBar(isCompactWidth: Bool) -> some View {
        HStack(alignment: .center, spacing: 14) {
            Button {
                player.close()
            } label: {
                AkaruIconView(.arrowLeft, size: isCompactWidth ? 20 : 22, tint: OverlayColors.light)
                    .frame(width: 44, height: 44)
                    .background(OverlayColors.dark.opacity(0.45), in: Circle())
                    .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Close player")

            VStack(alignment: .leading, spacing: 2) {
                if !player.title.isEmpty && !player.episodeTitle.isEmpty {
                    Text(player.title)
                        .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightMedium))
                        .foregroundStyle(OverlayColors.light.opacity(0.6))
                        .lineLimit(1)
                }

                Text(primaryHeadline)
                    .font(AkaruTypography.font(size: isCompactWidth ? AkaruTypography.textLg : AkaruTypography.textXl, weight: AkaruTypography.weightBold))
                    .foregroundStyle(OverlayColors.light)
                    .lineLimit(1)
            }

            Spacer(minLength: 12)

            Button {
                player.toggleVideoFill()
                scheduleAutoHide()
            } label: {
                AkaruIconView(
                    player.isVideoFill ? .minimize : .maximize,
                    size: 18,
                    tint: OverlayColors.light.opacity(0.9)
                )
                .frame(width: 44, height: 44)
                .background(OverlayColors.dark.opacity(0.45), in: Circle())
                .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(player.isVideoFill ? "Fit to screen" : "Fill screen")
        }
    }

    private func centreControls(isCompactWidth: Bool) -> some View {
        HStack(spacing: isCompactWidth ? 28 : 44) {
            Button {
                performSkip(.backward)
                scheduleAutoHide()
            } label: {
                Image(systemName: "gobackward.10")
                    .font(.system(size: isCompactWidth ? 24 : 28, weight: .semibold))
                    .foregroundStyle(OverlayColors.light)
                    .frame(width: 56, height: 56)
                    .background(OverlayColors.dark.opacity(0.45), in: Circle())
                    .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Skip back 10 seconds")

            Button {
                player.togglePause()
                scheduleAutoHide()
            } label: {
                AkaruIconView(
                    player.isPaused ? .play : .pause,
                    size: isCompactWidth ? 30 : 34,
                    tint: OverlayColors.light
                )
                .frame(width: isCompactWidth ? 68 : 76, height: isCompactWidth ? 68 : 76)
                .background(OverlayColors.dark.opacity(0.55), in: Circle())
                .overlay(
                    Circle()
                        .strokeBorder(OverlayColors.light.opacity(0.22), lineWidth: 1)
                )
                .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(player.isPaused ? "Play" : "Pause")

            Button {
                performSkip(.forward)
                scheduleAutoHide()
            } label: {
                Image(systemName: "goforward.10")
                    .font(.system(size: isCompactWidth ? 24 : 28, weight: .semibold))
                    .foregroundStyle(OverlayColors.light)
                    .frame(width: 56, height: 56)
                    .background(OverlayColors.dark.opacity(0.45), in: Circle())
                    .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Skip forward 10 seconds")
        }
    }

    private func bottomBar(isCompactWidth: Bool) -> some View {
        VStack(spacing: 8) {
            if let marker = activeMarker {
                HStack {
                    Spacer()
                    Button {
                        player.seek(to: marker.endTime)
                        scheduleAutoHide()
                    } label: {
                        Text("Skip \(marker.title)")
                            .font(AkaruTypography.font(size: AkaruTypography.textSm, weight: AkaruTypography.weightSemibold))
                            .foregroundStyle(OverlayColors.dark)
                            .padding(.horizontal, 14)
                            .frame(height: 36)
                            .background(OverlayColors.light.opacity(0.92), in: RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous))
                    }
                    .buttonStyle(.plain)
                }
                .padding(.bottom, 4)
            }

            PlayerSeekBar(
                progress: isScrubbing ? scrubFraction : player.progressFraction,
                buffered: player.bufferedFraction,
                duration: player.duration,
                segments: player.seekSegments,
                accentColor: theme.mediaAccent,
                isScrubbing: $isScrubbing,
                scrubFraction: $scrubFraction,
                onSeek: { fraction in
                    player.seek(toFraction: fraction)
                    scheduleAutoHide()
                },
                onScrubStart: {
                    autoHideTask?.cancel()
                }
            )

            HStack(spacing: isCompactWidth ? 10 : 14) {
                Text(MPVUtilities.formatTimestamp(displayedPosition))
                    .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium).monospacedDigit())
                    .foregroundStyle(OverlayColors.light)

                Text(MPVUtilities.formatRemaining(displayedPosition, duration: player.duration))
                    .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium).monospacedDigit())
                    .foregroundStyle(OverlayColors.light.opacity(0.7))

                Spacer(minLength: 8)

                Button {
                    player.toggleMute()
                    scheduleAutoHide()
                } label: {
                    AkaruIconView(
                        player.isMuted || player.volume <= 0 ? .volumeOff : .volume,
                        size: 20,
                        tint: OverlayColors.light
                    )
                    .frame(width: 40, height: 40)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(player.isMuted ? "Unmute" : "Mute")

                audioPickerMenu(compact: isCompactWidth)

                subtitlePickerMenu(compact: isCompactWidth)

                speedPickerMenu
            }
            .frame(minHeight: 44)
        }
    }

    private func audioPickerMenu(compact: Bool) -> some View {
        Menu {
            Button {
                player.selectAudioTrack(id: nil)
            } label: {
                if player.selectedAudioTrackID == nil {
                    Label("Off", systemImage: AkaruIcon.check.systemSymbolName)
                } else {
                    Text("Off")
                }
            }

            ForEach(player.audioTracks) { track in
                Button {
                    player.selectAudioTrack(id: track.id)
                } label: {
                    if track.id == player.selectedAudioTrackID {
                        Label(track.displayName, systemImage: AkaruIcon.check.systemSymbolName)
                    } else {
                        Text(track.displayName)
                    }
                }
            }
        } label: {
            HStack(spacing: 6) {
                AkaruIconView(.audioLines, size: 18, tint: OverlayColors.light)
                if !compact {
                    Text(selectedAudioLabel)
                        .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium))
                        .foregroundStyle(OverlayColors.light)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, compact ? 10 : 12)
            .frame(height: 36)
            .background(OverlayColors.light.opacity(0.12), in: Capsule())
        }
        .accessibilityLabel("Audio track")
    }

    private func subtitlePickerMenu(compact: Bool) -> some View {
        Menu {
            Button {
                player.selectSubtitleTrack(id: nil)
            } label: {
                if player.selectedSubtitleTrackID == nil {
                    Label("Off", systemImage: AkaruIcon.check.systemSymbolName)
                } else {
                    Text("Off")
                }
            }

            ForEach(player.subtitleTracks) { track in
                Button {
                    player.selectSubtitleTrack(id: track.id)
                } label: {
                    if track.id == player.selectedSubtitleTrackID {
                        Label(track.displayName, systemImage: AkaruIcon.check.systemSymbolName)
                    } else {
                        Text(track.displayName)
                    }
                }
            }

            if allowsExternalSubtitleInput {
                Divider()
                Button {
                    showExternalSubtitlePrompt = true
                } label: {
                    Label("Add Subtitle URL...", systemImage: AkaruIcon.plus.systemSymbolName)
                }
            }
        } label: {
            HStack(spacing: 6) {
                AkaruIconView(.captions, size: 18, tint: OverlayColors.light)
                if !compact {
                    Text(selectedSubtitleLabel)
                        .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium))
                        .foregroundStyle(OverlayColors.light)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, compact ? 10 : 12)
            .frame(height: 36)
            .background(OverlayColors.light.opacity(0.12), in: Capsule())
        }
        .accessibilityLabel("Subtitles")
    }

    private var speedPickerMenu: some View {
        Menu {
            ForEach([0.5, 0.75, 1.0, 1.25, 1.5, 2.0], id: \.self) { rate in
                Button {
                    player.setSpeed(rate)
                } label: {
                    if abs(player.speed - rate) < 0.01 {
                        Label(formatSpeed(rate), systemImage: AkaruIcon.check.systemSymbolName)
                    } else {
                        Text(formatSpeed(rate))
                    }
                }
            }
        } label: {
            Text(formatSpeed(player.speed))
                .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightSemibold).monospacedDigit())
                .foregroundStyle(OverlayColors.light)
                .padding(.horizontal, 12)
                .frame(height: 36)
                .background(OverlayColors.light.opacity(0.12), in: Capsule())
        }
        .accessibilityLabel("Playback speed")
    }

    private var primaryHeadline: String {
        if !player.episodeTitle.isEmpty {
            return player.episodeTitle
        }

        if !player.title.isEmpty {
            return player.title
        }

        return "Now Playing"
    }

    private var displayedPosition: TimeInterval {
        if isScrubbing && player.duration > 0 {
            return player.duration * scrubFraction
        }

        return player.position
    }

    private var activeMarker: PlayerMarker? {
        let current = player.position

        return player.markers.first { marker in
            current >= marker.startTime && current < marker.endTime
        }
    }

    private var selectedAudioLabel: String {
        guard let selectedID = player.selectedAudioTrackID,
              let track = player.audioTracks.first(where: { $0.id == selectedID }) else {
            return "Audio"
        }

        return track.language?.uppercased() ?? track.title ?? "Audio"
    }

    private var selectedSubtitleLabel: String {
        guard let selectedID = player.selectedSubtitleTrackID,
              let track = player.subtitleTracks.first(where: { $0.id == selectedID }) else {
            return "Off"
        }

        return track.language?.uppercased() ?? track.title ?? "On"
    }

    private func formatSpeed(_ rate: Double) -> String {
        if abs(rate.rounded() - rate) < 0.01 {
            return "\(Int(rate.rounded()))×"
        }

        return String(format: "%.3g×", rate)
    }

    private func toggleControls() {
        if controlsVisible {
            autoHideTask?.cancel()
            controlsVisible = false
        } else {
            revealControls()
        }
    }

    private func revealControls() {
        controlsVisible = true
        scheduleAutoHide()
    }

    private func scheduleAutoHide() {
        autoHideTask?.cancel()

        guard !player.isPaused else {
            return
        }

        autoHideTask = Task { @MainActor in
            try? await Task.sleep(for: .seconds(3))
            guard !Task.isCancelled, !player.isPaused, !isScrubbing else {
                return
            }
            controlsVisible = false
        }
    }

    private func performSkip(_ side: SkipSide) {
        let delta: TimeInterval = side == .backward ? -10 : 10
        player.seek(by: delta)

        if skipFeedbackSide == side {
            skipFeedbackAmount += 10
        } else {
            skipFeedbackSide = side
            skipFeedbackAmount = 10
        }

        skipFeedbackTask?.cancel()
        skipFeedbackTask = Task { @MainActor in
            try? await Task.sleep(for: .seconds(0.85))
            guard !Task.isCancelled else {
                return
            }
            skipFeedbackSide = nil
            skipFeedbackAmount = 0
        }
    }

    private func requestPreferredOrientationIfNeeded() {
        #if os(iOS)
        guard prefersLandscape,
              let windowScene = UIApplication.shared.connectedScenes
                .compactMap({ $0 as? UIWindowScene })
                .first else {
            return
        }

        windowScene.requestGeometryUpdate(.iOS(interfaceOrientations: .landscapeRight))
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(600))
            windowScene.requestGeometryUpdate(.iOS(interfaceOrientations: .allButUpsideDown))
        }
        #endif
    }
}

@MainActor
private struct PlayerSeekBar: View {
    let progress: Double
    let buffered: Double
    let duration: TimeInterval
    let segments: [PlayerSeekSegment]
    let accentColor: Color
    @Binding var isScrubbing: Bool
    @Binding var scrubFraction: Double
    let onSeek: (Double) -> Void
    let onScrubStart: () -> Void

    private var trackHeight: CGFloat {
        isScrubbing ? 6 : 4
    }

    private var thumbSize: CGFloat {
        isScrubbing ? 18 : 14
    }

    var body: some View {
        GeometryReader { geometry in
            let width = max(1, geometry.size.width)
            let clampedProgress = min(max(progress, 0), 1)
            let thumbX = width * clampedProgress

            ZStack(alignment: .leading) {
                if segments.isEmpty {
                    segmentTrack(
                        start: 0,
                        end: 1,
                        isCue: false,
                        width: width,
                        height: trackHeight
                    )
                } else {
                    ForEach(Array(segments.enumerated()), id: \.element.id) { index, segment in
                        let gap: CGFloat = index == 0 ? 0 : 3
                        let segmentWidth = max(0, (segment.endFraction - segment.startFraction) * width - gap)
                        let segmentHeight = (isScrubbing && clampedProgress >= segment.startFraction && clampedProgress < segment.endFraction)
                            ? trackHeight + 4
                            : trackHeight

                        segmentTrack(
                            start: segment.startFraction,
                            end: segment.endFraction,
                            isCue: segment.isCue,
                            width: segmentWidth,
                            height: segmentHeight
                        )
                        .offset(x: segment.startFraction * width + gap)
                    }
                }

                Circle()
                    .fill(accentColor)
                    .frame(width: thumbSize, height: thumbSize)
                    .shadow(color: OverlayColors.dark.opacity(0.5), radius: 4, y: 1)
                    .offset(x: min(max(0, thumbX - thumbSize / 2), width - thumbSize))

                if isScrubbing && duration > 0 {
                    scrubPreviewPill(width: width, thumbX: thumbX)
                }
            }
            .frame(height: 28)
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { value in
                        if !isScrubbing {
                            isScrubbing = true
                            onScrubStart()
                        }
                        scrubFraction = min(max(value.location.x / width, 0), 1)
                    }
                    .onEnded { value in
                        let target = min(max(value.location.x / width, 0), 1)
                        scrubFraction = target
                        isScrubbing = false
                        onSeek(target)
                    }
            )
        }
        .frame(height: 28)
    }

    private func segmentTrack(
        start: Double,
        end: Double,
        isCue: Bool,
        width: CGFloat,
        height: CGFloat
    ) -> some View {
        let span = max(0.0001, end - start)
        let bufferedFill = min(max((buffered - start) / span, 0), 1)
        let playedFill = min(max((progress - start) / span, 0), 1)
        let cueColor = Color(.sRGB, red: 233 / 255, green: 184 / 255, blue: 107 / 255, opacity: 0.8)

        return ZStack(alignment: .leading) {
            Capsule()
                .fill(isCue ? cueColor : OverlayColors.light.opacity(0.22))

            Capsule()
                .fill(OverlayColors.light.opacity(0.24))
                .frame(width: width * bufferedFill)

            Capsule()
                .fill(accentColor)
                .frame(width: width * playedFill)
        }
        .frame(width: width, height: height)
        .clipShape(Capsule())
    }

    private func scrubPreviewPill(width: CGFloat, thumbX: CGFloat) -> some View {
        let previewTime = MPVUtilities.formatTimestamp(duration * scrubFraction)
        let chapterTitle = segments.first { segment in
            scrubFraction >= segment.startFraction && scrubFraction <= segment.endFraction
        }?.title ?? ""
        let clampedOffset = min(max(44, thumbX), max(44, width - 44))

        return VStack(spacing: 2) {
            if !chapterTitle.isEmpty {
                Text(chapterTitle)
                    .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightSemibold))
                    .foregroundStyle(OverlayColors.light)
                    .lineLimit(1)
            }

            Text(previewTime)
                .font(AkaruTypography.font(size: AkaruTypography.textXs, weight: AkaruTypography.weightMedium).monospacedDigit())
                .foregroundStyle(OverlayColors.light.opacity(chapterTitle.isEmpty ? 1 : 0.8))
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(OverlayColors.dark.opacity(0.8), in: RoundedRectangle(cornerRadius: AkaruTokens.radius, style: .continuous))
        .position(x: clampedOffset, y: -22)
        .allowsHitTesting(false)
    }
}
