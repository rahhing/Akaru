import SwiftUI

public enum AkaruIconSourceFamily: String, Sendable, CaseIterable {
    case lucide
    case boxicons
    case remixicon
    case ionicons
    case materialDesignIcons
    case feather
    case custom
}

public enum AkaruIcon: String, Sendable, CaseIterable {
    case anilist
    case arrowLeft
    case audioLines
    case back
    case bell
    case bookOpen
    case camera
    case captions
    case check
    case chevronDown
    case chevronLeft
    case chevronRight
    case circleArrowLeft
    case circleArrowRight
    case circleCheck
    case close
    case columns2
    case discover
    case downloads
    case ellipsis
    case extensions
    case externalLink
    case file
    case film
    case flagUs
    case folder
    case hatGlasses
    case heart
    case home
    case image
    case keyRound
    case libraries
    case libraryBadge
    case lists
    case liveTv
    case lock
    case maximize
    case maximize2
    case minimize
    case minimize2
    case minus
    case moveHorizontal
    case moveVertical
    case music
    case noticeInfo
    case noticeWarning
    case novels
    case pause
    case pencil
    case pictureInPicture
    case pictureInPictureExit
    case play
    case plus
    case refresh
    case rss
    case scan
    case schedule
    case scrollText
    case search
    case searchField
    case server
    case settings
    case signalTower
    case skipBack
    case skipForward
    case sparkles
    case star
    case starSolid
    case stats
    case `switch`
    case trash
    case type
    case users
    case volume
    case volumeOff
    case zap

    public var slintAssetName: String {
        switch self {
        case .anilist: "anilist"
        case .arrowLeft: "arrow-left"
        case .audioLines: "audio-lines"
        case .back: "back"
        case .bell: "bell"
        case .bookOpen: "book-open"
        case .camera: "camera"
        case .captions: "captions"
        case .check: "check"
        case .chevronDown: "chevron-down"
        case .chevronLeft: "chevron-left"
        case .chevronRight: "chevron-right"
        case .circleArrowLeft: "circle-arrow-left"
        case .circleArrowRight: "circle-arrow-right"
        case .circleCheck: "circle-check"
        case .close: "close"
        case .columns2: "columns-2"
        case .discover: "discover"
        case .downloads: "downloads"
        case .ellipsis: "ellipsis"
        case .extensions: "extensions"
        case .externalLink: "external-link"
        case .file: "file"
        case .film: "film"
        case .flagUs: "flag-us"
        case .folder: "folder"
        case .hatGlasses: "hat-glasses"
        case .heart: "heart"
        case .home: "home"
        case .image: "image"
        case .keyRound: "key-round"
        case .libraries: "libraries"
        case .libraryBadge: "library-badge"
        case .lists: "lists"
        case .liveTv: "live-tv"
        case .lock: "lock"
        case .maximize: "maximize"
        case .maximize2: "maximize-2"
        case .minimize: "minimize"
        case .minimize2: "minimize-2"
        case .minus: "minus"
        case .moveHorizontal: "move-horizontal"
        case .moveVertical: "move-vertical"
        case .music: "music"
        case .noticeInfo: "notice-info"
        case .noticeWarning: "notice-warning"
        case .novels: "novels"
        case .pause: "pause"
        case .pencil: "pencil"
        case .pictureInPicture: "picture-in-picture"
        case .pictureInPictureExit: "picture-in-picture-exit"
        case .play: "play"
        case .plus: "plus"
        case .refresh: "refresh"
        case .rss: "rss"
        case .scan: "scan"
        case .schedule: "schedule"
        case .scrollText: "scroll-text"
        case .search: "search"
        case .searchField: "search-field"
        case .server: "server"
        case .settings: "settings"
        case .signalTower: "signal-tower"
        case .skipBack: "skip-back"
        case .skipForward: "skip-forward"
        case .sparkles: "sparkles"
        case .star: "star"
        case .starSolid: "star-solid"
        case .stats: "stats"
        case .`switch`: "switch"
        case .trash: "trash"
        case .type: "type"
        case .users: "users"
        case .volume: "volume"
        case .volumeOff: "volume-off"
        case .zap: "zap"
        }
    }

