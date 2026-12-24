import XCTest

final class WindowTests: FingerTest {
  private let desk = XCUIApplication(bundleIdentifier: "com.apple.springboard")
  private let buttons = CGRect(x: 10, y: 10, width: 116, height: 44)

  private var window: CGRect { app.windows.firstMatch.frame }

  override func setUp() async throws {
    try await super.setUp()
    try XCTSkipUnless(isTablet, "a phone shows one app at a time")
  }

  override func at(_ point: CGPoint) -> XCUICoordinate {
    let corner = window.origin

    return spot(
      CGPoint(x: corner.x + point.x - screen.minX, y: corner.y + point.y - screen.minY))
  }

  override func at(_ across: CGFloat, _ down: CGFloat) -> XCUICoordinate {
    at(
      CGPoint(
        x: screen.minX + screen.width * across, y: screen.minY + screen.height * down))
  }

  private func spot(_ point: CGPoint) -> XCUICoordinate {
    desk.coordinate(withNormalizedOffset: .zero)
      .withOffset(CGVector(dx: point.x, dy: point.y))
  }

  private func pull(cornerTo end: CGPoint) {
    spot(CGPoint(x: window.maxX - 6, y: window.maxY - 6)).press(
      forDuration: 0.4, thenDragTo: spot(end), withVelocity: .slow, thenHoldForDuration: 0.4)
  }

  private func fill() {
    let corner = window.origin

    spot(CGPoint(x: corner.x + 41, y: corner.y + 32)).tap()
    rest(0.8)
    spot(CGPoint(x: corner.x + 103, y: corner.y + 32)).tap()
    until("the full window") { window.width == desk.frame.width }
  }

  private func look(at page: String) {
    rest(0.8)
    keep("window \(page)")
    tell("window \(page)")

    let covered = things.filter { thing in
      !thing.name.isEmpty && thing.frame.height < 200 && thing.frame.intersects(buttons)
    }

    XCTAssertTrue(covered.isEmpty, "\(page): the window covers \(covered.map(\.name))")
  }

  func testASmallWindowKeepsClearOfItsButtons() {
    start()
    wait(for: "Glass Harbor", seconds: 40)
    if window.width == desk.frame.width {
      pull(cornerTo: CGPoint(x: desk.frame.maxX - 380, y: desk.frame.maxY - 200))
      until("the small window") { window.width < 500 }
    }
    defer { fill() }

    look(at: "home")
    for (place, words) in [
      ("Libraries", "On this device"),
      ("Schedule", "Following"),
      ("My lists", "Watching"),
      ("Settings", "Look and feel"),
      ("Extensions", "Installed"),
    ] {
      go(to: place)
      wait(for: words)
      look(at: place)
    }
  }
}
