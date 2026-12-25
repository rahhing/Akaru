import XCTest

final class LibraryTests: FingerTest {
  private let search = "Search this library"

  func testALibraryIsSearched() {
    start("--route", "library")
    wait(for: "All titles", seconds: 40)
    write("orbit", in: search)
    waitUntilGone("Continue watching")
    keep("library search")
    press("Orbit of Ash")
    wait(for: "0 of 12 watched")
  }

  func testATurnedLibraryIsSearched() {
    start("--route", "library")
    wait(for: "All titles", seconds: 40)
    turn(to: .landscapeLeft)
    reach(search)
    press(search)
    waitForKeyboard()
    rest(1)
    app.typeText("orbit")
    waitUntilGone("Continue watching")
    rest(0.6)
    keep("library search side")
    XCTAssertFalse(shown("Orbit of Ash").isEmpty, "the keyboard hides the results")
    app.typeText("\n")
    waitUntilKeyboardLeaves()
    rest(0.6)
    keep("library search side without the keyboard")
    press("Orbit of Ash")
    wait(for: "0 of 12 watched")
  }

  func testATapAtTheClockLeadsToTheTop() {
    start("--route", "library")
    wait(for: "All titles", seconds: 40)
    for _ in 0..<3 { drag(from: at(0.5, 0.7), down: -screen.height * 0.4) }
    rest(1.5)
    XCTAssertTrue(shown(search).isEmpty, "the page did not move")
    keep("library further down")
    at(CGPoint(x: isTablet ? 40 : 60, y: isTablet ? 12 : 36)).tap()
    until("the top of the page") { !shown(search).isEmpty }
    rest(0.6)
    keep("library after a tap at the clock")
  }

  private func turn(to orientation: UIDeviceOrientation) {
    XCUIDevice.shared.orientation = orientation
    until("the turn") { (screen.width > screen.height) == orientation.isLandscape }
    rest(1)
  }

  private func openTheLowestCard() {
    let foot = screen.maxY - 180
    let cards = things.filter {
      $0.kind == .button && $0.frame.height > 120 && $0.frame.minY < foot
    }

    keep("library after writing on its side")
    if let lowest = cards.max(by: { spot(of: $0).y < spot(of: $1).y }) {
      XCTAssertGreaterThan(spot(of: lowest).y, screen.width, "no card is low enough")
      at(spot(of: lowest)).tap()
    }
    waitUntilGone(search)
    rest(0.6)
    keep("title after writing on its side")
  }

  func testALibraryAnswersAfterWritingOnItsSide() {
    start("--route", "library")
    wait(for: "All titles", seconds: 40)
    turn(to: .landscapeLeft)
    reach(search)
    press(search)
    waitForKeyboard()
    app.typeText("\n")
    waitUntilKeyboardLeaves()
    turn(to: .portrait)
    openTheLowestCard()
  }

  private func goOnWriting(
    _ letters: String, after orientation: UIDeviceOrientation, so text: String
  ) {
    let place = orientation.isLandscape ? "on the side" : "upright"

    turn(to: orientation)
    waitForKeyboard()
    app.typeText(letters)
    until("\(text) above the keyboard \(place)") {
      guard let field = field(search), let keys = keyboard else { return false }

      return field.value == text && field.frame.minY > screen.minY
        && field.frame.maxY < keys.minY + 1
    }
    rest(0.6)
    keep("writing \(text) \(place)")
  }

  func testWritingGoesOnWhileTheDeviceIsTurned() {
    start("--route", "library")
    wait(for: "All titles", seconds: 40)
    write("o", in: search)
    goOnWriting("r", after: .landscapeLeft, so: "or")
    goOnWriting("b", after: .portrait, so: "orb")
    goOnWriting("it", after: .landscapeLeft, so: "orbit")
    app.typeText("\n")
    waitUntilKeyboardLeaves()
    rest(0.6)
    press("Orbit of Ash")
    wait(for: "0 of 12 watched")
  }

  func testWritingOnTheSideGoesOnUpright() {
    start("--route", "library")
    wait(for: "All titles", seconds: 40)
    turn(to: .landscapeLeft)
    reach(search)
    write("o", in: search)
    goOnWriting("r", after: .portrait, so: "or")
    goOnWriting("b", after: .landscapeLeft, so: "orb")
    goOnWriting("i", after: .portrait, so: "orbi")
    app.typeText("\n")
    waitUntilKeyboardLeaves()
    rest(0.6)
    openTheLowestCard()
  }
}
