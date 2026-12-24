import XCTest

final class WatchTests: StageTest {
  private let outside = CGVector(dx: 0.5, dy: 0.2)

  private var isGerman: Bool { shown("Subtitles, German SRT").contains(where: \.isChosen) }

  private func openSubtitles() {
    pressControl("Subtitles", "Audio and subtitles")
    until("the subtitles") { !shown("Subtitles, German SRT").isEmpty }
    rest(0.7)
  }

  private func openSettings() {
    pressControl("Settings")
    until("the settings of the player") { things.contains { $0.name.hasPrefix("Speed ") } }
    rest(0.7)
  }

  private func closeMenu() {
    at(outside.dx, outside.dy).tap()
    until("the closed menu") { !things.contains { $0.name.hasPrefix("Subtitles, ") || $0.name.hasPrefix("Speed ") } }
    rest(0.4)
  }

  private func reports(_ path: String) -> [Heard] { told("jellyfin", "/Sessions/\(path)") }

  func testAnEpisodePlaysFromAServer() {
    begin(withServer: "Jellyfin")
    openSeries()
    keep("series")
    tell("series")
    play(0)
    rest(1)
    keep("film")
    tell("film")
    pause()
    press("Skip intro")
    until("the end of the opening") { progress > 0.28 }
    seek(to: 0.6)
    until("the new place") { abs(progress - 0.6) < 0.06 }
    goOn()
    openSubtitles()
    press("Subtitles, German SRT")
    until("German subtitles") { isGerman }
    keep("film subtitles")
    tell("film subtitles")
    closeMenu()

    if shown(name(of: 1)).isEmpty, !shown("Episodes").isEmpty { press("Episodes") }
    reach(name(of: 1))
    press(name(of: 1))
    until("the second episode", seconds: 30) {
      says(Self.episodes[1]) && (0.005...0.4).contains(progress)
    }
    rest(1)
    keep("second episode")
    tell("second episode")
    openSubtitles()
    XCTAssertTrue(isGerman, "the second episode lost the German subtitles")
    closeMenu()
    openSettings()
    keep("film settings")
    tell("film settings")

    for row in ["Picture in picture", "Save a picture of the video", "Shaders"] {
      XCTAssertFalse(says(row), "\(row) can't work here")
    }

    press("Speed 1×")
    wait(for: "1.5×")
    rest(0.7)
    keep("film speeds")
    tell("film speeds")
    press(starting("1.5×"))
    rest(0.7)

    let from = progress
    let began = Date()

    rest(4)

    let speed = (progress - from) * 120 / Date().timeIntervalSince(began)

    XCTAssertGreaterThan(speed, 1.25, "the film is not faster")
    openSettings()
    XCTAssertTrue(says("Speed 1.5×"))
    press(containing("Back to defaults"))
    rest(0.7)
    closeMenu()
    openSubtitles()
    until("the usual subtitles") { !isGerman }
    closeMenu()
    leaveFilm()
    keep("series after two episodes")
    until("both reports of the end") { reports("Playing/Stopped").count == 2 }

    let started = reports("Playing").compactMap { $0.body["ItemId"] as? String }
    let places = reports("Playing/Stopped").compactMap { $0.body["PositionTicks"] as? Int }

    XCTAssertEqual(started, ["episode-0", "episode-1"])
    XCTAssertGreaterThan(places.first ?? 0, 600_000_000)
    checkUnderstood(by: "jellyfin", "strangers")
  }

  private func choose(look: String) {
    let isChosen = {
      self.things.contains {
        $0.name == look && $0.isChosen || $0.name == "Controls" && $0.value == look
      }
    }

    go(to: "Settings")
    press("Playback")
    wait(for: "Player look")
    rest(0.6)
    if shown(look).isEmpty { press("Controls") }
    press(look)
    until("the look \(look)", seconds: 5, isChosen)
    rest(0.4)
    keep("look \(look)")
    if !isTablet { press("Back") }
  }

  private func turn(_ side: UIDeviceOrientation) {
    XCUIDevice.shared.orientation = side
    until("the turn") { lies == side.isLandscape }
    rest(1.2)
  }

