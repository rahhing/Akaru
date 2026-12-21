import Foundation

public struct PlayerExternalSubtitle: Sendable, Hashable {
    public let url: URL
    public let title: String?
    public let language: String?

    public init(url: URL, title: String? = nil, language: String? = nil) {
        self.url = url
        self.title = title
        self.language = language
    }
}

public struct PlayerMarker: Identifiable, Sendable, Hashable {
    public enum Kind: String, Sendable, Hashable {
        case intro
        case recap
        case credits
        case other
    }

    public let id: UUID
    public let title: String
    public let startTime: TimeInterval
    public let endTime: TimeInterval
    public let kind: Kind

    public init(
        id: UUID = UUID(),
        title: String,
        startTime: TimeInterval,
        endTime: TimeInterval,
        kind: Kind
    ) {
        self.id = id
        self.title = title
        self.startTime = startTime
        self.endTime = endTime
        self.kind = kind
    }
}

public struct PlayerLoadRequest: Sendable, Hashable {
    public let url: URL
    public let title: String
    public let subtitle: String?
    public let httpHeaders: [String: String]
    public let startPosition: TimeInterval
    public let externalSubtitles: [PlayerExternalSubtitle]
    public let markers: [PlayerMarker]

    public init(
        url: URL,
        title: String = "",
        subtitle: String? = nil,
        httpHeaders: [String: String] = [:],
        startPosition: TimeInterval = 0,
        externalSubtitles: [PlayerExternalSubtitle] = [],
        markers: [PlayerMarker] = []
    ) {
        self.url = url
        self.title = title
        self.subtitle = subtitle
        self.httpHeaders = httpHeaders
        self.startPosition = max(0, startPosition)
        self.externalSubtitles = externalSubtitles
        self.markers = markers
    }
}

public struct PlayerTrack: Identifiable, Sendable, Hashable {
    public enum Kind: String, Sendable, Hashable {
        case video
        case audio
        case subtitle
    }

    public let id: Int
    public let kind: Kind
    public let title: String?
    public let language: String?
    public let codec: String?
    public let isDefault: Bool
    public let isForced: Bool
    public let isExternal: Bool
    public let isSelected: Bool
    public let isAlbumArt: Bool
    public let channels: Int?

    public init(
        id: Int,
        kind: Kind,
        title: String? = nil,
        language: String? = nil,
        codec: String? = nil,
        isDefault: Bool = false,
        isForced: Bool = false,
        isExternal: Bool = false,
        isSelected: Bool = false,
        isAlbumArt: Bool = false,
        channels: Int? = nil
    ) {
        self.id = id
        self.kind = kind
        self.title = title
        self.language = language
        self.codec = codec
        self.isDefault = isDefault
        self.isForced = isForced
        self.isExternal = isExternal
        self.isSelected = isSelected
        self.isAlbumArt = isAlbumArt
        self.channels = channels
    }

    public var displayName: String {
        var parts: [String] = []

        if let title, !title.isEmpty {
            parts.append(title)
        }

        if let language, !language.isEmpty {
            let localized = Locale.current.localizedString(forLanguageCode: language) ?? language.uppercased()
            if parts.isEmpty || !parts[0].localizedCaseInsensitiveContains(localized) {
                parts.append(localized)
            }
        }

        if parts.isEmpty {
            parts.append("Track \(id)")
        }

        var tags: [String] = []

        if let codec, !codec.isEmpty {
            tags.append(codec.uppercased())
        }

        if let channels, channels > 0, kind == .audio {
            tags.append(channels == 6 ? "5.1" : channels == 8 ? "7.1" : "\(channels)ch")
        }

        if isForced {
            tags.append("Forced")
        } else if isDefault {
            tags.append("Default")
        }

        if isExternal {
            tags.append("External")
        }

        if tags.isEmpty {
            return parts.joined(separator: " · ")
        }

        return "\(parts.joined(separator: " · ")) (\(tags.joined(separator: ", ")))"
    }
}

public struct PlayerChapter: Identifiable, Sendable, Hashable {
    public let id: Int
    public let title: String
    public let startTime: TimeInterval

    public init(id: Int, title: String, startTime: TimeInterval) {
        self.id = id
        self.title = title
        self.startTime = max(0, startTime)
    }
}

public struct PlayerSeekSegment: Identifiable, Sendable, Hashable {
    public let id: Int
    public let startFraction: Double
    public let endFraction: Double
    public let isCue: Bool
    public let title: String

    public init(
        id: Int,
        startFraction: Double,
        endFraction: Double,
        isCue: Bool,
        title: String
    ) {
        self.id = id
        self.startFraction = startFraction
        self.endFraction = endFraction
        self.isCue = isCue
        self.title = title
    }
}

public enum PlayerStatus: String, Sendable, Hashable {
    case idle
    case loading
    case ready
    case ended
    case failed
    case closed
}

public struct PlayerProgressEvent: Sendable, Hashable {
    public enum Reason: String, Sendable, Hashable {
        case loaded
        case periodic
        case resume
        case pause
        case seek
        case end
        case close
    }

    public let reason: Reason
    public let position: TimeInterval
    public let duration: TimeInterval
    public let buffered: TimeInterval
    public let isPaused: Bool

    public init(
        reason: Reason,
        position: TimeInterval,
        duration: TimeInterval,
        buffered: TimeInterval,
        isPaused: Bool
    ) {
        self.reason = reason
        self.position = position
        self.duration = duration
        self.buffered = buffered
        self.isPaused = isPaused
    }
}

public enum PlayerError: Error, Sendable, LocalizedError {
    case createFailed
    case optionRejected(name: String, code: Int32)
    case initializeFailed(code: Int32)
    case commandFailed(command: String, code: Int32)
    case propertyFailed(name: String, code: Int32)
    case closed

    public var errorDescription: String? {
        switch self {
        case .createFailed:
            return "Failed to initialize libmpv handle."
        case .optionRejected(let name, let code):
            return "libmpv rejected option \(name) (code \(code))."
        case .initializeFailed(let code):
            return "libmpv initialization failed (code \(code))."
        case .commandFailed(let command, let code):
            return "libmpv command \(command) failed (code \(code))."
        case .propertyFailed(let name, let code):
            return "libmpv property \(name) failed (code \(code))."
        case .closed:
            return "Player session is closed."
        }
    }
}
