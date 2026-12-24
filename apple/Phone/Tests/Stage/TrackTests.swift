import XCTest

extension StageTest {
  static let token = "stand-in.eyJleHAiOjQxMDI0NDQ4MDB9.signature"
  static let anime = "Fixture Anime"

  func openAccounts(file: StaticString = #filePath, line: UInt = #line) {
    go(to: "Settings", file: file, line: line)
    press("Accounts and sharing", file: file, line: line)
    press("Profiles and accounts, Manage", file: file, line: line)
    wait(for: "Media servers", file: file, line: line)
    rest(0.8)
  }

  func connectAniList(file: StaticString = #filePath, line: UInt = #line) {
    openAccounts(file: file, line: line)
    press("Paste a token instead", file: file, line: line)
    write(Self.token, in: "Token", file: file, line: line)
    keep("anilist token")
    press("Sign in", file: file, line: line)
    wait(for: "Sign out", file: file, line: line)
    waitUntilKeyboardLeaves(file: file, line: line)
    rest(0.6)
  }
}

final class TrackTests: StageTest {
  private var changes: [[String: Any]] {
    let names = ["SaveMediaListEntry", "UpdateMediaListEntryProgress"]

    return told("anilist", "/").filter { names.contains($0.body["operationName"] as? String ?? "") }
      .compactMap { $0.body["variables"] as? [String: Any] }
  }

  private func approve() {
    let pages = [app, XCUIApplication(bundleIdentifier: "com.apple.SafariViewService")]
    var link: XCUIElement?

    until("the page of AniList", seconds: 30) {
      link = pages.map { $0.links["Approve"].firstMatch }.first { $0.exists }
      return link != nil
    }
    rest(1)
    keep("anilist sheet")
    if let place = link?.frame { at(CGPoint(x: place.midX, y: place.midY)).tap() }
  }

  func testAniListIsConnectedInItsSheet() {
    begin()
    openAccounts()
    keep("accounts without anilist")
    press("Connect AniList")
    approve()
    until("the closed sheet", seconds: 30) { says("Sign out") }
    rest(1)
    keep("anilist connected")
    tell("anilist connected")
    checkUnderstood(by: "anilist", "strangers")
  }

  func testAListEntryIsEdited() {
    begin()
    connectAniList()
    go(to: "My lists")
    until("the entry") { !shown(Self.anime).isEmpty }
    rest(1)
    keep("my lists of anilist")
    hold(Self.anime)
    press("List options…")
    press("Edit list entry")
    wait(for: "Finish date")
    rest(0.8)
    keep("list editor of anilist")
    tell("list editor of anilist")
    write("2026-12-24", in: "Finish date")
    keep("list editor with a date")
    press("Save changes")
    until("the change on AniList") { !changes.isEmpty }
    waitUntilGone("Save changes")
    rest(0.6)
    keep("list after the change")

    let change = changes.first
    let finished = change?["completedAt"] as? [String: Any]

    XCTAssertEqual(change?["mediaId"] as? Int, 1)
    XCTAssertEqual(finished?["day"] as? Int, 24)
    checkUnderstood(by: "anilist", "strangers")
  }

  func testWatchingReachesEveryTracker() {
    wishes = ["--every-tracker"]
    begin(withServer: "Jellyfin")
    connectAniList()
    keep("every account")
    tell("every account")

    for tracker in ["MyAnimeList", "Trakt", "Simkl", "MDBList"] {
      reach(tracker)
    }

    openSeries()
    play(0)
    seek(to: 0.8)
    until("the next episode", seconds: 30) { !shown("Play now").isEmpty }
    press("Play now")
    until("the second episode", seconds: 30) {
      says(Self.episodes[1]) && (0.005...0.4).contains(progress)
    }
    leaveFilm()
    until("the change on AniList", seconds: 30) { !changes.isEmpty }

    for host in ["api.trakt.tv", "api.simkl.com", "api.mdblist.com"] {
      until("a change on \(host)", seconds: 30) {
        heard("trackers").contains { $0.host == host && $0.method != "GET" }
      }
    }

    XCTAssertEqual(changes.first?["mediaId"] as? Int, 1)
    XCTAssertEqual(changes.first?["progress"] as? Int, 1)
    checkUnderstood(by: "anilist", "trackers", "numbers", "jellyfin", "strangers")
  }
}
