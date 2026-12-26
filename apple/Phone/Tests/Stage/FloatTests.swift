import XCTest

final class FloatTests: StageTest {
  private let board = XCUIApplication(bundleIdentifier: "com.apple.springboard")
  private let notice = "Playing in the small window"

  override func setUp() async throws {
    try XCTSkipUnless(hasSmallWindow, "the system has no small window here")
    try await super.setUp()
  }

  private var video: XCUIElement { board.descendants(matching: .any)["Video"].firstMatch }

  private func isMoving(_ small: CGRect) -> Bool {
    let board = board.frame.size
    let isTurned = small.height > small.width

    guard isTurned else { return moves(in: small, of: board) }

    let whole = CGSize(
      width: max(board.width, board.height), height: min(board.width, board.height))
    let frame = CGRect(
      x: small.minY, y: whole.height - small.maxX, width: small.height, height: small.width)

    return moves(in: frame, of: whole)
  }

  private var small: CGRect? {
    guard video.exists, let frame = try? video.snapshot().frame, frame.width > 60 else {
      return nil
    }

    return frame
  }

  private func waitForSmall(file: StaticString = #filePath, line: UInt = #line) -> CGRect {
    var frame: CGRect?

    until("the small window", file: file, line: line) {
      let before = frame

      frame = small
      return frame != nil && frame == before
    }

    return frame ?? .zero
  }

  private func waitUntilSmallIsGone(file: StaticString = #filePath, line: UInt = #line) {
    until("the end of the small window", file: file, line: line) { small == nil }
  }

  private func checkThatSmallMoves(file: StaticString = #filePath, line: UInt = #line) {
    let frame = waitForSmall(file: file, line: line)

    XCTAssertTrue(
      isMoving(frame), "the small film at \(frame) stands still", file: file, line: line)
  }

  private func moveSmallToTheFoot(file: StaticString = #filePath, line: UInt = #line) {
    let screen = screen
    let frame = waitForSmall(file: file, line: line)

    drag(
      from: at(CGPoint(x: frame.midX, y: frame.midY)), across: screen.width * 0.25 - frame.midX,
      down: screen.height * 0.85 - frame.midY)
    until("the small window at the foot", file: file, line: line) {
      waitForSmall(file: file, line: line).minY > screen.midY
    }
  }

  private func offers(_ sign: String) -> Bool {
    let button = board.buttons[sign].firstMatch

    return button.exists && button.isHittable
  }

