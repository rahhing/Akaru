import XCTest

final class BrowseTests: StageTest {
  private let related = "Lanterns at Low Tide"
  private let popularSeries = "Night Shift at Pier Four"
  private let popularFilm = "The Salt Road"
  private let hero = "Isa Holm"
  private let link = "https://video.example/watch/42"

  func testTheSeasonsAnswer() { turnTheSeasons(of: "Jellyfin") }

  func testTheSeasonsOfPlexAnswer() { turnTheSeasons(of: "Plex") }

  private func turnTheSeasons(of server: String) {
    tellStage("season")
    begin(withServer: server)
    openSeries()
    press(starting("Season 2"))
    wait(for: "The Tide Returns")
    until("the end of the first season") { !says(Self.episodes[0]) }
    rest(0.8)
    keep("second season of \(server)")
    tell("second season of \(server)")
    press(starting("Season 1"))
    wait(for: Self.episodes[0])
    rest(0.8)
    keep("first season of \(server)")
    checkUnderstood(by: server.lowercased(), "strangers")
  }

  func testTheFeedsOpen() {
    begin()
    connectAniList()
    go(to: "Home")
    wait(for: "Connect a media server")
    rest(1.5)
    keep("home with anilist")
    tell("home with anilist")
    XCTAssertFalse(says("Connect AniList"))
    go(to: "Schedule")
    press("Popular")
    wait(for: popularSeries)
    wait(for: popularFilm)
    rest(1)
    keep("schedule of popular titles")
    tell("schedule of popular titles")
    press("Following")
    wait(for: Self.anime)
    rest(1)
    keep("schedule of followed titles")
    tell("schedule of followed titles")
    press(containing(Self.anime))
    wait(for: "Related")
    rest(1)
    press("Related")
    wait(for: related)
    rest(1)
    keep("related titles")
    press("Characters")
    wait(for: hero)
    rest(1)
    keep("characters")
    tell("characters")
    leaveTitle()
    go(to: "Discover")
    wait(for: related)
    rest(1.5)
    keep("discover")
    tell("discover")
    pressOnThePage("Manga")
    until("the manga") { shown("Manga").contains(where: \.isChosen) }
    rest(1.5)
    keep("discover manga")
    pressOnThePage("Anime")
    until("the anime") { shown("Anime").contains(where: \.isChosen) && says(related) }
    rest(1)
    press(containing(related))
    wait(for: "Episodes")
    rest(1)
    keep("title from discover")
    checkUnderstood(by: "anilist", "dubs", "popular", "strangers")
  }

  func testAPastedLinkOpensSafari() {
    let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")

    begin()
    press("Search")
    write(link, in: "Search")
    wait(for: "Open in browser")
    wait(for: "Akaru can’t play web links on this device.")
    rest(1)
    keep("pasted link")
    tell("pasted link")
    press("Open in browser")

    let opened = safari.wait(for: .runningForeground, timeout: 15)

    rest(2)
    keep("safari with the link")
    safari.terminate()
    app.activate()
    XCTAssertTrue(opened, "Safari did not open")
    until("Akaru again") { title() != nil || says("Search") }
    checkUnderstood(by: "strangers")
  }
}
