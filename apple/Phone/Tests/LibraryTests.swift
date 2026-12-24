import XCTest

final class LibraryTests: FingerTest {
  func testALibraryIsSearched() {
    start("--route", "library")
    wait(for: "All titles", seconds: 40)
    write("orbit", in: "Search this library")
    waitUntilGone("Continue watching")
    keep("library search")
    press("Orbit of Ash")
    wait(for: "0 of 12 watched")
  }

  func testATurnedLibraryIsSearched() {
    start("--route", "library")
    wait(for: "All titles", seconds: 40)
    XCUIDevice.shared.orientation = .landscapeLeft
    until("the turn") { screen.width > screen.height }
    reach("Search this library")
    write("", in: "Search this library")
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

  func testALibraryAnswersAfterWritingOnItsSide() {
    start("--route", "library")
    wait(for: "All titles", seconds: 40)
    XCUIDevice.shared.orientation = .landscapeLeft
    until("the turn") { screen.width > screen.height }
    reach("Search this library")
    press("Search this library")
    waitForKeyboard()
    app.typeText("\n")
    waitUntilKeyboardLeaves()
    XCUIDevice.shared.orientation = .portrait
    until("the way back") { screen.height > screen.width }
    rest(1)

    let foot = screen.maxY - 180
    let cards = things.filter {
      $0.kind == .button && $0.frame.height > 120 && $0.frame.minY < foot
    }

    keep("library after writing on its side")
    if let lowest = cards.max(by: { spot(of: $0).y < spot(of: $1).y }) {
      XCTAssertGreaterThan(spot(of: lowest).y, screen.width, "no card is low enough")
      at(spot(of: lowest)).tap()
    }
    waitUntilGone("Search this library")
    rest(0.6)
    keep("title after writing on its side")
  }
}
