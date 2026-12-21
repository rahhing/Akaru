import SwiftUI

public enum DownloadPhase: String, Sendable, Hashable {
    case idle
    case queued
    case running
    case paused
    case failed
    case rejected
    case done
}

public struct DownloadStatus: Sendable, Hashable {
    public let phase: DownloadPhase
    public let fraction: Double
    public let key: String

    public init(
        phase: DownloadPhase = .idle,
        fraction: Double = 0,
        key: String = ""
    ) {
        self.phase = phase
        self.fraction = fraction
        self.key = key
    }
}

public enum PosterScoreStyle: Sendable, Hashable {
    case audience
    case userPill
    case userCardCorner
}

public struct PosterItem: Identifiable, Sendable, Hashable {
    public let id: Int
    public let title: String
    public let altTitle: String
    public let season: String
    public let formatLine: String
    public let coverURL: URL?
    public let bannerURL: URL?
    public let hasBanner: Bool
    public let score: Int
    public let scoreText: String
    public let releasing: Bool
    public let nextEpisode: String
    public let action: String
    public let progress: Double
    public let progressText: String
    public let library: Bool
    public let statusLabel: String
    public let unwatchedCount: Int?
    public let sourcesLine: String

    public init(
        id: Int,
        title: String,
        altTitle: String = "",
        season: String = "",
        formatLine: String = "",
        coverURL: URL? = nil,
        bannerURL: URL? = nil,
        hasBanner: Bool = false,
        score: Int = 0,
        scoreText: String = "",
        releasing: Bool = false,
        nextEpisode: String = "",
        action: String = "",
        progress: Double = 0,
        progressText: String = "",
        library: Bool = false,
        statusLabel: String = "",
        unwatchedCount: Int? = nil,
        sourcesLine: String = ""
    ) {
        self.id = id
        self.title = title
        self.altTitle = altTitle
        self.season = season
        self.formatLine = formatLine
        self.coverURL = coverURL
        self.bannerURL = bannerURL
        self.hasBanner = hasBanner
        self.score = score
        self.scoreText = scoreText
        self.releasing = releasing
        self.nextEpisode = nextEpisode
        self.action = action
        self.progress = progress
        self.progressText = progressText
        self.library = library
        self.statusLabel = statusLabel
        self.unwatchedCount = unwatchedCount
        self.sourcesLine = sourcesLine
    }
}

public struct HeroSlide: Identifiable, Sendable, Hashable {
    public let id: Int
    public let title: String
    public let genres: [String]
    public let score: Int
    public let scoreText: String
    public let releasing: Bool
    public let episodes: String
    public let synopsis: String
    public let coverURL: URL?
    public let bannerURL: URL?
    public let hasBanner: Bool

    public init(
        id: Int,
        title: String,
        genres: [String] = [],
        score: Int = 0,
        scoreText: String = "",
        releasing: Bool = false,
        episodes: String = "",
        synopsis: String = "",
        coverURL: URL? = nil,
        bannerURL: URL? = nil,
        hasBanner: Bool = false
    ) {
        self.id = id
        self.title = title
        self.genres = genres
        self.score = score
        self.scoreText = scoreText
        self.releasing = releasing
        self.episodes = episodes
        self.synopsis = synopsis
        self.coverURL = coverURL
        self.bannerURL = bannerURL
        self.hasBanner = hasBanner
    }
}

public struct EpisodeItem: Identifiable, Sendable, Hashable {
    public let id: Int
    public let key: Int
    public let unseen: Bool
    public let anonymousSeries: Bool
    public let series: String
    public let season: Int
    public let episode: Int
    public let total: String
    public let length: String
    public let badge: String
    public let thumbnailURL: URL?
    public let backdropURL: URL?
    public let progress: Double
    public let left: String
    public let title: String
    public let watched: Bool

