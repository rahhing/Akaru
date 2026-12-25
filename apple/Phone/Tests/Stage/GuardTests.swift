import XCTest

extension StageTest {
  static let pin = "4271"

  func lockTheProfile(file: StaticString = #filePath, line: UInt = #line) {
    showPlaces(file: file, line: line)
    press(Self.name, file: file, line: line)
    press("Edit profile", file: file, line: line)
    write(Self.pin, in: "Four digits", file: file, line: line)
    press("Set PIN", file: file, line: line)
    until("the lock", file: file, line: line) { field("New PIN") != nil }
    rest(0.8)
    keep("profile with a pin")
    tell("profile with a pin")
    uncover("Done", file: file, line: line)
    press("Done", file: file, line: line)
    waitUntilKeyboardLeaves(file: file, line: line)
    waitUntilGone("PIN lock", file: file, line: line)
  }
}

final class GuardTests: StageTest {
  func testAPinGuardsAProfile() {
    begin()
    lockTheProfile()
    showPlaces()
    press(Self.name)
    press("Switch profile")
    wait(for: "Who’s watching?")
    rest(0.8)
    keep("a locked profile")
    press("\(Self.name), locked")
    write("1111", in: "Four digits")
    until("the refusal") { says("PIN") && field("Four digits")?.value.contains("•") != true }
    rest(1)
    keep("a wrong pin")
    tell("a wrong pin")
    XCTAssertTrue(says("Who’s watching?"), "a wrong PIN opened the profile")
    write(Self.pin, in: "Four digits")
    until("the bar of Home") { isAt("Home") }
    waitUntilKeyboardLeaves()
    rest(1)
    keep("home after the pin")
  }
}
