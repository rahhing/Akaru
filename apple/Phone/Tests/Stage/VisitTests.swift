import XCTest

final class VisitTests: StageTest {
  private let places = [
    "Libraries", "Discover", "Schedule", "My lists", "Downloads", "Manga", "Novels", "Music",
    "Extensions", "Match inbox", "Stats", "Settings",
  ]
  private let novels = [
    ("Web novels", ["The Midnight Atlas", "A Garden in Winter"]),
    ("Light novels", ["Harbour Nine After School", "My Neighbour Keeps a Lighthouse"]),
  ]

  private var askedAgain: Bool { heard("jellyfin").contains { $0.path.hasSuffix("/Resume") } }

  func testEveryPlaceOpensWithEveryService() {
    begin(withServer: "Jellyfin")
    install("Lantern Library", from: "lantern")
    install("Harbour Manga", from: "manga")
    install("Harbour Streams", from: "streams")
    connectAniList()

    for place in places {
      go(to: place)
      until("the page of \(place)") { isAt(place) }
      rest(2)
      keep("visit \(place)")
      tell("visit \(place)")
      XCTAssertFalse(says("Try again"), "\(place) failed")
    }

    go(to: "Novels")

    for (tab, titles) in novels {
      press(tab)
      for title in titles { wait(for: title) }
      rest(1)
      keep("visit \(tab)")
    }

    checkUnderstood(
      by: "jellyfin", "anilist", "market", "novels", "pages", "dubs", "numbers", "strangers")
  }

  func testTheBackSignOnATurnedTablet() throws {
    try XCTSkipUnless(isTablet, "a phone has this sign at the thumb")
    XCUIDevice.shared.orientation = .landscapeLeft
    begin(withServer: "Jellyfin")
    connectAniList()
    openSeries()
    keep("back sign of a title")
    press("Back")
    until("the library") { says("Library order") && !shown("Back").isEmpty }
    rest(0.8)
    keep("back sign of a library")
    press("Back")
    until("the libraries") { isAt("Libraries") && shown("Back").isEmpty }
    go(to: "Manga")
    press("Details")
    until("the page of a manga") { !shown("Back").isEmpty }
    rest(1)
    keep("back sign of a manga")
    press("Back")
    until("every manga") { isAt("Manga") && shown("Back").isEmpty }
  }

  func testAPageIsRefreshedByPullingItDown() {
    begin(withServer: "Jellyfin")
    rest(2)
    tellStage("forget")
    guard !isLaid else {
      press("More")
      press("Refresh this page")
      return until("a new answer") { askedAgain }
    }

    drag(from: at(0.5, 0.3), down: 70)
    rest(1.5)
    XCTAssertFalse(askedAgain, "a short pull refreshed the page")
    tellStage("slow/on")
    drag(from: at(0.5, 0.3), down: 200)
    keep("refreshing")
    tellStage("slow/off")
    until("a new answer") { askedAgain }
    rest(1.5)
    keep("refreshed")
    XCTAssertEqual(title()?.name, "Home")
    showPlaces()
    XCTAssertFalse(says("Refresh this page"))
  }
}