    public init(
        id: Int,
        key: Int? = nil,
        unseen: Bool = false,
        anonymousSeries: Bool = false,
        series: String,
        season: Int = 0,
        episode: Int = 0,
        total: String = "",
        length: String = "",
        badge: String = "",
        thumbnailURL: URL? = nil,
        backdropURL: URL? = nil,
        progress: Double = 0,
        left: String = "",
        title: String = "",
        watched: Bool = false
    ) {
        self.id = id
        self.key = key ?? id
        self.unseen = unseen
        self.anonymousSeries = anonymousSeries
        self.series = series
        self.season = season
        self.episode = episode
        self.total = total
        self.length = length
        self.badge = badge
        self.thumbnailURL = thumbnailURL
        self.backdropURL = backdropURL
        self.progress = progress
        self.left = left
        self.title = title
        self.watched = watched
    }
}

public struct EpisodeRowItem: Identifiable, Sendable, Hashable {
    public var id: Int { key }
    public let key: Int
    public let number: Int
    public let label: String
    public let title: String
    public let summary: String
    public let file: String
    public let thumbnailURL: URL?
    public let length: String
    public let progress: Double
    public let watched: Bool
    public let playable: Bool
    public let sources: [String]
    public let transfer: DownloadStatus
    public let isFiller: Bool

    public init(
        key: Int,
        number: Int = 0,
        label: String = "",
        title: String,
        summary: String = "",
        file: String = "",
        thumbnailURL: URL? = nil,
        length: String = "",
        progress: Double = 0,
        watched: Bool = false,
        playable: Bool = true,
        sources: [String] = [],
        transfer: DownloadStatus = DownloadStatus(),
        isFiller: Bool = false
    ) {
        self.key = key
        self.number = number
        self.label = label
        self.title = title
        self.summary = summary
        self.file = file
        self.thumbnailURL = thumbnailURL
        self.length = length
        self.progress = progress
        self.watched = watched
        self.playable = playable
        self.sources = sources
        self.transfer = transfer
        self.isFiller = isFiller
    }
}

public enum RailNavBadgeTone: Sendable, Hashable {
    case alert
    case brand
    case warning
}

public struct NavItem: Identifiable, Sendable, Hashable {
    public var id: Int { key }
    public let key: Int
    public let label: String
    public let icon: AkaruIcon
    public let badge: String
    public let badgeTone: RailNavBadgeTone
    public let hidden: Bool

    public init(
        key: Int,
        label: String,
        icon: AkaruIcon,
        badge: String = "",
        badgeTone: RailNavBadgeTone = .alert,
        hidden: Bool = false
    ) {
        self.key = key
        self.label = label
        self.icon = icon
        self.badge = badge
        self.badgeTone = badgeTone
        self.hidden = hidden
    }
}

public struct TopMenuOption: Identifiable, Sendable, Hashable {
    public let id: Int
    public let label: String

    public init(id: Int, label: String) {
        self.id = id
        self.label = label
    }
}

public enum NoticeTone: String, Sendable, Hashable {
    case info
    case success
    case warning
    case error
}

public struct NoticeItem: Identifiable, Sendable, Hashable {
    public let id: Int
    public let heading: String
    public let detail: String
    public let tone: NoticeTone
    public let actionTitle: String?
    public let statusText: String?

    public init(
        id: Int,
        heading: String,
        detail: String = "",
        tone: NoticeTone = .info,
        actionTitle: String? = nil,
        statusText: String? = nil
    ) {
        self.id = id
        self.heading = heading
        self.detail = detail
        self.tone = tone
        self.actionTitle = actionTitle
        self.statusText = statusText
    }
}

public enum SettingRowKind: Sendable, Hashable {
    case toggle(isOn: Bool)
    case picker(selected: String, options: [String])
    case textField(value: String, applyLabel: String)
    case action(label: String)
    case slider(value: Double, range: ClosedRange<Double>, step: Double, valueLabel: String)
}

public struct SettingRowItem: Identifiable, Sendable, Hashable {
    public let id: String
    public let section: String
    public let label: String
    public let detail: String
    public let kind: SettingRowKind
    public let isEnabled: Bool

    public init(
        id: String,
        section: String = "",
        label: String,
        detail: String = "",
        kind: SettingRowKind,
        isEnabled: Bool = true
    ) {
        self.id = id
        self.section = section
        self.label = label
        self.detail = detail
        self.kind = kind
        self.isEnabled = isEnabled
    }
}
