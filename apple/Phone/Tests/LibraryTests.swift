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
}
