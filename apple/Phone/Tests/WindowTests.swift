import XCTest

final class WindowTests: FingerTest {
  private let desk = XCUIApplication(bundleIdentifier: "com.apple.springboard")
  private let buttons = CGRect(x: 10, y: 10, width: 116, height: 44)

  private var window: XCUIElement {
    let name = NSPredicate(format: "identifier BEGINSWITH 'card:app.akaru.mobile:'")

    return desk.otherElements.matching(name).firstMatch
  }

  private var isFull: Bool { screen.size == desk.windows.firstMatch.frame.size }

  override func setUp() async throws {
    try await super.setUp()
    try XCTSkipUnless(isTablet, "a phone shows one app at a time")
  }

  override func tearDown() async throws {
    if app.state == .runningForeground, !isFull { fill() }
    try await super.tearDown()
  }

  override func at(_ point: CGPoint) -> XCUICoordinate {
    window.coordinate(withNormalizedOffset: .zero)
      .withOffset(CGVector(dx: point.x - screen.minX, dy: point.y - screen.minY))
  }

  override func at(_ across: CGFloat, _ down: CGFloat) -> XCUICoordinate {
    window.coordinate(withNormalizedOffset: CGVector(dx: across, dy: down))
  }

  private func pull(to size: CGSize, until fits: (CGSize) -> Bool) {
    let corner = desk.otherElements["resize-grabber"].firstMatch

    for _ in 0..<6 where !fits(screen.size) {
      let share = isFull ? 1 : 0.5
      let across = (size.width - screen.width) * share
      let down = (size.height - screen.height) * share
      let isTurned = corner.frame.midX < screen.width / 2
      let start = corner.coordinate(
        withNormalizedOffset: CGVector(dx: isTurned ? 0.65 : 0.35, dy: 0.35))
      let end = start.withOffset(
        isTurned ? CGVector(dx: -down, dy: across) : CGVector(dx: across, dy: down))

      start.press(
        forDuration: 0.4, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.4)
      rest(1)
    }

    XCTAssertTrue(fits(screen.size), "the window stays at \(screen.size)")
  }

  private func fill() {
    desk.buttons["window-controls:app.akaru.mobile"].firstMatch.tap()
    desk.buttons["Zoom-button"].firstMatch.tap()
    until("the full window") { isFull }
  }

  private func look(at page: String) {
    rest(0.8)
    keep(page)
    tell(page)

    let covered = things.filter { thing in
      !thing.name.isEmpty && thing.frame.height < 200 && thing.frame.intersects(buttons)
    }

    XCTAssertTrue(covered.isEmpty, "\(page): the window covers \(covered.map(\.name))")
  }

  private func walk(
    through shape: String, of size: CGSize, until fits: (CGSize) -> Bool
  ) {
    start()
    wait(for: "Glass Harbor", seconds: 40)
    pull(to: size, until: fits)
    look(at: "\(shape) home")
    if !isLaid {
      showPlaces()
      look(at: "\(shape) places")
      at(CGPoint(x: screen.midX, y: 24)).tap()
      until("the end of the places") { shown("Akaru Link").isEmpty && isAt("Home") }
    }
    for (place, words) in [
      ("Libraries", "On this device"),
      ("Schedule", "Following"),
      ("My lists", "Watching"),
      ("Settings", "Look and feel"),
      ("Extensions", "Installed"),
    ] {
      go(to: place)
      wait(for: words)
      look(at: "\(shape) \(place)")
    }
  }

  func testASmallWindowKeepsClearOfItsButtons() {
    walk(through: "window", of: CGSize(width: 400, height: 720)) { size in
      size.width < 500 && size.height >= 600
    }
  }

  func testTheFirstFilmInASmallWindowKeepsClearOfItsButtons() throws {
    let film = Bundle(for: WindowTests.self).path(forResource: "two-minutes", ofType: "mkv")
    let clip = try XCTUnwrap(film)

    start()
    wait(for: "Glass Harbor", seconds: 40)
    pull(to: CGSize(width: 400, height: 720)) { $0.width < 500 && $0.height >= 600 }
    start("--clip", clip)
    wait(for: "Resume episode 2", seconds: 40)
    press("Resume episode 2")
    wait(for: "Pause", seconds: 20)
    look(at: "window film")
  }

  func testTheSmallestWindowKeepsClearOfItsButtons() {
    walk(through: "smallest window", of: CGSize(width: 200, height: 300)) { size in
      size.width < 400 && (size.width..<500).contains(size.height)
    }
  }

  func testAFlatWindowKeepsClearOfItsButtons() {
    walk(through: "flat window", of: CGSize(width: 780, height: 440)) { size in
      size.width > size.height && size.height < 500
    }
  }

  func testAWideWindowKeepsClearOfItsButtons() {
    walk(through: "wide window", of: CGSize(width: 780, height: 600)) { size in
      size.width >= 700 && (500..<700).contains(size.height)
    }
  }
}
