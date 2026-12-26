import XCTest

final class StylesTests: FingerTest {
  private let wide = [
    "Poster", "Cinema", "Big type", "Mosaic", "Stage", "Magazine", "Compact", "Today", "Floating",
  ]
  private let narrow = ["Cover", "Cinema", "Big type", "Mosaic", "List", "Today", "Full picture"]

  private func choose(_ name: String) {
    if shown("Home menu").isEmpty { reach("Home menu") }
    press("Home menu")
    press("Change style")
    wait(for: "\(name), ")
    rest(0.6)
    keep("style sheet")
    tell("style sheet")

    guard let style = things.first(where: { $0.name.hasPrefix("\(name), ") })?.name else {
      return XCTFail("\(name) is not in the sheet")
    }

    press(style)
    rest(1)
    press("Done")
    waitUntilGone(style)
    rest(1.2)
  }

  private func goToTheTop() {
    for _ in 0..<5 { drag(from: at(0.5, 0.35), down: 0.5 * screen.height) }
    rest(0.4)
  }

  private func pressButton(_ name: String) {
    if let button = find(name, { $0.kind == .button }) { at(spot(of: button)).tap() }
  }

  private func openInTheNavigation(_ place: String) {
    let menu = ["Menu", "Home", "Libraries"].first { !shown($0).isEmpty }

    if let menu, shown(place).allSatisfy({ $0.kind != .button }) { pressButton(menu) }
    pressButton(place)
  }

  func testTheBackSignOfEveryStyleOnATurnedTablet() throws {
    try XCTSkipUnless(isTablet, "a phone has this sign at the thumb")
    XCUIDevice.shared.orientation = .landscapeLeft
    start()
    wait(for: "Glass Harbor", seconds: 40)

    for name in wide {
      choose(name)
      XCTAssertTrue(shown("Back").isEmpty, "\(name) goes back from Home")
      openInTheNavigation("Libraries")
      wait(for: "All titles")
      rest(0.8)
      XCTAssertTrue(shown("Back").isEmpty, "\(name) goes back from a place of its bar")
      press("All titles")
      until("the sign in \(name)") { !shown("Back").isEmpty }
      rest(0.8)
      keep("back sign \(name)")
      tell("back sign \(name)")
      pressButton("Back")
      until("the libraries in \(name)") { shown("Back").isEmpty && !shown("All titles").isEmpty }
      rest(0.6)
      openInTheNavigation("Home")
      until("Home in \(name)") { !shown("Home menu").isEmpty }
      rest(0.6)
    }
  }

  func testEveryStyleOnHome() {
    start()
    wait(for: "Glass Harbor", seconds: 40)

    for name in isLaid ? wide : narrow {
      choose(name)
      goToTheTop()
      keep("home \(name)")
      tell("home \(name)")
      XCTAssertTrue(says("Glass Harbor") || says("Orbit of Ash"), "\(name) shows no title")
      XCTAssertTrue(episodeFits, "\(name) offers the episode of another title")
      drag(from: at(0.5, 0.7), down: -0.4 * screen.height)
      rest(0.6)
      keep("home \(name) scrolled")
      goToTheTop()
    }
  }
}
