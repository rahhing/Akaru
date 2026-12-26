import XCTest

final class SystemTests: FingerTest {
  private let first = "Glass Harbor, Episode 2"
  private let second = "Orbit of Ash, Episode 3"
  private let shelf = "Continue watching"
  private let finger: CGFloat = 120

  override func tearDown() async throws {
    XCUIDevice.shared.appearance = .dark
  }

  private func place(of name: String) -> CGPoint? {
    things.last { $0.name == name && !$0.frame.isEmpty }?.frame.origin
  }

  private func wayOfAFlickedShelf() -> CGFloat {
    var way: CGFloat = 0

    for _ in 0..<3 where way == 0 {
      guard let before = find(second) else { return 0 }

      drag(from: at(spot(of: before)), across: -finger, flung: true)
      rest(1.5)
      way = before.frame.minX - (place(of: second)?.x ?? -screen.width)
    }

    return way
  }

  private func wayOfAFlickedPage(over wanted: CGFloat = 0) -> CGFloat {
    var furthest: CGFloat = 0

    for _ in 0..<3 where furthest <= wanted {
      guard let before = place(of: shelf) else { return furthest }

      drag(from: at(0.5, 0.6), down: -finger, flung: true)
      rest(1.5)
      furthest = max(furthest, before.y - (place(of: shelf)?.y ?? -screen.height))
    }

    return furthest
  }

  func testReduceMotionOfTheSystemIsFollowed() {
    addTeardownBlock { await self.reduceMotion(false) }
    reduceMotion(true)
    start()
    wait(for: "Glass Harbor", seconds: 40)
    rest(0.8)

    guard let edge = find(first)?.frame.minX, let next = find(second)?.frame.minX else { return }

    XCTAssertEqual(wayOfAFlickedShelf(), next - edge, accuracy: 2, "the shelf rolled on")
    keep("shelf without motion")
    XCTAssertEqual(wayOfAFlickedPage(), finger, accuracy: 0.3 * finger, "the page rolled on")
    go(to: "Settings")
    press("Look and feel")
    wait(for: "Titles as huge words")
    reach("Animations", across: isTablet ? 0.7 : 0.5)
    until("the setting") { shown("Like this device").contains(where: \.isChosen) }
    rest(0.5)
    keep("animations like the device")
    app.terminate()
    reduceMotion(false)
    start()
    wait(for: "Glass Harbor", seconds: 40)
    rest(0.8)

    let wanted = 1.4 * finger
    let rolled = wayOfAFlickedPage(over: wanted)

    keep("page with motion")
    XCTAssertGreaterThan(rolled, wanted, "the page stopped with the finger")
  }

  func testTheLightThemeHasALightKeyboard() {
    start("--route", "settings")
    wait(for: "Accounts and sharing", seconds: 40)
    if !isTablet { press("Look and feel") }
    wait(for: "Titles as huge words")
    reach("Paper", across: isTablet ? 0.7 : 0.5) { $0.kind == .button }
    press("Paper")
    rest(1)
    keep("paper look")
    if !isTablet { press("Back") }
    write("sub", in: "Search settings")
    rest(1)
    keep("paper keyboard")
  }

  func testTheSystemInLightAndDark() {
    XCUIDevice.shared.appearance = .light
    start()
    wait(for: "Glass Harbor", seconds: 40)
    rest(1)
    keep("home with a light system")
    XCUIDevice.shared.appearance = .dark
    rest(1)
    keep("home with a dark system")
  }
}
