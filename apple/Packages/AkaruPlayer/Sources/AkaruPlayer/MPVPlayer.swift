import Foundation
import Libmpv
import Observation
import QuartzCore

private enum ObservedPropertyID: UInt64, CaseIterable {
    case pause = 1
    case timePos = 2
    case duration = 3
    case demuxerCacheTime = 4
    case pausedForCache = 5
    case cacheBufferingState = 6
    case seeking = 7
    case eofReached = 8
    case volume = 9
    case mute = 10
    case speed = 11
    case trackList = 12
    case chapterList = 13
    case videoParamsSigPeak = 14
    case seekable = 15
    case mediaTitle = 16

    var mpvName: String {
        switch self {
        case .pause: return "pause"
        case .timePos: return "time-pos"
        case .duration: return "duration"
        case .demuxerCacheTime: return "demuxer-cache-time"
        case .pausedForCache: return "paused-for-cache"
        case .cacheBufferingState: return "cache-buffering-state"
        case .seeking: return "seeking"
        case .eofReached: return "eof-reached"
        case .volume: return "volume"
        case .mute: return "mute"
        case .speed: return "speed"
        case .trackList: return "track-list"
        case .chapterList: return "chapter-list"
        case .videoParamsSigPeak: return "video-params/sig-peak"
        case .seekable: return "seekable"
        case .mediaTitle: return "media-title"
        }
    }

    var mpvFormat: mpv_format {
        switch self {
        case .pause, .pausedForCache, .seeking, .eofReached, .mute, .seekable:
            return MPV_FORMAT_FLAG
        case .timePos, .duration, .demuxerCacheTime, .volume, .speed, .videoParamsSigPeak:
            return MPV_FORMAT_DOUBLE
        case .cacheBufferingState:
            return MPV_FORMAT_INT64
        case .trackList, .chapterList:
            return MPV_FORMAT_NODE
        case .mediaTitle:
            return MPV_FORMAT_STRING
        }
    }
}

private enum CoreEvent: Sendable {
    case fileLoaded
    case endFile(reason: Int32, error: Int32)
    case shutdown
    case pause(Bool)
    case timePos(TimeInterval)
    case duration(TimeInterval)
    case demuxerCacheTime(TimeInterval)
    case pausedForCache(Bool)
    case cacheBufferingState(Int?)
    case seeking(Bool)
    case eofReached(Bool)
    case volume(Double)
    case mute(Bool)
    case speed(Double)
    case trackList([PlayerTrack])
    case chapterList([PlayerChapter])
    case videoPeakNits(Double)
    case seekable(Bool)
    case mediaTitle(String)
}

private final class MPVCore: @unchecked Sendable {
    private let lock = NSLock()
    private var handle: OpaquePointer?
    private var thread: Thread?
    private var isShuttingDown = false
    private let stoppedSemaphore = DispatchSemaphore(value: 0)
    private let onBatch: @Sendable ([CoreEvent]) -> Void

    init(metalLayer: AkaruMetalLayer, onBatch: @escaping @Sendable ([CoreEvent]) -> Void) throws {
        self.onBatch = onBatch

        setlocale(LC_NUMERIC, "C")

        guard let mpv = mpv_create() else {
            throw PlayerError.createFailed
        }

        do {
            try Self.configureOptions(mpv, metalLayer: metalLayer)

            let initStatus = mpv_initialize(mpv)
            if initStatus < 0 {
                throw PlayerError.initializeFailed(code: initStatus)
            }

            for property in ObservedPropertyID.allCases {
                let status = mpv_observe_property(mpv, property.rawValue, property.mpvName, property.mpvFormat)
                if status < 0 {
                    throw PlayerError.propertyFailed(name: property.mpvName, code: status)
                }
            }
        } catch {
            mpv_terminate_destroy(mpv)
            throw error
        }

        self.handle = mpv

        let worker = Thread { [weak self] in
            self?.runEventLoop()
        }
        worker.name = "akaru-mpv-events"
        worker.qualityOfService = .userInitiated
        self.thread = worker
        worker.start()
    }

    deinit {
        shutdown()
    }

