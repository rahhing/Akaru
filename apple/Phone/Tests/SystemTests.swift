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

  func testReduceMotionOfTheSystemIsFollowed() {
    reduceMotion(true)
    start("--route", "settings:look-and-feel")
    wait(for: "Cards to swipe through", seconds: 40)
    reach("Animations", across: isTablet ? 0.7 : 0.5)
    rest(0.5)
    keep("animations reduced")
    until("reduced animations") { shown("Reduced").contains(where: \.isChosen) }
    reduceMotion(false)
    app.activate()
    until("full animations") { shown("Full").contains(where: \.isChosen) }
    rest(0.5)
    keep("animations full")
  }

  func testTheLightThemeHasALightKeyboard() {
    start("--route", "settings")
    wait(for: "Shortcuts and backup", seconds: 40)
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
