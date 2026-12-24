import XCTest

final class SaveTests: StageTest {
  private var ring: Thing? {
    things.first { $0.name.hasSuffix("% · Open Downloads") && !$0.name.hasPrefix("0%") }
  }

  private var downloads: URL {
    home.appending(path: "Library/Application Support/Akaru/Downloads")
  }

  private func openSavedSeries() {
    let card = topmost("Delete saved copy")

    if let open = shown("Open").first {
      at(spot(of: open)).tap()
    } else if let card {
      at(CGPoint(x: screen.width * 0.4, y: card.frame.midY)).tap()
    }
    until("the title page") { shows(ending: " watched") }
    rest(1)
  }

  func testASavedEpisodePlaysWithoutTheServer() throws {
    begin(withServer: "Jellyfin")
    XCTAssertEqual(state()?.files, 4096)
    XCTAssertEqual(state()?.awake, false, "the screen stays on for nothing")
    openSeries()
    tellStage("slow/on")
    reach("Download episode")
    pressTopmost("Download episode")
    until("the ring") { ring != nil }
    keep("download ring")
    tell("download ring")
    if let ring { at(spot(of: ring)).tap() }
    wait(for: "Offline mode")
    rest(1)
    keep("download runs")
    tell("download runs")
    XCTAssertEqual(state()?.awake, true, "the screen goes off while a file arrives")
    tellStage("slow/off")
    pressTopmost("Saved")
    until("the saved episode", seconds: 40) { says("Delete saved copy") }
    rest(1)
    keep("download saved")
    tell("download saved")
    XCTAssertEqual(state()?.awake, false, "the screen stays on after the download")

    let marks = try downloads.resourceValues(forKeys: [.isExcludedFromBackupKey])

    XCTAssertEqual(marks.isExcludedFromBackup, true, "the downloads go into backups")
    press("Offline mode")
    wait(for: "Offline mode is on")
    rest(0.6)
    keep("offline mode")
    tellStage("close/jellyfin")
    tellStage("forget")
    openSavedSeries()
    keep("offline series")
    tell("offline series")
    play(0)
    waitForFilm(after: 0.03)
    rest(0.5)
    keep("offline film")
    leaveFilm()

    app.terminate()
    try moveHome()
    start()
    until("the bar of Home", seconds: 40) { title()?.name == "Home" }
    rest(1)
    go(to: "Downloads")
    pressTopmost("Saved")
    openSavedSeries()
    keep("offline series after the move")
    play(0)
    waitForFilm(after: 0.03)
    leaveFilm()
    XCTAssertEqual(heard("jellyfin").map(\.path), [], "the server was asked")
    checkUnderstood(by: "strangers")
  }
}
