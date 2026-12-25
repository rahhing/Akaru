import XCTest

final class WritingTests: FingerTest {
  private func openEditor() {
    start()
    wait(for: "Glass Harbor", seconds: 40)
    showPlaces()
    press("Local")
    press("Edit profile")
    wait(for: "PIN lock")
    rest(0.6)
  }

  private func closeEditor() {
    if isLaid {
      drag(from: at(0.6, 0.2), down: -60)
      waitUntilKeyboardLeaves()
      rest(0.6)
    }
    press("Done")
    waitUntilKeyboardLeaves()
  }

  func testTheKeysOfTheDeviceWriteInAField() {
    start()
    wait(for: "Glass Harbor", seconds: 40)
    press("Search")
    waitForKeyboard()
    for letter in "orbit" { app.keyboards.keys[String(letter)].firstMatch.tap() }
    until("the word orbit") { field("Search")?.value == "orbit" }
    wait(for: "Orbit of Ash, Anime · 2025")
    rest(0.6)
    keep("keys")
    app.keyboards.keys["delete"].firstMatch.tap()
    until("the word orbi") { field("Search")?.value == "orbi" }
    press("Close")
    waitUntilKeyboardLeaves()
    rest(0.4)
    keep("keyboard gone")
  }

  func testALongSearchShowsTheLettersWrittenLast() {
    let title = "The Lanterns That Keep the Whole Harbour Awake All Night"

    start()
    wait(for: "Glass Harbor", seconds: 40)
    press("Search")
    write(title, in: "Search")
    rest(0.8)
    keep("long search")
    tell("long search")
    XCTAssertEqual(field("Search")?.value, title)
  }

  func testReturnAndScrollingPutTheKeyboardAway() {
    start("--route", "library")
    wait(for: "All titles", seconds: 40)
    write("orbit\n", in: "Search this library")
    waitUntilKeyboardLeaves()
    wait(for: "Orbit of Ash")
    rest(0.6)
    keep("keyboard gone after return")
    write(" of", in: "Search this library")
    rest(0.6)
    drag(from: at(0.5, 0.4), down: -0.2 * screen.height)
    waitUntilKeyboardLeaves()
    rest(0.6)
    keep("keyboard gone after scrolling")
  }

  func testAFieldStaysAboveTheKeyboard() {
    openEditor()
    keep("profile editor")
    tell("profile editor")
    press("PIN lock")
    wait(for: "Set PIN")
    write("1234", in: "Four digits")
    rest(0.8)
    keep("profile editor with the keyboard")
    tell("profile editor with the keyboard")

    guard let keyboard, let digits = field("Four digits") else {
      XCTFail("no keyboard or no field")
      return
    }

    XCTAssertLessThanOrEqual(digits.frame.maxY, keyboard.minY)
    XCTAssertGreaterThanOrEqual(digits.frame.minY, screen.minY + 20)
    closeEditor()
  }

  func testAProfileGetsANewName() {
    openEditor()
    press("Name")
    waitForKeyboard()
    app.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 5) + "Finger")
    until("the new name") { field("Name")?.value == "Finger" }
    keep("profile renamed")
    closeEditor()
    showPlaces()
    wait(for: "Finger")
    keep("places with the new name")
  }
}
