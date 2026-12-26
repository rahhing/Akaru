import XCTest

final class PlayerTests: FingerTest {
  private let seconds = 120.0

  override var arguments: [String] {
    let film = Bundle(for: PlayerTests.self).path(forResource: "two-minutes", ofType: "mkv")

    return ["--offline", "--clip", film ?? "the film is missing"]
  }

  private var place: Double {
    let line = things.first { $0.name == "Seek" }

    return (line.flatMap { Double($0.value) } ?? -1) / 100 * seconds
  }

  private var lies: Bool { screen.width > screen.height }

  private var film: CGRect {
    let screen = screen
    let height = screen.width * 9 / 16
    let isFull = isTablet && !things.contains { $0.name == "Picture and sound" }
    let top = isFull ? (screen.height - height) / 2 : isTablet ? 32 : 62

    return lies ? screen : CGRect(x: 0, y: top, width: screen.width, height: height)
  }

  private var picture: CGRect {
    guard !lies else {
      return screen.insetBy(dx: screen.width * 0.2, dy: screen.height * 0.28)
    }

    return film.insetBy(dx: 20, dy: 20)
  }

  private func besideTheButtons(_ across: CGFloat) -> XCUICoordinate {
    let film = film
    let down = film.height * (lies ? 0.3 : 0.72)

    return at(CGPoint(x: film.minX + film.width * across, y: film.minY + down))
  }

  private func touchThePicture() {
    besideTheButtons(0.5).tap()
    rest(0.6)
  }

  private var resume: Thing? {
    things.last { $0.kind == .button && $0.name.hasPrefix("Resume episode") && !$0.frame.isEmpty }
  }

  private var hasTracks: Bool {
    things.contains { $0.name.hasPrefix("Subtitles, ") || $0.name.hasPrefix("Audio, ") }
  }

  private func play() {
    start()
    until("a film to go on with", seconds: 40) {
      if resume == nil, !shown("Resume").isEmpty {
        drag(from: at(0.8, 0.3), across: -screen.width * 0.6)
      }
      return resume != nil
    }
    if let resume { at(spot(of: resume)).tap() }
    until("the film", seconds: 30) {
      if shown("Seek").isEmpty { touchThePicture() }
      return place > 0.5
    }
  }

  private func waitUntilClosed(file: StaticString = #filePath, line: UInt = #line) {
    until("the page before", file: file, line: line) { shown("Seek").isEmpty && resume != nil }
  }

  private func closeTracks(file: StaticString = #filePath, line: UInt = #line) {
    if hasTracks { at(0.5, 0.2).tap() }
    until("the end of the tracks", file: file, line: line) { !hasTracks }
    rest(0.3)
  }

  private func at(_ across: CGFloat) -> XCUICoordinate {
    at(CGPoint(x: screen.width * across, y: picture.midY))
  }

  private func untilPlace(
    _ wanted: Double, within room: Double = 2.5, file: StaticString = #filePath,
    line: UInt = #line
  ) {
    until("second \(wanted)", file: file, line: line) {
      abs(placeNow(file: file, line: line) - wanted) < room
    }
  }

  private func pressControl(
    _ name: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    showControls(file: file, line: line)
    press(name, file: file, line: line)
  }

  private func openTracks(
    _ name: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    showControls(file: file, line: line)
    press(shown(name).isEmpty ? "Audio and subtitles" : name, file: file, line: line)
  }

  private func showControls(file: StaticString = #filePath, line: UInt = #line) {
    for _ in 0..<4 where shown("Seek").isEmpty {
      touchThePicture()
    }
    until("the controls", file: file, line: line) { !shown("Seek").isEmpty }
  }

  private func placeNow(file: StaticString = #filePath, line: UInt = #line) -> Double {
    var now = place

    for _ in 0..<4 where now < 0 {
      touchThePicture()
      now = place
    }
    XCTAssertGreaterThanOrEqual(now, 0, "the controls stay away", file: file, line: line)

    return now
  }