    func command(_ args: [String]) {
        lock.lock()
        let mpv = isShuttingDown ? nil : handle
        lock.unlock()

        guard let mpv else {
            return
        }

        var cArgs: [UnsafeMutablePointer<CChar>?] = args.map { strdup($0) }
        cArgs.append(nil)

        defer {
            for pointer in cArgs {
                if let pointer {
                    free(pointer)
                }
            }
        }

        let constArgs = cArgs.map { UnsafePointer($0) }
        _ = constArgs.withUnsafeBufferPointer { buffer in
            mpv_command_async(mpv, 0, UnsafeMutablePointer(mutating: buffer.baseAddress))
        }
    }

    func setFlag(_ name: String, value: Bool) {
        lock.lock()
        let mpv = isShuttingDown ? nil : handle
        lock.unlock()

        guard let mpv else {
            return
        }

        var flag: Int32 = value ? 1 : 0
        _ = withUnsafeMutablePointer(to: &flag) { pointer in
            mpv_set_property_async(mpv, 0, name, MPV_FORMAT_FLAG, pointer)
        }
    }

    func setDouble(_ name: String, value: Double) {
        lock.lock()
        let mpv = isShuttingDown ? nil : handle
        lock.unlock()

        guard let mpv else {
            return
        }

        var number = value
        _ = withUnsafeMutablePointer(to: &number) { pointer in
            mpv_set_property_async(mpv, 0, name, MPV_FORMAT_DOUBLE, pointer)
        }
    }

    func setInt64(_ name: String, value: Int64) {
        lock.lock()
        let mpv = isShuttingDown ? nil : handle
        lock.unlock()

        guard let mpv else {
            return
        }

        var number = value
        _ = withUnsafeMutablePointer(to: &number) { pointer in
            mpv_set_property_async(mpv, 0, name, MPV_FORMAT_INT64, pointer)
        }
    }

    func setString(_ name: String, value: String) {
        lock.lock()
        let mpv = isShuttingDown ? nil : handle
        lock.unlock()

        guard let mpv else {
            return
        }

        _ = value.withCString { cString in
            var mutablePointer: UnsafeMutablePointer<CChar>? = UnsafeMutablePointer(mutating: cString)
            return withUnsafeMutablePointer(to: &mutablePointer) { pointer in
                mpv_set_property_async(mpv, 0, name, MPV_FORMAT_STRING, pointer)
            }
        }
    }

    func setOptionString(_ name: String, value: String) {
        lock.lock()
        let mpv = isShuttingDown ? nil : handle
        lock.unlock()

        guard let mpv else {
            return
        }

        _ = mpv_set_option_string(mpv, name, value)
    }

    func shutdown() {
        lock.lock()
        if isShuttingDown {
            lock.unlock()
            return
        }
        isShuttingDown = true
        let mpv = handle
        let hasThread = thread != nil
        lock.unlock()

        guard let mpv else {
            return
        }

        mpv_wakeup(mpv)

        if hasThread && Thread.current != thread {
            stoppedSemaphore.wait()
        }

        lock.lock()
        let destroyTarget = handle
        handle = nil
        thread = nil
        lock.unlock()

        if let destroyTarget {
            mpv_terminate_destroy(destroyTarget)
        }
    }

    private func runEventLoop() {
        defer {
            stoppedSemaphore.signal()
        }

        lock.lock()
        let mpv = handle
        lock.unlock()

        guard let mpv else {
            return
        }

        while true {
            lock.lock()
            let shuttingDown = isShuttingDown
            lock.unlock()

            if shuttingDown {
                break
            }

            let first = mpv_wait_event(mpv, -1)
            var batch: [CoreEvent] = []
            var sawShutdown = false

            if let firstEvent = first?.pointee {
                if firstEvent.event_id == MPV_EVENT_SHUTDOWN {
                    sawShutdown = true
                }
                if let converted = convertEvent(firstEvent) {
                    batch.append(converted)
                }
            }

            while true {
                lock.lock()
                let stop = isShuttingDown
                lock.unlock()

                if stop {
                    break
                }

                guard let next = mpv_wait_event(mpv, 0)?.pointee else {
                    break
                }

                if next.event_id == MPV_EVENT_NONE {
                    break
                }

                if next.event_id == MPV_EVENT_SHUTDOWN {
                    sawShutdown = true
                }

                if let converted = convertEvent(next) {
                    batch.append(converted)
                }
            }

            if !batch.isEmpty {
                onBatch(batch)
            }

            if sawShutdown {
                break
            }
        }
    }

