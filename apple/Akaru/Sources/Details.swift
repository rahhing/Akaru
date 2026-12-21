import AkaruKit
import AkaruUI
import SwiftUI

extension AkaruKit.EpisodeCard {
    var playKey: TitleKey {
        for source in availability {
            if case let .serverItem(server, item, _) = source { return .server(server: server, item: item) }
        }

        return titleKey
    }

    var number: String {
        switch reference {
        case .main(let number): "Episode \(number)"
        case .special(let code): code
        case .creditless(_, let index): "Extra \(index)"
        case .movie: "Movie"
        }
    }
}

struct Details: View {
    @Environment(Session.self) private var session
    @Environment(\.akaruTheme) private var theme
    @State private var view: TitleView?
    @State private var seasons: [ServerSeason] = []
    @State private var season = 0
    @State private var actions: [ItemAction] = []
    @State private var failed = false
    @State private var retry = 0
    @State private var preparation: Task<Void, Never>?
    let card: Card

    private var current: Card { view?.card() ?? card }
    private var episodes: [AkaruKit.EpisodeCard] {
        seasons.indices.contains(season) ? seasons[season].episodes : view?.episodes() ?? []
    }

    var body: some View {
        GeometryReader { geo in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 18) {
                    banner(width: geo.size.width)

                    if let view {
                        VStack(alignment: .leading, spacing: 16) {
                            controls
                            if !view.overview().isEmpty {
                                Text(view.overview())
                                    .font(AkaruTypography.font(size: 15))
                                    .foregroundStyle(theme.foreground.opacity(0.7))
                                    .lineSpacing(4)
                            }

                            if !seasons.isEmpty {
                                ScrollView(.horizontal) {
                                    HStack {
                                        ForEach(seasons.indices, id: \.self) { i in
                                            AkaruButton(seasons[i].name, intent: season == i ? .white : .graySubtle, rounded: true) {
                                                season = i
                                            }
                                        }
                                    }
                                }
                            } else if current.kind != .movie && !episodes.isEmpty {
                                Text("Episodes").font(.title2.bold())
                            }
                        }
                        .padding(.horizontal, 18)

                        if current.kind != .movie {
                            ForEach(episodes, id: \.self) { episode in
                                EpisodeLine(episode: episode)
                                    .padding(.horizontal, 18)
                            }
                        }
                    } else if failed {
                        Button("Couldn’t load details. Retry") { retry += 1 }.padding()
                    } else {
                        ProgressView().frame(maxWidth: .infinity)
                    }
                }
                .padding(.bottom, 32)
            }
        }
        .background(theme.background)
        .onDisappear { preparation?.cancel() }
        .task(id: [retry, session.revision]) {
            failed = false

            do {
                if case .server = card.key {
                    let result = try await session.core.serverTitle(key: card.key)

                    guard !Task.isCancelled else { return }
                    view = result.title()
                    seasons = result.seasons()
                } else {
                    let result = await session.catalog.catalogTitle(for: card.key)

                    guard !Task.isCancelled else { return }

                    view = result
                }

                let available = try await session.catalog.itemActions(for: current.key)

                guard !Task.isCancelled else { return }

                actions = available
                failed = view == nil
            } catch {
                guard !Task.isCancelled else { return }

                failed = true
            }
        }
    }

    private func banner(width: CGFloat) -> some View {
        let compact = width < 600
        let layout = compact ? AnyLayout(VStackLayout(spacing: 10)) : AnyLayout(HStackLayout(spacing: 24))

        return ZStack {
            Art(request: current.banner) { image in
                Rectangle().fill(theme.paper)
                    .overlay { image?.resizable().scaledToFill() }
                    .clipped()
            }

            Color.black.opacity(0.7)

            layout {
                Art(request: current.poster) { image in
                    image?.resizable().scaledToFill()
                        .frame(width: compact ? 150 : 190, height: compact ? 200 : 265)
                        .clipShape(RoundedRectangle(cornerRadius: 10))
                }
                VStack(alignment: compact ? .center : .leading, spacing: 8) {
                    Text(current.title)
                        .font(AkaruTypography.font(size: compact ? 23 : 34, weight: .bold))
                        .multilineTextAlignment(compact ? .center : .leading)
                        .lineLimit(2)
                        .minimumScaleFactor(0.75)
                    Text(current.detail).font(.subheadline)
                }
                .foregroundStyle(.white)

                if !compact { Spacer() }
            }
            .padding(.horizontal, compact ? 18 : 40)
        }
        .frame(width: width, height: compact ? 320 : 360)
    }

    private var controls: some View {
        let watch = actions.first { item in
            switch item.action {
            case .markWatched, .markUnwatched: item.unavailable == nil
            default: false
            }
        }
        let playable = actions.contains { item in
            if case .play = item.action { return item.unavailable == nil }
            return false
        }
        let resume = current.progress
        let next = episodes.first { $0.reference == resume?.episode } ?? episodes.first

        return HStack {
            if playable || session.demo || next != nil {
                AkaruButton(session.demo ? "Play sample" : resume == nil ? "Play" : "Resume", icon: .play, intent: .white, size: .lg, rounded: true) {
                    let key = current.kind == .movie ? current.key : next?.playKey ?? current.key

                    preparation = Task { await session.play(key: key, title: current.title) }
                }
            }

            if let watch {
                let watched = watch.action == .markUnwatched(key: current.key)

                AkaruButton(watched ? "Mark unwatched" : "Mark watched", icon: .circleCheck, size: .lg, rounded: true) {
                    Task { await session.toggleWatched(current) }
                }
            }
        }
    }
}

struct EpisodeLine: View {
    @Environment(Session.self) private var session
    @Environment(\.akaruTheme) private var theme
    @State private var preparation: Task<Void, Never>?
    let episode: AkaruKit.EpisodeCard

    var body: some View {
        let content = session.settings?.interface.content
        let hide = content?.hideSpoilers == true

        Button {
            preparation = Task { await session.play(key: episode.playKey, title: episode.title) }
        } label: {
            HStack(spacing: 14) {
                Art(request: Artwork(key: episode.titleKey, path: episode.thumbnail, slot: .still)) { image in
                    Rectangle().fill(theme.subtle)
                        .frame(width: 120, height: 74)
                        .overlay {
                            if !hide || content?.hideSpoilerThumbnails != true { image?.resizable().scaledToFill() }
                        }
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                        .overlay { Image(systemName: "play.fill").foregroundStyle(.white).shadow(radius: 3) }
                }

                VStack(alignment: .leading, spacing: 4) {
                    Text(episode.number).font(.caption).foregroundStyle(theme.brand400)
                    if !hide || content?.hideSpoilerTitles != true {
                        Text(episode.title).font(.headline).lineLimit(2)
                    }
                    if !hide || content?.hideSpoilerDescriptions != true {
                        Text(episode.overview).font(.caption).lineLimit(2).foregroundStyle(theme.foreground.opacity(0.7))
                    }
                }
                Spacer(minLength: 0)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(episode.availability.isEmpty && !session.demo)
        .onDisappear { preparation?.cancel() }
    }
}
