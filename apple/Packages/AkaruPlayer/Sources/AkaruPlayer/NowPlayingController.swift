import Foundation
import MediaPlayer

#if os(iOS)
import AVFoundation
#endif

@MainActor
final class NowPlayingController {
    var onPlay: (() -> Void)?
    var onPause: (() -> Void)?
    var onTogglePlayPause: (() -> Void)?
    var onSkipForward: ((TimeInterval) -> Void)?
    var onSkipBackward: ((TimeInterval) -> Void)?
    var onSeek: ((TimeInterval) -> Void)?
    var onChangeRate: ((Double) -> Void)?

    private var commandTargets: [(MPRemoteCommand, Any)] = []
    private var notificationObservers: [NSObjectProtocol] = []
    private var isConfigured = false

    func activate() {
        configureAudioSessionIfNeeded()
        configureRemoteCommandsIfNeeded()
        configureAudioNotificationsIfNeeded()
    }

    func update(
        title: String,
        subtitle: String?,
        duration: TimeInterval,
        position: TimeInterval,
        rate: Double,
        isPaused: Bool
    ) {
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: subtitle?.isEmpty == false ? (subtitle ?? title) : title,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: max(0, position),
            MPNowPlayingInfoPropertyPlaybackRate: isPaused ? 0.0 : rate,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: 1.0,
        ]

        if let subtitle, !subtitle.isEmpty, !title.isEmpty {
            info[MPMediaItemPropertyAlbumTitle] = title
        }

        if duration > 0 {
            info[MPMediaItemPropertyPlaybackDuration] = duration
        }

        MPNowPlayingInfoCenter.default().nowPlayingInfo = info

        #if os(macOS)
        MPNowPlayingInfoCenter.default().playbackState = isPaused ? .paused : .playing
        #endif
    }

    func teardown() {
        let center = MPRemoteCommandCenter.shared()

        for (command, target) in commandTargets {
            command.removeTarget(target)
        }
        commandTargets.removeAll()

        for observer in notificationObservers {
            NotificationCenter.default.removeObserver(observer)
        }
        notificationObservers.removeAll()

        center.playCommand.isEnabled = false
        center.pauseCommand.isEnabled = false
        center.togglePlayPauseCommand.isEnabled = false
        center.skipForwardCommand.isEnabled = false
        center.skipBackwardCommand.isEnabled = false
        center.changePlaybackPositionCommand.isEnabled = false
        center.changePlaybackRateCommand.isEnabled = false

        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        isConfigured = false

        #if os(iOS)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }

    private func configureAudioSessionIfNeeded() {
        #if os(iOS)
        let session = AVAudioSession.sharedInstance()

        do {
            try session.setCategory(.playback, mode: .moviePlayback, options: [])
            try session.setActive(true)
        } catch {
        }
        #endif
    }

    private func configureRemoteCommandsIfNeeded() {
        guard !isConfigured else {
            return
        }

        isConfigured = true
        let center = MPRemoteCommandCenter.shared()

        center.playCommand.isEnabled = true
        let playToken = center.playCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.onPlay?()
            }
            return .success
        }
        commandTargets.append((center.playCommand, playToken))

        center.pauseCommand.isEnabled = true
        let pauseToken = center.pauseCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.onPause?()
            }
            return .success
        }
        commandTargets.append((center.pauseCommand, pauseToken))

        center.togglePlayPauseCommand.isEnabled = true
        let toggleToken = center.togglePlayPauseCommand.addTarget { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.onTogglePlayPause?()
            }
            return .success
        }
        commandTargets.append((center.togglePlayPauseCommand, toggleToken))

        center.skipForwardCommand.isEnabled = true
        center.skipForwardCommand.preferredIntervals = [10]
        let forwardToken = center.skipForwardCommand.addTarget { [weak self] event in
            let interval = (event as? MPSkipIntervalCommandEvent)?.interval ?? 10
            Task { @MainActor [weak self] in
                self?.onSkipForward?(interval)
            }
            return .success
        }
        commandTargets.append((center.skipForwardCommand, forwardToken))

        center.skipBackwardCommand.isEnabled = true
        center.skipBackwardCommand.preferredIntervals = [10]
        let backwardToken = center.skipBackwardCommand.addTarget { [weak self] event in
            let interval = (event as? MPSkipIntervalCommandEvent)?.interval ?? 10
            Task { @MainActor [weak self] in
                self?.onSkipBackward?(interval)
            }
            return .success
        }
        commandTargets.append((center.skipBackwardCommand, backwardToken))

        center.changePlaybackPositionCommand.isEnabled = true
        let positionToken = center.changePlaybackPositionCommand.addTarget { [weak self] event in
            guard let positionEvent = event as? MPChangePlaybackPositionCommandEvent else {
                return .commandFailed
            }
            let targetTime = positionEvent.positionTime
            Task { @MainActor [weak self] in
                self?.onSeek?(targetTime)
            }
            return .success
        }
        commandTargets.append((center.changePlaybackPositionCommand, positionToken))

        center.changePlaybackRateCommand.isEnabled = true
        center.changePlaybackRateCommand.supportedPlaybackRates = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0]
        let rateToken = center.changePlaybackRateCommand.addTarget { [weak self] event in
            guard let rateEvent = event as? MPChangePlaybackRateCommandEvent else {
                return .commandFailed
            }
            let rate = Double(rateEvent.playbackRate)
            Task { @MainActor [weak self] in
                self?.onChangeRate?(rate)
            }
            return .success
        }
        commandTargets.append((center.changePlaybackRateCommand, rateToken))
    }

    private func configureAudioNotificationsIfNeeded() {
        #if os(iOS)
        guard notificationObservers.isEmpty else {
            return
        }

        let interruptionObserver = NotificationCenter.default.addObserver(
            forName: AVAudioSession.interruptionNotification,
            object: AVAudioSession.sharedInstance(),
            queue: .main
        ) { [weak self] notification in
            let rawType = notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
            let rawOptions = notification.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt

            Task { @MainActor [weak self] in
                guard let self, let rawType, let type = AVAudioSession.InterruptionType(rawValue: rawType) else {
                    return
                }
                switch type {
                case .began:
                    self.onPause?()
                case .ended:
                    if let rawOptions,
                       AVAudioSession.InterruptionOptions(rawValue: rawOptions).contains(.shouldResume) {
                        self.onPlay?()
                    }
                @unknown default:
                    break
                }
            }
        }
        notificationObservers.append(interruptionObserver)

        let routeObserver = NotificationCenter.default.addObserver(
            forName: AVAudioSession.routeChangeNotification,
            object: AVAudioSession.sharedInstance(),
            queue: .main
        ) { [weak self] notification in
            let rawReason = notification.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt

            Task { @MainActor [weak self] in
                guard let self, let rawReason,
                      let reason = AVAudioSession.RouteChangeReason(rawValue: rawReason),
                      reason == .oldDeviceUnavailable else {
                    return
                }
                self.onPause?()
            }
        }
        notificationObservers.append(routeObserver)
        #endif
    }
}