  private func waitForSmall(
    sign: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    until("\(sign) of the small window", file: file, line: line) {
      if offers(sign) { return true }
      if small != nil {
        video.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25)).tap()
        rest(0.5)
      }
      return offers(sign)
    }
  }

  private func pressSmall(
    _ sign: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    waitForSmall(sign: sign, file: file, line: line)
    board.buttons[sign].firstMatch.tap()
  }

  private var isOnHomeScreen: Bool { board.icons["Safari"].firstMatch.isHittable }

  private func leave(file: StaticString = #filePath, line: UInt = #line) {
    XCUIDevice.shared.press(.home)
    until("the Home Screen", file: file, line: line) { isOnHomeScreen }
  }

  private func waitForFilmInAkaru(file: StaticString = #filePath, line: UInt = #line) {
    until("Akaru", file: file, line: line) { !isOnHomeScreen && app.state == .runningForeground }
    waitUntilSmallIsGone(file: file, line: line)
    rest(0.8)
    showControls(file: file, line: line)
    XCTAssertFalse(says(notice), "the page still says that the film is away", file: file, line: line)
  }

  private func watch(_ episode: Int, at share: Double) {
    play(episode)
    seek(to: share)
    until("the new place") { abs(progress - share) < 0.06 }
    showControls()
    if shown("Pause").isEmpty { goOn() }
  }

  private func checkThePicture(moves isMoving: Bool, line: UInt = #line) {
    let screen = screen
    let frame = CGRect(
      x: screen.width * 0.2, y: 60, width: screen.width * 0.6, height: screen.width * 0.3)

    XCTAssertFalse(look(at: frame).isDark, "the film has no picture", line: line)
    XCTAssertEqual(moves(in: frame), isMoving, "the picture moves: \(!isMoving)", line: line)
  }

  func testTheFilmGoesOnInASmallWindow() {
    begin(withServer: "Jellyfin")
    openSeries()
    watch(0, at: 0.3)
    leave()
    _ = waitForSmall()
    rest(1)
    keep("film in the small window")
    checkThatSmallMoves()
    pressSmall("Pause")
    waitForSmall(sign: "Play")
    keep("small window at rest")
    XCTAssertEqual(state()?.rate, 0)
    pressSmall("Play")
    waitForSmall(sign: "Pause")
    pressSmall("Skip forward 10 seconds")
    rest(1)
    pressSmall("Restore fullscreen")
    waitForFilmInAkaru()
    until("the film to go on") { !shown("Pause").isEmpty }
    XCTAssertGreaterThan(progress, 0.38)
    keep("film back from the small window")
    checkThePicture(moves: true)

    leave()
    _ = waitForSmall()
    rest(1)
    app.activate()
    waitForFilmInAkaru()
    until("the film to go on") { !shown("Pause").isEmpty }
    checkThePicture(moves: true)

    leave()
    _ = waitForSmall()
    rest(1)
    pressSmall("Close Picture in Picture")
    waitUntilSmallIsGone()
    XCTAssertEqual(state()?.rate, 0)
    app.activate()
    waitForFilmInAkaru()
    until("the pause") { !shown("Play").isEmpty }
    keep("film after the cross")
    checkThePicture(moves: false)

    leave()
    rest(2)
    XCTAssertNil(small, "a film that rests went into a small window")
    app.activate()
    waitForFilmInAkaru()
    goOn()
    checkThePicture(moves: true)
    leaveFilm()
    checkUnderstood(by: "jellyfin", "strangers")
  }

  func testTheFilmGoesIntoASmallWindowOverAkaru() {
    begin(withServer: "Jellyfin")
    choose("Small window when you leave Akaru", on: false)
    openSeries()
    watch(0, at: 0.3)
    pressControl("Picture in picture")
    wait(for: notice)
    rest(1)
    checkThatSmallMoves()
    waitForSmall(sign: "Pause")
    keep("small window over Akaru")
    tell("small window over Akaru")
    press("Watch here")
    waitForFilmInAkaru()
    checkThePicture(moves: true)

    pressControl("Picture in picture")
    _ = waitForSmall()
    rest(1)
    leave()
    rest(1)
    checkThatSmallMoves()
    app.activate()
    waitForFilmInAkaru()

    pressControl("Picture in picture")
    _ = waitForSmall()
    rest(1)
    moveSmallToTheFoot()
    press("Restore video")
    waitForFilmInAkaru()
    checkThePicture(moves: true)
    leaveFilm()
  }

  func testTheSmallWindowGoesOnAndClosesAtTheLastEpisode() {
    let last = Self.episodes.count - 1

    begin(withServer: "Jellyfin")
    choose("Play the next episode automatically", on: true)
    openSeries()
    watch(last - 1, at: 0.8)
    leave()
    _ = waitForSmall()
    until("the last episode", seconds: 60) {
      told("jellyfin", "/Sessions/Playing").contains {
        $0.body["ItemId"] as? String == "episode-\(last)"
      }
    }
    rest(3)
    keep("next episode in the small window")
    checkThatSmallMoves()
    pressSmall("Restore fullscreen")
    waitForFilmInAkaru()
    waitForNext(last)
    keep("next episode back in Akaru")
    seek(to: 0.86)
    until("the new place") { abs(progress - 0.86) < 0.06 }
    leave()
    _ = waitForSmall()
    until("the end of the small window after the last episode", seconds: 40) { small == nil }
    XCTAssertTrue(isOnHomeScreen, "Akaru came to the front by itself")
    keep("no small window after the last episode")
    app.activate()
    waitForFilmInAkaru()
    keep("last episode at its end")
    XCTAssertGreaterThan(progress, 0.97)

    let frame = CGRect(x: 160, y: 60, width: screen.width - 320, height: 240)

    XCTAssertFalse(look(at: frame).isDark, "the film has no picture after its end")
    seek(to: 0.2)
    goOn()
    leave()
    _ = waitForSmall()
    rest(1)
    checkThatSmallMoves()
    app.activate()
    waitForFilmInAkaru()
    checkThePicture(moves: true)
    leaveFilm()
    checkUnderstood(by: "jellyfin", "strangers")
  }
}
