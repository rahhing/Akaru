import XCTest

final class StreamTests: StageTest {
  private func openSources() {
    press(starting("Choose source, "))
    wait(for: "Close sources")
    rest(1)
  }

  private func closeBesideTheSheet() {
    let covered = things.last { $0.name == "Play" && $0.kind == .button }
    let beside = isLaid ? at(0.03, 0.5) : covered.map { at(spot(of: $0)) }

    XCTAssertNotNil(beside)
    openSources()
    beside?.tap()
    waitUntilGone("Close sources")
  }

  private func choose(from tab: String, press button: String) {
    openSources()
    press(tab)
    until("a source under \(tab)", seconds: 30) { !shown(button).isEmpty }
    rest(1)
    keep("sources \(tab)")
    tell("sources \(tab)")
    if let first = topmost(button) { at(spot(of: first)).tap() }
    waitForFilm(after: 0.02)
    rest(0.6)
    keep("film \(tab)")
    pressControl("Back")
    until("the title page") {
      shown("Seek").isEmpty && things.contains { $0.name.hasPrefix("Choose source, ") }
    }
    rest(1)
  }

  func testAnEpisodePlaysFromEverySource() {
    begin()
    install("Harbour Streams", from: "streams")
    install("Harbour Releases", from: "releases")
    connectAniList()
    go(to: "Settings")
    press("Media sources")
    reach("Real-Debrid, Connect", across: isTablet ? 0.7 : 0.5)
    press("Real-Debrid, Connect")
    write("made-up-key", in: "API key")
    keep("debrid key")
    tell("debrid key")
    press("Connect")
    waitUntilKeyboardLeaves()
    until("the debrid account") { field("API key") == nil && shown("Real-Debrid, Connect").isEmpty }
    rest(1)
    keep("media sources")
    tell("media sources")
    go(to: "My lists")
    press(Self.anime)
    until("the title page") { things.contains { $0.name.hasPrefix("Choose source, ") } }
    rest(1)
    keep("title from anilist")
    tell("title from anilist")
    closeBesideTheSheet()
    XCTAssertTrue(things.contains { $0.name.hasPrefix("Choose source, ") })
    rest(0.6)
    choose(from: "Online", press: "Play")
    choose(from: "Torrent", press: "Play")
    choose(from: "Debrid", press: "Add and play")
    checkUnderstood(by: "debrid", "market", "strangers")
  }
}