    public var sourceFamily: AkaruIconSourceFamily {
        switch self {
        case .anilist, .flagUs:
            .custom
        case .chevronLeft, .chevronRight, .extensions, .heart, .star, .starSolid:
            .boxicons
        case .bookOpen, .lists, .signalTower:
            .remixicon
        case .home:
            .ionicons
        case .back:
            .materialDesignIcons
        default:
            .lucide
        }
    }

    public var systemSymbolName: String {
        switch self {
        case .anilist: "a.square.fill"
        case .arrowLeft: "arrow.left"
        case .audioLines: "waveform"
        case .back: "arrow.left"
        case .bell: "bell"
        case .bookOpen: "book"
        case .camera: "camera"
        case .captions: "captions.bubble"
        case .check: "checkmark"
        case .chevronDown: "chevron.down"
        case .chevronLeft: "chevron.left"
        case .chevronRight: "chevron.right"
        case .circleArrowLeft: "arrow.left.circle"
        case .circleArrowRight: "arrow.right.circle"
        case .circleCheck: "checkmark.circle"
        case .close: "xmark"
        case .columns2: "rectangle.split.2x1"
        case .discover: "safari"
        case .downloads: "arrow.down.to.line"
        case .ellipsis: "ellipsis"
        case .extensions: "puzzlepiece.extension"
        case .externalLink: "arrow.up.right.square"
        case .file: "doc"
        case .film: "film"
        case .flagUs: "flag"
        case .folder: "folder"
        case .hatGlasses: "eyeglasses"
        case .heart: "heart.fill"
        case .home: "house"
        case .image: "photo"
        case .keyRound: "key"
        case .libraries: "books.vertical"
        case .libraryBadge: "books.vertical.fill"
        case .lists: "list.bullet"
        case .liveTv: "tv"
        case .lock: "lock"
        case .maximize: "arrow.up.left.and.arrow.down.right"
        case .maximize2: "arrow.up.left.and.arrow.down.right"
        case .minimize: "arrow.down.right.and.arrow.up.left"
        case .minimize2: "arrow.down.right.and.arrow.up.left"
        case .minus: "minus"
        case .moveHorizontal: "arrow.left.and.right"
        case .moveVertical: "arrow.up.and.down"
        case .music: "music.note"
        case .noticeInfo: "info.circle"
        case .noticeWarning: "exclamationmark.triangle"
        case .novels: "text.book.closed"
        case .pause: "pause.fill"
        case .pencil: "pencil"
        case .pictureInPicture: "pip.enter"
        case .pictureInPictureExit: "pip.exit"
        case .play: "play.fill"
        case .plus: "plus"
        case .refresh: "arrow.clockwise"
        case .rss: "dot.radiowaves.up.forward"
        case .scan: "viewfinder"
        case .schedule: "calendar"
        case .scrollText: "doc.plaintext"
        case .search: "magnifyingglass"
        case .searchField: "magnifyingglass"
        case .server: "server.rack"
        case .settings: "gearshape"
        case .signalTower: "antenna.radiowaves.left.and.right"
        case .skipBack: "backward.end.fill"
        case .skipForward: "forward.end.fill"
        case .sparkles: "sparkles"
        case .star: "star"
        case .starSolid: "star.fill"
        case .stats: "chart.bar"
        case .`switch`: "arrow.left.arrow.right"
        case .trash: "trash"
        case .type: "textformat"
        case .users: "person.2"
        case .volume: "speaker.wave.2"
        case .volumeOff: "speaker.slash"
        case .zap: "bolt"
        }
    }

    public var image: Image {
        Image(systemName: systemSymbolName)
    }
}

@MainActor
public struct AkaruIconView: View {
    private let icon: AkaruIcon
    private let size: CGFloat
    private let tint: Color?

    public init(
        _ icon: AkaruIcon,
        size: CGFloat = AkaruTokens.railIconSize,
        tint: Color? = nil
    ) {
        self.icon = icon
        self.size = size
        self.tint = tint
    }

    @Environment(\.akaruTheme) private var theme

    public var body: some View {
        icon.image
            .resizable()
            .scaledToFit()
            .frame(width: size, height: size)
            .foregroundStyle(tint ?? theme.foreground)
    }
}