  func testAFilmPlaysPausesJumpsAndSeeks() {
    play()
    XCTAssertTrue(moves(in: picture), "the picture stands still")
    keep("player")
    pressControl("Pause")
    until("the pause") { !shown("Play").isEmpty }
    until("the picture to stand still", seconds: 5) { !moves(in: picture) }

    var wanted = placeNow() + 10

    pressControl("Forward 10 seconds")
    untilPlace(wanted)
    wanted += 10
    at(0.85).doubleTap()
    untilPlace(wanted)
    keep("player after two taps at the right")
    wanted -= 10
    at(0.15).doubleTap()
    untilPlace(wanted)
    wanted += 0.4 * 0.5 * seconds
    drag(from: besideTheButtons(0.25), across: screen.width * 0.5)
    untilPlace(wanted, within: 6)
    keep("player after a drag")
    pressControl("Play")
    until("the film to go on") { !shown("Pause").isEmpty }
    XCTAssertTrue(moves(in: picture), "the picture stands still")
    pressControl("Back")
    waitUntilClosed()
    rest(0.4)
    keep("player closed")
  }

  func testSubtitlesAndSoundTracksCanBeChosen() {
    play()
    openTracks("Subtitles")
    press("Subtitles, German SRT")
    until("German subtitles") { shown("Subtitles, German SRT").contains(where: \.isChosen) || !hasTracks }
    closeTracks()
    openTracks("Subtitles")
    until("German subtitles") { shown("Subtitles, German SRT").contains(where: \.isChosen) }
    rest(0.4)
    keep("player subtitles")
    closeTracks()
    openTracks("Audio")
    wait(for: "Japanese")
    rest(0.4)
    keep("player sound")
    tell("player sound")
  }

  func testAHeldFingerPlaysTwiceAsFast() {
    play()

    let from = placeNow()
    let began = Date()

    besideTheButtons(0.5).press(forDuration: 5)

    let speed = (placeNow() - from) / Date().timeIntervalSince(began)

    XCTAssertGreaterThan(speed, 1.3)
    rest(1)
    keep("player after holding")
  }

  func testPullingThePictureDownClosesThePlayer() throws {
    play()
    try XCTSkipIf(lies, "the player of the desktop closes with its button")
    until("the end of the controls") { shown("Seek").isEmpty }
    drag(from: at(0.3), down: 220)
    waitUntilClosed()
    rest(0.4)
    keep("player pulled away")
  }

  func testFullScreenAndTheControlsOverThePicture() throws {
    play()
    try XCTSkipIf(lies, "a film on its side fills the screen already")
    pressControl("Full screen")
    if !isTablet { until("the turn") { screen.width > screen.height } }
    until("the end of the controls") { shown("Pause").isEmpty }
    rest(0.4)
    keep("player full screen")
    XCTAssertTrue(moves(in: picture), "the picture stands still")
    at(0.5, 0.3).tap()
    wait(for: "Exit full screen")
    rest(0.4)
    keep("player full screen with controls")
    tell("player full screen with controls")
    press("Pause")
    until("the pause") { !shown("Play").isEmpty }
    rest(3)
    keep("player rests")
    tell("player rests")
    if shown("Exit full screen").isEmpty { at(0.5, 0.3).tap() }
    press("Exit full screen")
    until("the upright player") { screen.height > screen.width && !shown("Seek").isEmpty }
    rest(0.8)
    keep("player upright again")
    press("Back")
    waitUntilClosed()
  }

