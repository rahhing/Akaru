import XCTest

extension FingerTest {
  func reduceMotion(_ wanted: Bool) {
    let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")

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
      reduce.coordinate(withNormalizedOffset: CGVector(dx: 1, dy: 0.5))
        .withOffset(CGVector(dx: -32, dy: 0)).tap()
    }
    until("the switch") { (reduce.value as? String == "1") == wanted }
    keep("system reduce motion \(wanted ? "on" : "off")")
  }
}
