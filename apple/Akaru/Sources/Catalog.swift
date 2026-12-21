import AkaruKit
import AkaruUI
import ImageIO
import SwiftUI

extension Akaru {
    func itemActions(for key: TitleKey) async throws -> [ItemAction] {
        try actions(key: key)
    }

    func catalogTitle(for key: TitleKey) async -> TitleView? {
        title(key: key)
    }

    func demoLibrary(_ query: LibraryQuery) async -> CollectionView {
        library(query: query)
    }

    func demoSearch(_ query: String) async -> CollectionView {
        spotlight(query: query).results()
    }

    func demoHome() async -> AkaruKit.HomeView {
        home()
    }
}

enum Slot: String {
    case poster, hero, still

    var size: ImageSize {
        let dimensions: (UInt32, UInt32) = switch self {
        case .poster: (500, 700)
        case .hero: (1600, 800)
        case .still: (720, 405)
        }

        return ImageSize(width: dimensions.0, height: dimensions.1, fit: .cover, blurred: false)
    }
}

struct Artwork: Hashable {
    let key: TitleKey
    let path: String?
    let slot: Slot
}

actor ImageLoader {
    private let core: Akaru
    private let cache = NSCache<NSString, CGImage>()

    init(core: Akaru) {
        self.core = core
        cache.totalCostLimit = 72 * 1024 * 1024
    }

    func image(_ request: Artwork) async throws -> CGImage? {
        try Task.checkCancellation()

        let slot = request.slot
        let url: URL

        switch request.key {
        case .server(let server, _):
            guard let path = request.path else { return nil }

            let file = try await core.artwork(server: server, path: path, size: slot.size)

            guard let path = file.path else { return nil }
            url = URL(filePath: path)
        case .custom("akaru-synthetic", let item):
            let index = (Int(item) ?? 0) % (slot == .poster ? 4 : 2) + 1

            guard let asset = Bundle.main.url(forResource: "\(slot.rawValue)-\(index)", withExtension: "png") else { return nil }
            url = asset
        default:
            return nil
        }

        let id = url.path as NSString

        if let hit = cache.object(forKey: id) { return hit }
        try Task.checkCancellation()

        let options = [kCGImageSourceShouldCacheImmediately: true] as CFDictionary

        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, options) else { return nil }

        cache.setObject(image, forKey: id, cost: image.bytesPerRow * image.height)
        return image
    }
}

struct Art<Content: View>: View {
    @Environment(Session.self) private var session
    @State private var resolved: (Artwork, Image)?
    let request: Artwork
    @ViewBuilder let content: (Image?) -> Content

    var body: some View {
        ZStack { content(resolved?.0 == request ? resolved?.1 : nil) }
            .task(id: request) {
                guard let image = try? await session.images.image(request), !Task.isCancelled else { return }

                resolved = (request, Image(decorative: image, scale: 1))
            }
    }
}

private enum Update: Sendable {
    case cards([CardDiff])
    case status(PagingState)
}

private final class Listener: CollectionListener, PagingListener {
    let continuation: AsyncStream<Update>.Continuation

    init(_ continuation: AsyncStream<Update>.Continuation) {
        self.continuation = continuation
    }

    func onBatch(diffs: [CardDiff]) { continuation.yield(.cards(diffs)) }
    func onStatus(status: PagingState) { continuation.yield(.status(status)) }
}

@Observable
@MainActor
final class Feed {
    var cards: [Card] = []
    var status: PagingState?
    var failure: String?
    var loading = true
    private var collection: CollectionView?
    private var connection = 0

    func follow(_ view: CollectionView) async {
        guard !Task.isCancelled else { return }

        connection += 1

        let current = connection
        let (stream, continuation) = AsyncStream<Update>.makeStream()
        let listener = Listener(continuation)

        collection = view
        failure = nil
        status = view.pagingState()

        defer {
            continuation.finish()
            if connection == current { collection = nil }
        }

        do {
            let changes = try view.subscribe(listener: listener)

            defer { changes.cancel() }

            let pages = try view.subscribePaging(listener: listener)

            defer { pages?.cancel() }

            for await update in stream {
                if Task.isCancelled || connection != current { break }

                switch update {
                case .cards(let diffs):
                    for diff in diffs { apply(diff) }
                    loading = false
                case .status(let value): status = value
                }
            }
        } catch {
            failure = error.localizedDescription
            loading = false
        }
    }

