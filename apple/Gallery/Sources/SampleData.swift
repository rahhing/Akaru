import AkaruUI
import Foundation

enum SampleData {
    static func artworkURL(_ name: String) -> URL? {
        Bundle.main.url(forResource: name, withExtension: "png", subdirectory: "Resources/Artwork")
            ?? Bundle.main.url(forResource: name, withExtension: "png", subdirectory: "Artwork")
            ?? Bundle.main.url(forResource: name, withExtension: "png")
    }

    static let posters: [PosterItem] = [
        PosterItem(
            id: 1,
            title: "Frieren: Beyond Journey's End",
            altTitle: "Sousou no Frieren",
            season: "Fall 2023",
            formatLine: "Fall 2023 - TV",
            coverURL: artworkURL("poster-1"),
            bannerURL: artworkURL("hero-1"),
            hasBanner: true,
            score: 91,
            scoreText: "9.1",
            releasing: true,
            nextEpisode: "Episode 25 in 3 days",
            action: "Continue",
            progress: 0.72,
            progressText: "20/28",
            library: true,
            statusLabel: "Available",
            unwatchedCount: 3,
            sourcesLine: "Local · Plex"
        ),
        PosterItem(
            id: 2,
            title: "Delicious in Dungeon",
            altTitle: "Dungeon Meshi",
            season: "Winter 2024",
            formatLine: "Winter 2024 - TV",
            coverURL: artworkURL("poster-2"),
            bannerURL: artworkURL("hero-2"),
            hasBanner: true,
            score: 86,
            scoreText: "8.6",
            releasing: false,
            action: "Continue",
            progress: 0.45,
            progressText: "11/24",
            library: true,
            statusLabel: "",
            unwatchedCount: nil,
            sourcesLine: "Local"
        ),
        PosterItem(
            id: 3,
            title: "The Apothecary Diaries",
            altTitle: "Kusuriya no Hitorigoto",
            season: "Fall 2023",
            formatLine: "Fall 2023 - TV",
            coverURL: artworkURL("poster-3"),
            hasBanner: false,
            score: 76,
            scoreText: "7.6",
            releasing: true,
            action: "Watch",
            progress: 0.25,
            progressText: "6/24",
            library: false,
            statusLabel: "On Jellyfin"
        ),
        PosterItem(
            id: 4,
            title: "Orb: On the Movements of the Earth",
            altTitle: "Chi. Chikyuu no Undou ni Tsuite",
            season: "Fall 2024",
            formatLine: "Fall 2024 - TV",
            coverURL: artworkURL("poster-4"),
            hasBanner: false,
            score: 64,
            scoreText: "6.4",
            releasing: false,
            action: "Watch",
            progress: 0,
            progressText: "1/25",
            library: false
        ),
        PosterItem(
            id: 5,
            title: "No Artwork Fallback Sample",
            season: "Spring 2025",
            coverURL: nil,
            score: 48,
            scoreText: "4.8",
            releasing: false,
            progress: 0.15,
            progressText: "2/12",
            library: true
        ),
    ]

    static let heroSlides: [HeroSlide] = [
        HeroSlide(
            id: 1,
            title: "Frieren: Beyond Journey's End",
            genres: ["Adventure", "Drama", "Fantasy"],
            score: 91,
            scoreText: "9.1",
            releasing: true,
            episodes: "28 episodes",
            synopsis: "An elf mage and her party reflect on time, grief, and companionship after their ten-year quest to defeat the Demon King.",
            coverURL: artworkURL("poster-1"),
            bannerURL: artworkURL("hero-1"),
            hasBanner: true
        ),
        HeroSlide(
            id: 2,
            title: "Delicious in Dungeon",
            genres: ["Adventure", "Comedy", "Fantasy"],
            score: 86,
            scoreText: "8.6",
            releasing: false,
            episodes: "24 episodes",
            synopsis: "Adventurers descend into a shifting labyrinth to rescue a fallen comrade, surviving by cooking dungeon monsters along the way.",
            coverURL: artworkURL("poster-2"),
            bannerURL: artworkURL("hero-2"),
            hasBanner: true
        ),
        HeroSlide(
            id: 3,
            title: "The Apothecary Diaries",
            genres: ["Drama", "Mystery"],
            score: 88,
            scoreText: "8.8",
            releasing: true,
            episodes: "24 episodes",
            synopsis: "A sharp-witted herbalist investigates medical mysteries and court intrigues inside the rear palace.",
            coverURL: artworkURL("poster-3"),
            bannerURL: artworkURL("hero-1"),
            hasBanner: true
        ),
    ]

