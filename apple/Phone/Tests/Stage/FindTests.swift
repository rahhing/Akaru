import XCTest

final class FindTests: StageTest {
  private let film = "Signal Over the Sound"

  func testAFilmIsFound() {
    begin(withServer: "Jellyfin")
    press("Search")
    rest(1)
    keep("spotlight with a server")
    press("Advanced search")
    until("the page to search") { !shown(isLaid ? "Back to Search" : "Filters").isEmpty }
    rest(0.8)
    write("signal", in: "Any title")
    wait(for: film)
    rest(1)
    keep("search results")
    tell("search results")
    if isLaid {
      app.typeText("\n")
      waitUntilKeyboardLeaves()
    } else {
      press("Filters")
      wait(for: "Close filters")
      waitUntilKeyboardLeaves()
      rest(0.8)
      keep("search filters")
      tell("search filters")
      press("Close filters")
      waitUntilGone("Close filters")
    }
    rest(0.6)
    press(containing(film))
    wait(for: "2024")
    until("the title page") { !shown("Resume").isEmpty }
    rest(1)
    keep("found film")
    checkUnderstood(by: "jellyfin", "strangers")
  }

  func testSpoilersStayHidden() {
    begin(withServer: "Jellyfin")
    go(to: "Settings")
    press("Look and feel")
    reach("Hide spoilers", across: isTablet ? 0.7 : 0.5) { $0.kind == .switch }
    press("Hide spoilers")
    until("the switch") { shown("Hide spoilers").contains(where: \.isChosen) }
    openSeries(showing: "Play Episode 2, spoilers hidden")
    reach("Play Episode 2, spoilers hidden")
    rest(0.6)
    keep("hidden spoilers")
    tell("hidden spoilers")
    XCTAssertFalse(says(Self.episodes[1]), "the name of the second episode is told")
  }
}
