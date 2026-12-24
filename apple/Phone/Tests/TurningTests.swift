import XCTest

final class TurningTests: FingerTest {
  private func turn(_ pages: [(String, String)]) {
    for (route, words) in pages {
      XCUIDevice.shared.orientation = .portrait
      start("--route", route)
      wait(for: words, seconds: 40)
      rest(0.8)
      keep("upright \(route)")
      XCUIDevice.shared.orientation = .landscapeLeft
      until("the turn of \(route)") { screen.width > screen.height }
      rest(1)
      keep("side \(route)")
      XCTAssertTrue(says(words), "\(route) lost its words")
      XCUIDevice.shared.orientation = .portrait
      until("the way back of \(route)") { screen.height > screen.width }
      wait(for: words)
    }
  }

  func testHomeAndTheLibrary() {
    turn([
      ("home", "Glass Harbor"),
      ("libraries", "On this device"),
      ("library", "Glass Harbor"),
      ("discover", "Placeholder title 1"),
      ("schedule", "Following"),
      ("title", "0 of 12 watched"),
    ])
  }

  func testListsAndReading() {
    turn([
      ("search:orbit", "Orbit of Ash"),
      ("my-lists", "Watching"),
      ("manga", "Offline mode is on"),
      ("books", "No books here yet"),
      ("stats", "Time spent watching"),
      ("downloads", "Nothing is downloading"),
    ])
  }

  func testToolsAndSettings() {
    turn([
      ("extensions:marketplace", "3asq"),
      ("settings", "Look and feel"),
      ("settings:look-and-feel", "Changes how the whole app looks"),
      ("accounts", "Connect AniList"),
      ("match-inbox", "Files Akaru couldn’t place on its own"),
    ])
  }
}