    static let episodes: [EpisodeItem] = [
        EpisodeItem(
            id: 1,
            series: "Frieren: Beyond Journey's End",
            season: 1,
            episode: 14,
            total: "28",
            length: "24m",
            badge: "On Plex",
            thumbnailURL: artworkURL("still-1"),
            progress: 0.58,
            left: "10m left",
            title: "Privilege of the Young"
        ),
        EpisodeItem(
            id: 2,
            unseen: true,
            series: "Delicious in Dungeon",
            season: 1,
            episode: 15,
            total: "24",
            length: "24m",
            badge: "Local",
            thumbnailURL: artworkURL("still-2"),
            progress: 0,
            left: "",
            title: "Dryad"
        ),
        EpisodeItem(
            id: 3,
            series: "The Apothecary Diaries",
            season: 1,
            episode: 19,
            total: "24",
            length: "24m",
            badge: "Downloaded",
            thumbnailURL: artworkURL("still-1"),
            progress: 1.0,
            left: "",
            title: "Chance or Something More",
            watched: true
        ),
    ]

    static let episodeRows: [EpisodeRowItem] = [
        EpisodeRowItem(
            key: 1,
            number: 1,
            label: "Episode 1",
            title: "The Journey's End",
            summary: "After a ten-year quest to defeat the Demon King, Frieren parts ways with her party and promises to return.",
            file: "Frieren - 01 [1080p HEVC].mkv",
            thumbnailURL: artworkURL("still-1"),
            length: "24m",
            progress: 0.45,
            sources: ["Local", "Jellyfin"],
            transfer: DownloadStatus(phase: .running, fraction: 0.72)
        ),
        EpisodeRowItem(
            key: 2,
            number: 2,
            label: "Episode 2",
            title: "It Didn't Have to Be Magic...",
            summary: "Frieren takes in a young apprentice and teaches her patience while clearing overgrown forest shrines.",
            file: "Frieren - 02 [1080p HEVC].mkv",
            thumbnailURL: artworkURL("still-2"),
            length: "24m",
            progress: 1.0,
            watched: true,
            sources: ["Local"],
            transfer: DownloadStatus(phase: .done, fraction: 1.0)
        ),
        EpisodeRowItem(
            key: 3,
            number: 3,
            label: "Episode 3",
            title: "Killing Magic",
            summary: "A sealed demon's barrier weakens across the northern road as Frieren investigates its origins.",
            file: "Frieren - 03 [1080p HEVC].mkv",
            thumbnailURL: artworkURL("still-1"),
            length: "24m",
            sources: ["Plex"],
            transfer: DownloadStatus(phase: .queued),
            isFiller: true
        ),
        EpisodeRowItem(
            key: 4,
            number: 4,
            label: "Episode 4",
            title: "The Land Where Souls Rest",
            summary: "Hidden spoiler description for an unwatched episode.",
            file: "Frieren - 04 [1080p HEVC].mkv",
            thumbnailURL: artworkURL("still-2"),
            length: "24m",
            sources: ["Local"],
            transfer: DownloadStatus(phase: .failed)
        ),
    ]

    static let navTopItems: [NavItem] = [
        NavItem(key: 0, label: "Home", icon: .home),
        NavItem(key: 1, label: "Libraries", icon: .libraries),
        NavItem(key: 4, label: "Schedule", icon: .schedule, badge: "3", badgeTone: .alert),
        NavItem(key: 5, label: "My lists", icon: .lists),
        NavItem(key: 6, label: "Discover", icon: .discover, badge: "New", badgeTone: .brand),
        NavItem(key: 7, label: "Search", icon: .search),
    ]

    static let navBottomItems: [NavItem] = [
        NavItem(key: 20, label: "Extensions", icon: .extensions, badge: "2", badgeTone: .warning),
        NavItem(key: 21, label: "Downloads", icon: .downloads),
        NavItem(key: 22, label: "Settings", icon: .settings),
    ]

    static let topMenuItems: [TopMenuOption] = [
        TopMenuOption(id: 0, label: "Home"),
        TopMenuOption(id: 1, label: "Libraries"),
        TopMenuOption(id: 2, label: "Schedule"),
        TopMenuOption(id: 3, label: "My lists"),
        TopMenuOption(id: 4, label: "Discover"),
    ]

    static let notices: [NoticeItem] = [
        NoticeItem(
            id: 1,
            heading: "Library scan complete",
            detail: "Matched 14 new episodes in Anime.",
            tone: .success,
            actionTitle: "Open title"
        ),
        NoticeItem(
            id: 2,
            heading: "AniList rate limit reached",
            detail: "Cooling down before retrying metadata sync.",
            tone: .warning,
            statusText: "22s remaining"
        ),
        NoticeItem(
            id: 3,
            heading: "Server unreachable",
            detail: "Could not connect to media server.",
            tone: .error
        ),
        NoticeItem(
            id: 4,
            heading: "Sync queued",
            detail: "Progress updates will upload when online.",
            tone: .info
        ),
    ]

    static let genres: [String] = [
        "All",
        "Action",
        "Adventure",
        "Comedy",
        "Drama",
        "Fantasy",
        "Mystery",
        "Sci-Fi",
        "Slice of Life",
    ]
}