  private func checkThatTheControlsAnswer() {
    let isShown = { !self.shown("Seek").isEmpty }

    until("the controls to fade") { !isShown() }
    at(0.5, 0.2).tap()
    until("the controls", seconds: 2, isShown)
    at(0.5, 0.2).tap()
    until("the bare film", seconds: 2) { !isShown() }
    at(0.5, 0.2).tap()
    until("the controls again", seconds: 2, isShown)

    if let line = find("Seek") {
      at(CGPoint(x: line.frame.minX + line.frame.width * 0.5, y: line.frame.midY))
        .press(forDuration: 5)
    }
    XCTAssertTrue(isShown(), "the controls left the finger alone")
    until("the place under the finger") { abs(progress - 0.5) < 0.06 }
    until("the controls to fade again") { !isShown() }
  }

  func testEveryLookOfThePlayerOnItsSide() {
    begin(withServer: "Jellyfin")

    for look in ["Islands", "Floating", "Big type"] {
      choose(look: look)
      openSeries()
      play(0)
      turn(.landscapeLeft)
      checkThatTheControlsAnswer()
      seek(to: 0.05)
      until("the start") { progress < 0.2 }
      pause()
      rest(0.4)
      keep("player on its side \(look)")
      tell("player on its side \(look)")

      let place = progress

      pressControl("Forward 10 seconds")
      until("the jump") { progress > place + 0.06 }
      goOn()
      pressControl("Episodes")

      let third = starting(name(of: 2))

      rest(0.7)
      keep("player on its side \(look) with episodes")
      press(third)
      until("the third episode", seconds: 30) {
        showControls()
        return says(Self.episodes[2]) && (0.005...0.3).contains(progress)
      }
      seek(to: 0.87)
      until("the next episode") { !shown("Play now").isEmpty }
      rest(0.5)
      keep("player on its side \(look) before the next episode")
      press("Play now")
      until("the fourth episode", seconds: 30) {
        showControls()
        return says(Self.episodes[3]) && (0.005...0.3).contains(progress)
      }
      turn(.portrait)
      leaveFilm()
      press("Back")
      press("Back")
    }

    checkUnderstood(by: "jellyfin", "strangers")
  }

  func testAnEpisodePlaysFromEmby() {
    begin(withServer: "Emby")
    openSeries()
    play(0)
    pause()
    goOn()
    keep("film from emby")
    leaveFilm()
    until("the report of the end") { !told("emby", "/Sessions/Playing/Stopped").isEmpty }

    let stopped = told("emby", "/Sessions/Playing/Stopped")

    XCTAssertEqual(stopped.compactMap { $0.body["ItemId"] as? String }, ["episode-0"])
    checkUnderstood(by: "emby", "strangers")
  }

  func testACallAndMissingHeadphonesPauseTheFilm() {
    begin(withServer: "Jellyfin")
    openSeries()
    play(0)

    let playing = state()

    XCTAssertEqual(playing?.awake, true, "the screen goes off during a film")
    XCTAssertEqual(playing?.artist, "\(Self.series) · S1 E1")
    announce("call")
    showControls()
    until("the pause during a call") { !shown("Play").isEmpty }
    rest(1)

    let place = progress

    rest(2)
    showControls()
    XCTAssertEqual(progress, place, accuracy: 0.005)
    XCTAssertEqual(state()?.awake, false, "a film that stands still keeps the screen on")
    announce("hang-up")
    showControls()
    until("the film after the call") { !shown("Pause").isEmpty }
    until("the film to move") { progress > place + 0.01 }
    announce("unplug")
    showControls()
    until("the pause without headphones") { !shown("Play").isEmpty }
    keep("film without headphones")
    goOn()
    leaveFilm()
    until("a screen that may go off") { state()?.awake == false }
    XCTAssertEqual(state()?.title, "")
  }

  func testLeavingTheAppPausesTheFilm() {
    begin(withServer: "Jellyfin")
    openSeries()
    play(0)
    seek(to: 0.5)
    until("the new place") { abs(progress - 0.5) < 0.06 }
    XCUIDevice.shared.press(.home)
    XCTAssertTrue(app.wait(for: .runningBackground, timeout: 10) || app.state == .runningBackgroundSuspended)

    let left = Date()

    rest(8)
    app.activate()
    showControls()
    until("the pause") { !shown("Play").isEmpty }
    keep("film after coming back")

    let place = progress

    XCTAssertLessThan(abs(place - 0.5), 0.09, "the film went on for \(Date().timeIntervalSince(left)) s")
    rest(2)
    showControls()
    XCTAssertEqual(progress, place, accuracy: 0.005)
    goOn()
    until("the film to move") { progress > place + 0.01 }
    leaveFilm()
  }
}
