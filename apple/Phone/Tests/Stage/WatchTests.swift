import XCTest

final class WatchTests: StageTest {
  private let outside = CGVector(dx: 0.5, dy: 0.2)

  private var isGerman: Bool { shown("Subtitles, German SRT").contains(where: \.isChosen) }

  private func openSubtitles() {
    pressControl("Subtitles", "Audio and subtitles")
    until("the subtitles") { !shown("Subtitles, German SRT").isEmpty }
    rest(0.7)
  }

  private var isJapanese: Bool {
    things.contains { $0.name.hasPrefix("Audio, Japanese") && $0.isChosen }
  }

  private func openSound() {
    pressControl("Audio", "Audio and subtitles")
    until("the sound tracks") { things.contains { $0.name.hasPrefix("Audio, Japanese") } }
    rest(0.7)
  }

  private func openSettings() {
    pressControl("Settings")
    until("the settings of the player") { things.contains { $0.name.hasPrefix("Speed ") } }
    rest(0.7)
  }

  private func closeMenu() {
    at(outside.dx, outside.dy).tap()
    until("the closed menu") {
      !things.contains { thing in
        ["Subtitles, ", "Audio, ", "Speed "].contains { thing.name.hasPrefix($0) }
      }
    }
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
    openSound()
    XCTAssertFalse(isJapanese)
    press(starting("Audio, Japanese"))
    until("the Japanese sound") { isJapanese }
    keep("film sound tracks")
    tell("film sound tracks")
    closeMenu()

    if shown(name(of: 1)).isEmpty, !shown("Episodes").isEmpty { press("Episodes") }
    reach(name(of: 1))
    press(name(of: 1))
    waitForNext(1)
    rest(1)
    keep("second episode")
    tell("second episode")
    openSubtitles()
    XCTAssertTrue(isGerman, "the second episode lost the German subtitles")
    closeMenu()
    openSound()
    XCTAssertTrue(isJapanese, "the second episode lost the Japanese sound")
    closeMenu()
    showControls()
    XCTAssertEqual(says("Picture in picture"), hasSmallWindow)
    openSettings()
    keep("film settings")
    tell("film settings")

    for row in ["Save a picture of the video", "Shaders"] {
      XCTAssertFalse(says(row), "\(row) can't work here")
    }

    press("Speed 1×")
    wait(for: "1.5×")
    rest(0.7)
    keep("film speeds")
    tell("film speeds")
    press(starting("1.5×"))
    rest(0.7)
    showControls()

    let from = progress
    let began = Date()

    rest(4)
    showControls()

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
    let sounds = reports("Playing/Stopped").compactMap { $0.body["AudioStreamIndex"] as? Int }

    XCTAssertEqual(started, ["episode-0", "episode-1"])
    XCTAssertGreaterThan(places.first ?? 0, 600_000_000)
    XCTAssertEqual(sounds.first, 1)
    checkUnderstood(by: "jellyfin", "strangers")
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
      waitForNext(2)
      seek(to: 0.87)
      until("the next episode") { !shown("Play now").isEmpty }
      rest(0.5)
      keep("player on its side \(look) before the next episode")
      press("Play now")
      waitForNext(3)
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
    XCTAssertEqual(playing?.jumps, true, "the lock screen can't go ten seconds on")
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

  private func checkThatNoButtonCovers(_ message: String, line: UInt = #line) {
    guard let words = shown(message).first?.frame else {
      return XCTFail("\(message) is out of sight", line: line)
    }

    for sign in ["Play", "Pause", "Back 10 seconds", "Forward 10 seconds"] {
      for button in shown(sign) {
        XCTAssertFalse(button.frame.intersects(words), "\(sign) covers \(message)", line: line)
      }
    }
  }

  func testAFilmThatBreaksOffGoesOnWhereItWas() {
    breakOff(by: "close/jellyfin", until: "open/jellyfin", saying: "The server didn’t send the film")
  }

  func testAFilmGoesOnAfterItsServerWasOutOfReach() {
    breakOff(by: "dead/on", until: "dead/off", saying: "Can’t reach the server")
  }

  private func breakOff(by leaving: String, until returning: String, saying reason: String) {
    let place = 0.8
    let question = "Why won’t this play?"

    begin(withServer: "Jellyfin")
    openSeries()
    tellStage("slow/on")
    play(0)
    tellStage(leaving)
    seek(to: place)
    wait(for: "Reconnecting…", seconds: 60)
    showControls()
    checkThatNoButtonCovers("Reconnecting…")
    keep("film reconnecting")
    wait(for: question, seconds: 40)
    rest(0.7)
    keep("film broken off")
    tell("film broken off")
    XCTAssertTrue(says(reason))
    tellStage("slow/off")
    tellStage(returning)
    press("Try again")
    waitUntilGone(question)
    until("the film at its place", seconds: 30) {
      showControls()
      return abs(progress - place) < 0.06
    }
    keep("film after trying again")

    let from = progress

    rest(3)
    showControls()
    XCTAssertGreaterThan(progress, from, "the film stands still")
    leaveFilm()
  }

  func testLeavingTheAppPausesTheFilm() {
    begin(withServer: "Jellyfin")
    if hasSmallWindow { choose("Small window when you leave Akaru", on: false) }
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
    rest(1)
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
