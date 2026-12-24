import XCTest

final class GuardTests: StageTest {
  private let pin = "4271"

  func testAPinGuardsAProfile() {
    begin()
    showPlaces()
    press(Self.name)
    press("Edit profile")
    write(pin, in: "Four digits")
    press("Set PIN")
    until("the lock") { field("New PIN") != nil }
    rest(0.8)
    keep("profile with a pin")
    tell("profile with a pin")
    uncover("Done")
    press("Done")
    waitUntilKeyboardLeaves()
    waitUntilGone("PIN lock")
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
    write(pin, in: "Four digits")
    until("the bar of Home") { isAt("Home") }
    waitUntilKeyboardLeaves()
    rest(1)
    keep("home after the pin")
  }
}
