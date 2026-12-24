import XCTest

final class StylesTests: FingerTest {
  func testEveryStyleOnHome() {
    let styles = ["Cover", "Cinema", "Big type", "Mosaic", "List", "Today", "Deck"]

    start()
    wait(for: "Glass Harbor", seconds: 40)

    for name in styles {
      press("Home menu")
      press("Change style")
      wait(for: "\(name), ")
      rest(0.6)
      if name == styles.first {
        keep("style sheet")
        tell("style sheet")
      }

      guard let style = things.first(where: { $0.name.hasPrefix("\(name), ") })?.name else {
        return XCTFail("\(name) is not in the sheet")
      }

      press(style)
      rest(1)
      press("Done")
      waitUntilGone(style)
      rest(1.2)
      keep("home \(name)")
      tell("home \(name)")
      XCTAssertTrue(says("Glass Harbor") || says("Orbit of Ash"), "\(name) shows no title")
      XCTAssertTrue(episodeFits, "\(name) offers the episode of another title")
      drag(from: at(0.5, 0.7), down: -0.4 * screen.height)
      rest(0.6)
      keep("home \(name) scrolled")
      for _ in 0..<2 { drag(from: at(0.5, 0.35), down: 0.5 * screen.height) }
      rest(0.4)
    }
  }
}