    private func apply(_ diff: CardDiff) {
        switch diff {
        case .reset(let values): cards = values
        case .append(let values): cards.append(contentsOf: values)
        case .insert(let index, let card): cards.insert(card, at: Int(index))
        case .set(let index, let card): cards[Int(index)] = card
        case .remove(let index): cards.remove(at: Int(index))
        case .truncate(let count): cards.removeSubrange(Int(count)...)
        case .clear: cards.removeAll()
        }
    }

    func viewport(_ visible: [TitleKey]) {
        let indices = cards.indices.filter { visible.contains(cards[$0].key) }

        guard let first = indices.first, let last = indices.last else { return }
        collection?.setViewport(firstVisible: UInt32(first), lastVisible: UInt32(last))
    }

    func more() { _ = collection?.loadMore() }
}

extension Card {
    var detail: String {
        [year > 0 ? String(year) : "", String(describing: kind).capitalized,
         episodeCount > 1 ? "\(episodeCount) episodes" : ""].filter { !$0.isEmpty }.joined(separator: "  ·  ")
    }

    var poster: Artwork { Artwork(key: key, path: artwork.poster, slot: .poster) }
    var banner: Artwork { Artwork(key: key, path: artwork.backdrop ?? artwork.poster, slot: .hero) }

    var fraction: Double {
        guard let progress, progress.duration > 0, !watched else { return 0 }

        return min(1, Double(progress.position) / Double(progress.duration))
    }
}

struct Cover: View {
    @Environment(Session.self) private var session
    let card: Card
    let width: CGFloat
    let open: (Card) -> Void

    var body: some View {
        let score = session.settings?.interface.content.hideAudienceScore == true ? 0 : Int(card.score ?? 0)
        let item = PosterItem(
            id: card.key.hashValue, title: card.title, season: card.year > 0 ? String(card.year) : "",
            formatLine: String(describing: card.kind).capitalized, score: score, scoreText: "\(score)%",
            progress: card.fraction, library: !card.playableSources.isEmpty, statusLabel: card.watched ? "Watched" : ""
        )

        Art(request: card.poster) { image in
            PosterCard(poster: item, width: width, artwork: image) { open(card) }
        }
        .contextMenu {
            Button("View details", systemImage: "info.circle") { open(card) }
            Button(card.watched ? "Mark unwatched" : "Mark watched", systemImage: "checkmark.circle") {
                Task { await session.toggleWatched(card) }
            }
        }
    }
}

struct GridShelf: View {
    @Environment(Session.self) private var session
    @Environment(\.viewportWidth) private var viewport
    let feed: Feed
    let open: (Card) -> Void

    var body: some View {
        GeometryReader { geo in
            let width = max(1, geo.size.width - 36)
            let cardSize = session.settings?.appearance.mediaCardSize
            let scale: CGFloat = cardSize == .large ? 1.15 : cardSize == .compact ? 0.85 : 1
            let count = AkaruLayoutMetrics.gridColumns(width: max(viewport, width), mediaCardScale: scale)
            let size = max(1, AkaruLayoutMetrics.gridCardWidth(width: width, columns: count))

            ScrollView {
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(size), spacing: AkaruTokens.gridGap), count: count), spacing: 16) {
                    ForEach(feed.cards, id: \.key) { card in
                        Cover(card: card, width: size, open: open)
                    }
                }
                .scrollTargetLayout()

                if feed.loading || feed.status == .loading {
                    ProgressView()
                } else if case .failed = feed.status {
                    Button("Couldn’t load this page. Retry", action: feed.more)
                } else if feed.cards.isEmpty {
                    ContentUnavailableView(feed.failure ?? "No titles found", systemImage: "film")
                } else if feed.status == .ready {
                    Button("Load more", action: feed.more)
                }
            }
            .onScrollTargetVisibilityChange(idType: TitleKey.self, threshold: 0.1, feed.viewport)
        }
    }
}
