import AkaruKit
import AkaruPlayer
import SwiftUI

enum PlaybackFailure: Error {
    case missingPart
}

@MainActor
final class Playback: Identifiable {
    let id = UUID()
    private(set) lazy var player = MPVPlayer()
    private let session: PlaybackSession?
    private let source: PlaybackSource?
    private let requests: [PlayerLoadRequest]
    private var part: Int
    private var changingPart = false
    private var started = false
    private var ended = false
    private var pending: Task<Void, Never>?
    private weak var owner: Session?

    init(owner: Session, title: String, session: PlaybackSession?) throws {
        let source = session?.source()

        self.owner = owner
        self.session = session
        self.source = source
        part = Int(source?.initialPart ?? 0)

        if let source {
            requests = try source.parts.enumerated().map { index, part in
                guard let url = URL(string: part.url) else { throw PlaybackFailure.missingPart }

                let headers = Dictionary(part.headers.map { ($0.name, $0.value) }, uniquingKeysWith: { _, last in last })
                let start = index == source.initialPart ? Double(source.startInPart) / 1000 : 0
                let markers = source.cues.compactMap { cue -> PlayerMarker? in
                    guard cue.start >= part.timelineOffset, cue.end > cue.start else { return nil }

                    let kind = PlayerMarker.Kind(rawValue: cue.kind.lowercased()) ?? .other

                    return PlayerMarker(title: cue.kind.capitalized,
                        startTime: Double(cue.start - part.timelineOffset) / 1000,
                        endTime: Double(cue.end - part.timelineOffset) / 1000, kind: kind)
                }
                let subtitles = source.subtitles.compactMap { track -> PlayerExternalSubtitle? in
                    guard let path = track.url, let subtitle = URL(string: path),
                          subtitle.host == url.host, subtitle.scheme == url.scheme, subtitle.port == url.port,
                          track.headers.allSatisfy({ headers[$0.name] == $0.value }) else { return nil }

                    return PlayerExternalSubtitle(url: subtitle, language: track.language)
                }

                return PlayerLoadRequest(url: url, title: source.title, httpHeaders: headers, startPosition: start,
                    externalSubtitles: subtitles, markers: markers)
            }
        } else {
            guard let url = Bundle.main.url(forResource: "Orbit of Ash - 01 [360p H264]", withExtension: "mp4") else {
                throw PlaybackFailure.missingPart
            }

            requests = [PlayerLoadRequest(url: url, title: title, subtitle: "Demo clip")]
        }

        guard requests.indices.contains(part) else { throw PlaybackFailure.missingPart }
    }

    func start() {
        player.onProgress = { [weak self] event in self?.receive(event) }
        player.onClose = { [weak self] in self?.owner?.playback = nil }
        if let settings = owner?.settings?.player {
            player.setSpeed(Double(settings.speedPercent) / 100)
            player.setVolume(Double(settings.volume))
            player.configureTracks(audioLanguage: settings.audioLanguage, subtitleLanguage: settings.subtitleLanguage,
                subtitles: settings.subtitlesEnabled, scale: Double(settings.subtitleScalePercent) / 100)
        }

        player.load(requests[part])
    }

    func ready() {
        changingPart = false
        guard !started else { return }

        started = true
        send(.started, position: player.position, duration: player.duration)
    }

    private func receive(_ event: PlayerProgressEvent) {
        guard !ended else { return }

        let kind: PlaybackEvent

        switch event.reason {
        case .periodic, .pause: kind = event.isPaused ? .paused : .playing
        case .seek: kind = .seeked
        case .close: kind = .stopped
        case .end:
            if requests.indices.contains(part + 1) {
                guard !changingPart else { return }

                changingPart = true
                Task { [weak self] in
                    guard let self, !ended else { return }

                    part += 1
                    player.load(requests[part])
                    player.play()
                }
                return
            }
            kind = .completed
        }

        if kind == .completed || kind == .stopped { ended = true }
        if started || ended { send(kind, position: event.position, duration: event.duration) }
    }

    private func send(_ event: PlaybackEvent, position: Double, duration: Double) {
        guard let session, let source else { return }

        let offset = source.parts[part].timelineOffset
        let total = source.parts.last.flatMap { last in last.duration.map { last.timelineOffset + $0 } }
        let length = total ?? (duration > 0 && requests.count == 1 ? UInt64(duration * 1000) : nil)
        let progress = PlaybackProgress(position: offset + UInt64(max(0, position) * 1000), duration: length,
            audioStream: source.audioStream, subtitleStream: source.subtitleStream)
        let previous = pending

        pending = Task { [weak owner] in
            await previous?.value

            do {
                try await session.report(event: event, progress: progress)
            } catch {
                owner?.failure = "Couldn’t sync playback progress."
            }

            if event == .stopped || event == .completed { owner?.revision += 1 }
        }
    }
}

extension Session {
    func play(key: TitleKey, title: String) async {
        guard playback == nil, !preparing else { return }

        let active = profile?.id

        preparing = true
        defer { preparing = false }

        do {
            let options = PlayOptions(version: nil, maxBitrate: nil, start: nil, audioStream: nil, subtitleStream: nil, burnSubtitles: false)
            let session = demo ? nil : try await core.preparePlayback(key: key, options: options)

            guard profile?.id == active else { return }
            playback = try Playback(owner: self, title: title, session: session)
        } catch {
            failure = "Couldn’t prepare this item for playback."
        }
    }
}

struct Cinema: View {
    let playback: Playback

    var body: some View {
        PlayerView(player: playback.player, allowsExternalSubtitleInput: false)
            .onAppear { playback.start() }
            .onChange(of: playback.player.status) { _, value in
                if value == .ready { playback.ready() }
            }
            .onDisappear {
                if playback.player.status != .closed { playback.player.close() }
            }
    }
}