  func testTurningTheDeviceWhileAFilmPlays() {
    play()
    XCUIDevice.shared.orientation = .landscapeLeft
    until("the turn") { screen.width > screen.height }
    rest(1.5)
    keep("player on its side")
    XCTAssertTrue(moves(in: picture), "the picture stands still")
    until("the picture without controls") { shown("Seek").isEmpty }
    showControls()
    XCTAssertFalse(shown("Pause").isEmpty, "a touch paused the film")
    keep("player on its side with controls")
    tell("player on its side with controls")

    var before = placeNow()

    at(0.85).doubleTap()
    rest(0.5)
    XCTAssertGreaterThan(placeNow() - before, 9, "two taps did not jump")
    before = placeNow()
    drag(from: at(0.3), across: screen.width * 0.4)
    rest(0.5)
    XCTAssertGreaterThan(placeNow() - before, 15, "the drag did not seek")
    keep("player on its side after a drag")
    before = placeNow()

    let began = Date()

    at(0.25).press(forDuration: 4)

    let speed = (placeNow() - before) / Date().timeIntervalSince(began)

    XCTAssertGreaterThan(speed, 1.3, "holding did not play faster")
    showControls()
    press("Pause")
    until("the pause") { !shown("Play").isEmpty }
    rest(3)
    keep("player on its side at rest")
    XCUIDevice.shared.orientation = .portrait
    until("the way back") { screen.height > screen.width && !shown("Seek").isEmpty }
    rest(0.8)
    keep("player after turning back")
  }

  func testTheControlsAreLockedAndUnlocked() throws {
    try XCTSkipIf(isTablet, "the lock belongs to a phone on its side")
    play()
    XCUIDevice.shared.orientation = .landscapeLeft
    until("the turn") { screen.width > screen.height }
    rest(1.5)
    showControls()

    let before = placeNow()
    let began = Date()

    for _ in 0..<3 where !says("The controls are locked") {
      pressControl("Lock the controls")
      rest(0.5)
    }
    until("the end of the controls") { shown("Seek").isEmpty }
    rest(4)
    keep("player with locked controls")
    XCTAssertTrue(says("The controls are locked"))
    at(0.85).doubleTap()
    wait(for: "Unlock the controls")
    keep("player offers to unlock")
    XCTAssertTrue(shown("Seek").isEmpty, "a touch shows the locked controls")
    press("Unlock the controls")
    waitUntilGone("The controls are locked")
    XCTAssertLessThan(
      placeNow() - before, Date().timeIntervalSince(began) + 3, "a locked film jumped")
    XCTAssertTrue(moves(in: picture), "the picture stands still")
  }

  func testTheListOfEpisodes() {
    let next = "Episode 2, The First Signal"

    start("--route", "title")
    wait(for: "0 of 12 watched", seconds: 40)
    press("Play Episode 1, A Door Left Open")
    wait(for: "Pause", seconds: 20)
    pressControl("Pause")
    until("the pause") { !shown("Play").isEmpty }

    if !lies {
      wait(for: next)
      rest(0.6)
      keep("player episodes")
      tell("player episodes")
    }

    XCUIDevice.shared.orientation = .landscapeLeft
    until("the turn") { screen.width > screen.height }
    rest(1)
    if shown("Episodes").isEmpty { at(0.5, 0.3).tap() }
    press("Episodes")
    until("the list") { !shown(next).isEmpty }
    rest(0.6)
    keep("player episodes on its side")
    tell("player episodes on its side")
    press("Close the episode list")
    waitUntilGone(next)
  }

  func testLeavingTheAppPausesTheFilm() throws {
    try XCTSkipIf(hasSmallWindow, "the film goes on in a small window")
    play()
    XCUIDevice.shared.press(.home)
    _ = app.wait(for: .runningBackground, timeout: 10)
    rest(3)

    let left = place

    app.activate()
    until("the pause") { !shown("Play").isEmpty }
    rest(1)
    keep("player after coming back")
    XCTAssertFalse(look(at: picture).isDark, "the picture of the paused film is gone")
    XCTAssertFalse(moves(in: picture), "the film goes on by itself")
    XCTAssertGreaterThan(place, 0)
    XCTAssertTrue(left <= 0 || abs(place - left) < 3)
    press("Play")
    until("the film to go on") { !shown("Pause").isEmpty }
    XCTAssertTrue(moves(in: picture), "the picture stands still")
  }
}
