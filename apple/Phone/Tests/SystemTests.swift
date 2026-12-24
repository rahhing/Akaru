import XCTest

final class SystemTests: FingerTest {
  private let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")

  override func tearDown() async throws {
    XCUIDevice.shared.appearance = .dark
  }

  private func reduceMotion(_ wanted: Bool) {
    settings.launch()
    for name in ["Accessibility", "Motion"] {
      let row = settings.descendants(matching: .any).matching(
        NSPredicate(format: "label == %@ AND (elementType == 9 OR elementType == 75)", name)
      ).firstMatch

      for _ in 0..<6 where !row.isHittable { settings.swipeUp(velocity: .slow) }
      row.tap()
    }

    let reduce = settings.switches["Reduce Motion"].firstMatch

    XCTAssertTrue(reduce.waitForExistence(timeout: 10))
    if (reduce.value as? String == "1") != wanted {
      reduce.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
    }
    until("the switch") { (reduce.value as? String == "1") == wanted }
    keep("system reduce motion \(wanted ? "on" : "off")")
  }

  private func wayOfAFlickedShelf(_ name: String, over wanted: CGFloat = 0) -> CGFloat {
    let finger: CGFloat = 80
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

    let still = wayOfAFlickedShelf("Orbit of Ash, Episode 3")

    keep("shelf without motion")
    XCTAssertEqual(still, 1, accuracy: 0.35, "the shelf rolled on")
    go(to: "Settings")
    press("Look and feel")
    wait(for: "Cards to swipe through")
    reach("Animations", across: isTablet ? 0.7 : 0.5)
    until("the setting") { shown("Like this device").contains(where: \.isChosen) }
    rest(0.5)
    keep("animations like the device")
    app.terminate()
    reduceMotion(false)
    start()
    wait(for: "Glass Harbor", seconds: 40)
    rest(0.8)

    let rolled = wayOfAFlickedShelf("Orbit of Ash, Episode 3", over: still + 0.5)

    keep("shelf with motion")
    XCTAssertGreaterThan(rolled, still + 0.5, "the shelf stopped with the finger")
  }

  func testTheLightThemeHasALightKeyboard() {
    start("--route", "settings")
    wait(for: "Accounts and sharing", seconds: 40)
    if !isTablet { press("Look and feel") }
    wait(for: "Cards to swipe through")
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
