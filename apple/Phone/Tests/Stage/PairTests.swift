import XCTest

final class PairTests: StageTest {
  func testAPairedComputerSharesItsLibrary() {
    begin()
    go(to: "Settings")
    press("Accounts and sharing")
    reach("Use Akaru Link", across: isTablet ? 0.7 : 0.5)
    press("Use Akaru Link")
    until("the switch") { shown("Use Akaru Link").contains(where: \.isChosen) }
    rest(1)
    keep("link settings")
    go(to: "Akaru Link")
    wait(for: "Join an invite")
    rest(1)
    keep("link")
    tell("link")

    let invite = tellStage("invite")

    guard let address = invite["address"] as? String, let code = invite["code"] as? String else {
      return XCTFail("the other computer invited nobody")
    }

    press("Join an invite")
    write(address, in: "Invite address")
    write(code, in: "Pairing code")
    press("Continue")
    wait(for: "Confirm device", seconds: 30)
    waitUntilKeyboardLeaves()
    rest(0.8)
    keep("link confirm")
    tell("link confirm")
    press("Confirm device")
    until("the shared library", seconds: 30) { !shown("Library").isEmpty }
    rest(1)
    keep("link paired")
    tell("link paired")
    press("Library")
    wait(for: "Harbour Lights - 01.mkv", seconds: 30)
    rest(1)
    keep("link library")
    tell("link library")
    press("Play Harbour Lights - 01.mkv")
    waitForFilm(after: 0.02)
    rest(0.6)
    keep("link film")
    pressControl("Back")
    until("the page before") { shown("Seek").isEmpty && !says("Pause") }
    checkUnderstood(by: "strangers")
  }
}