    private func convertEvent(_ event: mpv_event) -> CoreEvent? {
        switch event.event_id {
        case MPV_EVENT_FILE_LOADED:
            return .fileLoaded
        case MPV_EVENT_END_FILE:
            guard let endData = event.data?.assumingMemoryBound(to: mpv_event_end_file.self).pointee else {
                return nil
            }
            return .endFile(reason: Int32(endData.reason.rawValue), error: endData.error)
        case MPV_EVENT_SHUTDOWN:
            return .shutdown
        case MPV_EVENT_PROPERTY_CHANGE:
            guard let property = event.data?.assumingMemoryBound(to: mpv_event_property.self).pointee,
                  let id = ObservedPropertyID(rawValue: event.reply_userdata) else {
                return nil
            }
            return convertProperty(id: id, property: property)
        default:
            return nil
        }
    }

    private func convertProperty(id: ObservedPropertyID, property: mpv_event_property) -> CoreEvent? {
        switch id {
        case .pause:
            guard property.format == MPV_FORMAT_FLAG,
                  let value = property.data?.assumingMemoryBound(to: Int32.self).pointee else {
                return nil
            }
            return .pause(value != 0)
        case .timePos:
            guard property.format == MPV_FORMAT_DOUBLE,
                  let value = property.data?.assumingMemoryBound(to: Double.self).pointee,
                  value.isFinite else {
                return nil
            }
            return .timePos(max(0, value))
        case .duration:
            guard property.format == MPV_FORMAT_DOUBLE,
                  let value = property.data?.assumingMemoryBound(to: Double.self).pointee,
                  value.isFinite else {
                return nil
            }
            return .duration(max(0, value))
        case .demuxerCacheTime:
            guard property.format == MPV_FORMAT_DOUBLE,
                  let value = property.data?.assumingMemoryBound(to: Double.self).pointee,
                  value.isFinite else {
                return nil
            }
            return .demuxerCacheTime(max(0, value))
        case .pausedForCache:
            guard property.format == MPV_FORMAT_FLAG,
                  let value = property.data?.assumingMemoryBound(to: Int32.self).pointee else {
                return nil
            }
            return .pausedForCache(value != 0)
        case .cacheBufferingState:
            guard property.format == MPV_FORMAT_INT64,
                  let value = property.data?.assumingMemoryBound(to: Int64.self).pointee else {
                return .cacheBufferingState(nil)
            }
            return .cacheBufferingState(Int(min(max(value, 0), 100)))
        case .seeking:
            guard property.format == MPV_FORMAT_FLAG,
                  let value = property.data?.assumingMemoryBound(to: Int32.self).pointee else {
                return nil
            }
            return .seeking(value != 0)
        case .eofReached:
            guard property.format == MPV_FORMAT_FLAG,
                  let value = property.data?.assumingMemoryBound(to: Int32.self).pointee else {
                return nil
            }
            return .eofReached(value != 0)
        case .volume:
            guard property.format == MPV_FORMAT_DOUBLE,
                  let value = property.data?.assumingMemoryBound(to: Double.self).pointee,
                  value.isFinite else {
                return nil
            }
            return .volume(min(max(value, 0), 100))
        case .mute:
            guard property.format == MPV_FORMAT_FLAG,
                  let value = property.data?.assumingMemoryBound(to: Int32.self).pointee else {
                return nil
            }
            return .mute(value != 0)
        case .speed:
            guard property.format == MPV_FORMAT_DOUBLE,
                  let value = property.data?.assumingMemoryBound(to: Double.self).pointee,
                  value.isFinite else {
                return nil
            }
            return .speed(value)
        case .trackList:
            guard property.format == MPV_FORMAT_NODE,
                  let node = property.data?.assumingMemoryBound(to: mpv_node.self).pointee else {
                return .trackList([])
            }
            return .trackList(MPVUtilities.parseTrackList(node))
        case .chapterList:
            guard property.format == MPV_FORMAT_NODE,
                  let node = property.data?.assumingMemoryBound(to: mpv_node.self).pointee else {
                return .chapterList([])
            }
            return .chapterList(MPVUtilities.parseChapters(node))
        case .videoParamsSigPeak:
            guard property.format == MPV_FORMAT_DOUBLE,
                  let value = property.data?.assumingMemoryBound(to: Double.self).pointee,
                  value.isFinite else {
                return nil
            }
            return .videoPeakNits(value)
        case .seekable:
            guard property.format == MPV_FORMAT_FLAG,
                  let value = property.data?.assumingMemoryBound(to: Int32.self).pointee else {
                return nil
            }
            return .seekable(value != 0)
        case .mediaTitle:
            guard property.format == MPV_FORMAT_STRING,
                  let cPointer = property.data?.assumingMemoryBound(to: UnsafePointer<CChar>?.self).pointee else {
                return nil
            }
            return .mediaTitle(String(cString: cPointer))
        }
    }

