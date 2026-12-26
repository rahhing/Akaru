import XCTest

final class SystemTests: FingerTest {
  private let first = "Glass Harbor, Episode 2"
  private let second = "Orbit of Ash, Episode 3"
  private let finger: CGFloat = 160

  override func tearDown() async throws {
    XCUIDevice.shared.appearance = .dark
  }

  private func wayOfAFlickedShelf(_ name: String, over wanted: CGFloat = 0) -> CGFloat {
    let card = { self.things.last { $0.name == name && !$0.frame.isEmpty } }
    var furthest: CGFloat = 0

    for _ in 0..<3 where furthest <= wanted {
      if furthest > 0, let moved = card() { drag(from: at(spot(of: moved)), across: finger * 2) }

      guard let before = find(name) else { return 0 }

      drag(from: at(spot(of: before)), across: -finger, flung: true)
      rest(1.5)
      furthest = max(
        furthest, (before.frame.minX - (card()?.frame.minX ?? -screen.width)) / finger)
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

    let still = wayOfAFlickedShelf(second)

    keep("shelf without motion")
    XCTAssertEqual(still, (next - edge) / finger, accuracy: 0.1, "the shelf rolled on")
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

    let rolled = wayOfAFlickedShelf(second, over: still + 0.5)

    keep("shelf with motion")
    XCTAssertGreaterThan(rolled, still + 0.5, "the shelf stopped with the finger")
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
