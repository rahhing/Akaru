import XCTest

final class PairTests: StageTest {
  private let greeting = "The lamps are lit. Sit down."
  private let answer = "Pass the tea"

  private var party: [String: Any] { askStage("party") }

  private var people: Int? { party["people"] as? Int }

  private var said: [String] {
    (party["chat"] as? [[String: Any]] ?? []).compactMap { $0["text"] as? String }
  }

  private var standsWhereTheComputerIs: Bool {
    showControls()

    return (party["place"] as? Double).map { abs(progress - $0) < 0.04 } ?? false
  }

  private func offers(_ name: String) -> Bool {
    showControls()

    return !shown(name).isEmpty
  }

  private func leaveThePlayer() {
    pressControl("Back")
    until("the page before") { shown("Seek").isEmpty && !says("Pause") }
  }

  private func pairWithAComputer() {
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
  }

  func testAPairedComputerSharesItsLibrary() {
    pairWithAComputer()
    press("Library")
    wait(for: "Harbour Lights - 01.mkv", seconds: 30)
    rest(1)
    keep("link library")
    tell("link library")
    press("Play Harbour Lights - 01.mkv")
    waitForFilm(after: 0.02)
    rest(0.6)
    keep("link film")
    leaveThePlayer()
    checkUnderstood(by: "strangers")
  }

  func testAPartyOfAComputerIsJoined() {
    pairWithAComputer()
    tellStage("party/begin")
    press(shown("Watch parties").isEmpty ? "Parties" : "Watch parties")
    _ = find("Join")
    rest(0.6)
    keep("party offered")
    tell("party offered")
    press("Join")
    wait(for: greeting, seconds: 40)
    rest(1)
    keep("party greeting")
    write(answer, in: "Write a message")
    press("Send")
    until("the answer at the computer") { said.contains(answer) }
    rest(1)
    keep("party chat")
    tell("party chat")
    XCTAssertEqual(people, 2)
    press("Hide chat")
    waitUntilGone(greeting)
    waitUntilKeyboardLeaves()
    until("the place of the computer") { standsWhereTheComputerIs }
    tellStage("party/hold")
    until("the pause of the computer") { offers("Play") }
    keep("party paused by the computer")
    tell("party paused by the computer")
    XCTAssertTrue(standsWhereTheComputerIs)
    tellStage("party/go-on")
    until("the film to go on") { offers("Pause") }
    keep("party goes on")
    leaveThePlayer()
    until("the computer alone", seconds: 20) { people == 1 }
    checkUnderstood(by: "strangers")
  }
}
