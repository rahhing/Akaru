import XCTest

final class PlexTests: StageTest {
  func testAnEpisodePlaysFromPlex() {
    begin(withServer: "Plex")
    keep("home from plex")
    openSeries()
    keep("series from plex")
    play(0)
    pause()
    press("Skip intro")
    until("the end of the opening") { progress > 0.28 }
    goOn()
    keep("film from plex")
    leaveFilm()

    var last: Heard?

    until("the report of the end") {
      last = heard("plex").last { $0.path == "/:/timeline" }
      return last?.query["state"] == "stopped"
    }

    XCTAssertEqual(last?.query["ratingKey"], "30")
    XCTAssertGreaterThan(Int(last?.query["time"] ?? "") ?? 0, 33_000)
    checkUnderstood(by: "plex", "strangers")
  }
}
