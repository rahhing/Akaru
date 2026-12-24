import XCTest

final class StylesTests: FingerTest {
  func testEveryStyleOnHome() {
    let styles = [
      "Cover, One cover fills the top",
      "Cinema, One picture fills the screen",
      "Big type, Titles as huge words",
      "Mosaic, Everything at a glance in tiles",
      "List, Everything, line by line",
      "Today, The day from top to bottom",
      "Deck, Cards to swipe through",
    ]

    start()
    wait(for: "Glass Harbor", seconds: 40)

    for style in styles {
      let name = String(style.prefix { $0 != "," })

      press("Home menu")
      press("Change style")
      wait(for: style)
      rest(0.6)
      if style == styles.first {
        keep("style sheet")
        tell("style sheet")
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