    private static func configureOptions(_ mpv: OpaquePointer, metalLayer: AkaruMetalLayer) throws {
        var wid = Int64(bitPattern: UInt64(UInt(bitPattern: Unmanaged.passUnretained(metalLayer).toOpaque())))
        let widStatus = withUnsafeMutablePointer(to: &wid) { pointer in
            mpv_set_option(mpv, "wid", MPV_FORMAT_INT64, pointer)
        }

        if widStatus < 0 {
            throw PlayerError.optionRejected(name: "wid", code: widStatus)
        }

        let requiredOptions: [(String, String)] = [
            ("vo", "gpu-next"),
            ("gpu-api", "vulkan"),
            ("gpu-context", "moltenvk"),
            ("hwdec", "auto-safe"),
            ("video-rotate", "no"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            ("hr-seek", "yes"),
            ("volume-max", "100"),
            ("subs-match-os-language", "yes"),
            ("subs-fallback", "yes"),
            ("demuxer-max-bytes", "157286400"),
            ("demuxer-max-back-bytes", "52428800"),
            ("demuxer-readahead-secs", "60"),
        ]

        for (name, value) in requiredOptions {
            let status = mpv_set_option_string(mpv, name, value)
            if status < 0 {
                throw PlayerError.optionRejected(name: name, code: status)
            }
        }

        let optionalOptions: [(String, String)] = [
            ("ytdl", "no"),
            ("config", "no"),
            ("load-scripts", "no"),
            ("terminal", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("osc", "no"),
            ("audio-fallback-to-null", "yes"),
        ]

        for (name, value) in optionalOptions {
            _ = mpv_set_option_string(mpv, name, value)
        }
    }
}

@MainActor
@Observable
public final class MPVPlayer {
    public private(set) var status: PlayerStatus = .idle
    public private(set) var title: String = ""
    public private(set) var episodeTitle: String = ""
    public private(set) var position: TimeInterval = 0
    public private(set) var duration: TimeInterval = 0
    public private(set) var bufferedUntil: TimeInterval = 0
    public private(set) var isPaused: Bool = false
    public private(set) var isBuffering: Bool = false
    public private(set) var bufferingPercent: Int?
    public private(set) var isSeeking: Bool = false
    public private(set) var isSeekable: Bool = true
    public private(set) var hasEnded: Bool = false
    public private(set) var volume: Double = 100
    public private(set) var isMuted: Bool = false
    public private(set) var speed: Double = 1.0
    public private(set) var audioTracks: [PlayerTrack] = []
    public private(set) var subtitleTracks: [PlayerTrack] = []
    public private(set) var selectedAudioTrackID: Int?
    public private(set) var selectedSubtitleTrackID: Int?
    public private(set) var chapters: [PlayerChapter] = []
    public private(set) var markers: [PlayerMarker] = []
    public private(set) var seekSegments: [PlayerSeekSegment] = []
    public private(set) var isVideoFill: Bool = false
    public private(set) var errorMessage: String?

    public var progressReportInterval: TimeInterval = 10
    public var onProgress: (@MainActor (PlayerProgressEvent) -> Void)?
    public var onClose: (@MainActor () -> Void)?

    let metalLayer = AkaruMetalLayer()

    private var core: MPVCore?
    private let nowPlaying = NowPlayingController()
    private var pendingExternalSubtitles: [PlayerExternalSubtitle] = []
    private var lastPeriodicReportDate: Date?
    private var periodicTask: Task<Void, Never>?
    private var hasReportedEnd = false
    private var isTornDown = false

    public init() {
        metalLayer.frame = CGRect(x: 0, y: 0, width: 1280, height: 720)
        setupNowPlayingBindings()
        startCoreIfNeeded()
    }

    public var progressFraction: Double {
        guard duration > 0 else {
            return 0
        }

        return min(max(position / duration, 0), 1)
    }

    public var bufferedFraction: Double {
        guard duration > 0 else {
            return 0
        }

        return min(max(bufferedUntil / duration, 0), 1)
    }

    public func load(_ request: PlayerLoadRequest) {
        isTornDown = false
        startCoreIfNeeded()
        guard core != nil else {
            return
        }

        nowPlaying.activate()

        title = request.title
        episodeTitle = request.subtitle ?? ""
        markers = request.markers
        chapters = []
        audioTracks = []
        subtitleTracks = []
        selectedAudioTrackID = nil
        selectedSubtitleTrackID = nil
        position = request.startPosition
        duration = 0
        bufferedUntil = 0
        hasEnded = false
        hasReportedEnd = false
        isBuffering = true
        errorMessage = nil
        status = .loading
        pendingExternalSubtitles = request.externalSubtitles
        lastPeriodicReportDate = nil
        rebuildSeekSegments()

        let preferredTitle = request.subtitle?.isEmpty == false ? request.subtitle : request.title
        let encodedOptions = MPVUtilities.encodePerFileOptions(
            startPosition: request.startPosition,
            title: preferredTitle,
            httpHeaders: request.httpHeaders
        )

        var args = ["loadfile", request.url.absoluteString, "replace", "-1"]

        if !encodedOptions.isEmpty {
            args.append(encodedOptions)
        }

        core?.command(args)
        syncNowPlaying()
        startPeriodicTimerIfNeeded()
    }

    public func load(
        url: URL,
        title: String = "",
        subtitle: String? = nil,
        httpHeaders: [String: String] = [:],
        startPosition: TimeInterval = 0,
        externalSubtitles: [PlayerExternalSubtitle] = [],
        markers: [PlayerMarker] = []
    ) {
        load(
            PlayerLoadRequest(
                url: url,
                title: title,
                subtitle: subtitle,
                httpHeaders: httpHeaders,
                startPosition: startPosition,
                externalSubtitles: externalSubtitles,
                markers: markers
            )
        )
    }

    public func play() {
        core?.setFlag("pause", value: false)
        isPaused = false
        syncNowPlaying()
    }

    public func pause() {
        core?.setFlag("pause", value: true)
        isPaused = true
        emitProgress(reason: .pause)
        syncNowPlaying()
    }

    public func togglePause() {
        if isPaused {
            play()
        } else {
            pause()
        }
    }

    public func seek(to seconds: TimeInterval, exact: Bool = true) {
        let clamped = max(0, duration > 0 ? min(seconds, duration) : seconds)
        let mode = exact ? "absolute+exact" : "absolute+keyframes"

        core?.command(["seek", String(format: "%.3f", clamped), mode])
        position = clamped
        emitProgress(reason: .seek)
        syncNowPlaying()
    }

    public func seek(by deltaSeconds: TimeInterval, exact: Bool = true) {
        let target = max(0, duration > 0 ? min(position + deltaSeconds, duration) : position + deltaSeconds)

        seek(to: target, exact: exact)
    }

    public func seek(toFraction fraction: Double, exact: Bool = true) {
        guard duration > 0 else {
            return
        }

        let clamped = min(max(fraction, 0), 1)
        seek(to: duration * clamped, exact: exact)
    }

    public func configureTracks(audioLanguage: String, subtitleLanguage: String, subtitles: Bool, scale: Double) {
        core?.setOptionString("alang", value: audioLanguage)
        core?.setOptionString("slang", value: subtitleLanguage)
        core?.setOptionString("sid", value: subtitles ? "auto" : "no")
        core?.setOptionString("sub-scale", value: String(min(2, max(0.5, scale))))
    }

    public func setSpeed(_ newSpeed: Double) {
        let clamped = min(max(newSpeed, 0.25), 4.0)

        core?.setDouble("speed", value: clamped)
        speed = clamped
        syncNowPlaying()
    }

    public func setVolume(_ newVolume: Double) {
        let clamped = min(max(newVolume, 0), 100)

        core?.setDouble("volume", value: clamped)
        volume = clamped
    }

    public func setMuted(_ muted: Bool) {
        core?.setFlag("mute", value: muted)
        isMuted = muted
    }

    public func toggleMute() {
        setMuted(!isMuted)
    }

    public func selectAudioTrack(id: Int?) {
        if let id {
            core?.setInt64("aid", value: Int64(id))
            selectedAudioTrackID = id
        } else {
            core?.setString("aid", value: "no")
            selectedAudioTrackID = nil
        }
    }

    public func selectSubtitleTrack(id: Int?) {
        if let id {
            core?.setInt64("sid", value: Int64(id))
            selectedSubtitleTrackID = id
        } else {
            core?.setString("sid", value: "no")
            selectedSubtitleTrackID = nil
        }
    }

    public func addExternalSubtitle(
        url: URL,
        title: String? = nil,
        language: String? = nil
    ) {
        var args = ["sub-add", url.absoluteString, "select"]

        if let title, !title.isEmpty {
            args.append(title)
            if let language, !language.isEmpty {
                args.append(language)
            }
        } else if let language, !language.isEmpty {
            args.append("")
            args.append(language)
        }

        core?.command(args)
    }

    public func setVideoFill(_ fill: Bool) {
        core?.setDouble("panscan", value: fill ? 1.0 : 0.0)
        isVideoFill = fill
    }

    public func toggleVideoFill() {
        setVideoFill(!isVideoFill)
    }

    public func enterBackground() {
        pause()
        core?.setOptionString("vid", value: "no")
    }

    public func enterForeground() {
        core?.setOptionString("vid", value: "auto")
    }

    public func close() {
        emitProgress(reason: .close)
        teardown()
        onClose?()
    }

    public func teardown() {
        guard !isTornDown else {
            return
        }

        isTornDown = true
        periodicTask?.cancel()
        periodicTask = nil
        nowPlaying.teardown()
        core?.command(["stop"])
        core?.shutdown()
        core = nil
        status = .closed
    }

    private func startCoreIfNeeded() {
        guard core == nil, !isTornDown else {
            return
        }

        do {
            core = try MPVCore(metalLayer: metalLayer) { [weak self] events in
                Task { @MainActor [weak self] in
                    self?.apply(events)
                }
            }
        } catch {
            status = .failed
            errorMessage = error.localizedDescription
        }
    }

    private func setupNowPlayingBindings() {
        nowPlaying.onPlay = { [weak self] in
            self?.play()
        }
        nowPlaying.onPause = { [weak self] in
            self?.pause()
        }
        nowPlaying.onTogglePlayPause = { [weak self] in
            self?.togglePause()
        }
        nowPlaying.onSkipForward = { [weak self] interval in
            self?.seek(by: interval)
        }
        nowPlaying.onSkipBackward = { [weak self] interval in
            self?.seek(by: -interval)
        }
        nowPlaying.onSeek = { [weak self] target in
            self?.seek(to: target)
        }
        nowPlaying.onChangeRate = { [weak self] rate in
            self?.setSpeed(rate)
        }
    }

    private func apply(_ events: [CoreEvent]) {
        guard !isTornDown else {
            return
        }

        var shouldUpdateNowPlaying = false

        for event in events {
            switch event {
            case .fileLoaded:
                status = .ready
                isBuffering = false
                attachPendingSubtitles()
                shouldUpdateNowPlaying = true
            case .endFile(let reason, let errorCode):
                if errorCode < 0 {
                    status = .failed
                    errorMessage = String(cString: mpv_error_string(errorCode))
                } else if reason == 0 {
                    hasEnded = true
                    status = .ended
                    if !hasReportedEnd {
                        hasReportedEnd = true
                        emitProgress(reason: .end)
                    }
                }
                isBuffering = false
                shouldUpdateNowPlaying = true
            case .shutdown:
                status = .closed
            case .pause(let paused):
                isPaused = paused
                shouldUpdateNowPlaying = true
            case .timePos(let value):
                position = value
                maybeEmitPeriodicProgress()
                shouldUpdateNowPlaying = true
            case .duration(let value):
                duration = value
                rebuildSeekSegments()
                shouldUpdateNowPlaying = true
            case .demuxerCacheTime(let value):
                bufferedUntil = value
            case .pausedForCache(let buffering):
                isBuffering = buffering
            case .cacheBufferingState(let percent):
                bufferingPercent = percent
            case .seeking(let active):
                isSeeking = active
            case .eofReached(let reached):
                hasEnded = reached
                if reached && status == .ready {
                    status = .ended
                    if !hasReportedEnd {
                        hasReportedEnd = true
                        emitProgress(reason: .end)
                    }
                } else if !reached && status == .ended {
                    status = .ready
                    hasReportedEnd = false
                }
            case .volume(let value):
                volume = value
            case .mute(let muted):
                isMuted = muted
            case .speed(let value):
                speed = value
                shouldUpdateNowPlaying = true
            case .trackList(let allTracks):
                let audio = allTracks.filter { $0.kind == .audio && !$0.isAlbumArt }
                let subtitles = allTracks.filter { $0.kind == .subtitle && !$0.isAlbumArt }

                audioTracks = audio
                subtitleTracks = subtitles
                selectedAudioTrackID = audio.first(where: \.isSelected)?.id
                selectedSubtitleTrackID = subtitles.first(where: \.isSelected)?.id
            case .chapterList(let parsedChapters):
                chapters = parsedChapters
                rebuildSeekSegments()
            case .videoPeakNits(let peak):
                let hasHDR = peak > 1.0
                metalLayer.wantsExtendedDynamicRangeContent = hasHDR
            case .seekable(let flag):
                isSeekable = flag
            case .mediaTitle(let mediaTitle):
                if title.isEmpty {
                    title = mediaTitle
                    shouldUpdateNowPlaying = true
                }
            }
        }

        if shouldUpdateNowPlaying {
            syncNowPlaying()
        }
    }

    private func attachPendingSubtitles() {
        guard !pendingExternalSubtitles.isEmpty else {
            return
        }

        let items = pendingExternalSubtitles
        pendingExternalSubtitles.removeAll()

        for item in items {
            addExternalSubtitle(url: item.url, title: item.title, language: item.language)
        }
    }

    private func rebuildSeekSegments() {
        seekSegments = MPVUtilities.buildSeekSegments(
            duration: duration,
            chapters: chapters,
            markers: markers
        )
    }

    private func syncNowPlaying() {
        nowPlaying.update(
            title: title,
            subtitle: episodeTitle.isEmpty ? nil : episodeTitle,
            duration: duration,
            position: position,
            rate: speed,
            isPaused: isPaused
        )
    }

    private func startPeriodicTimerIfNeeded() {
        periodicTask?.cancel()
        periodicTask = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                let interval = max(1.0, self?.progressReportInterval ?? 10.0)
                try? await Task.sleep(for: .seconds(interval))
                guard !Task.isCancelled, let self, !self.isTornDown else {
                    break
                }
                if self.status == .ready && !self.isPaused && !self.isBuffering {
                    self.emitProgress(reason: .periodic)
                }
            }
        }
    }

    private func maybeEmitPeriodicProgress() {
        guard status == .ready, !isPaused else {
            return
        }

        let now = Date()
        if let last = lastPeriodicReportDate {
            if now.timeIntervalSince(last) >= max(1.0, progressReportInterval) {
                emitProgress(reason: .periodic)
            }
        } else {
            lastPeriodicReportDate = now
        }
    }

    private func emitProgress(reason: PlayerProgressEvent.Reason) {
        guard status == .ready || status == .loading || status == .ended else {
            return
        }

        lastPeriodicReportDate = Date()

        let event = PlayerProgressEvent(
            reason: reason,
            position: position,
            duration: duration,
            buffered: bufferedUntil,
            isPaused: isPaused
        )

        onProgress?(event)
    }
}
