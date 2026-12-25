import XCTest

final class LinkTests: StageTest {
  private let downloads = "akaru://downloads"
  private let rules = "akaru://auto-downloader"
  private let film = "akaru://play?server=jellyfin&id=film-0"
  private let broken = "akaru://settings/../../etc/hosts"

  private let board = XCUIApplication(bundleIdentifier: "com.apple.springboard")

  private func follow(_ link: String, file: StaticString = #filePath, line: UInt = #line) {
    guard let address = URL(string: link) else {
      return XCTFail("\(link) is no address", file: file, line: line)
    }

    let agreement = board.alerts.buttons["Open"].firstMatch

    XCUIDevice.shared.system.open(address)
    if agreement.waitForExistence(timeout: 2) {
      keep("question about a link")
      agreement.tap()
    }
    until("Akaru", file: file, line: line) { app.state == .runningForeground }
  }

  private func invite(file: StaticString = #filePath, line: UInt = #line) -> String {
    guard let invite = tellStage("invite", file: file, line: line)["scanned"] as? String else {
      XCTFail("the other computer invited nobody", file: file, line: line)
      return ""
    }

    return invite
  }

  func testALinkOpensOverATitle() {
    begin(withServer: "Jellyfin")
    openSeries()
    follow(rules)
    until("the auto downloader") { isAt("Auto downloader") }
    rest(1)
    keep("link over a title")
    tell("link over a title")

    XCUIDevice.shared.press(.home)
    rest(1.5)
    follow(broken)
    wait(for: "This link leads to a page that doesn’t exist")
    keep("broken link")
    XCTAssertTrue(isAt("Auto downloader"), "a broken link left the page")
    if isLaid { leaveTitle() } else { openSeries() }
    wait(for: Self.episodes[0])

    follow(film)
    waitForFilm()
    rest(0.6)
    keep("film of a link")
    leaveFilm()
    checkUnderstood(by: "jellyfin", "strangers")
  }

  func testALinkOpensAClosedAkaruOnce() {
    begin()
    app.terminate()
    start(opening: downloads)
    until("Downloads", seconds: 40) { isAt("Downloads") }
    rest(1)
    keep("link at the start")
    go(to: "Home")
    until("Home") { isAt("Home") }
    XCUIDevice.shared.press(.home)
    rest(1.5)
    app.activate()
    rest(2.5)
    XCTAssertTrue(isAt("Home"), "the link was opened again")
    checkUnderstood(by: "strangers")
  }

  func testAnInviteAsksBeforeItPairs() {
    let invite = invite()

    begin()
    follow(invite)
    wait(for: "Turn on Akaru Link first, then use the invite again")
    rest(0.6)
    keep("invite while off")
    press("Use Akaru Link")
    until("the switch") { shown("Use Akaru Link").contains(where: \.isChosen) }
    rest(1)
    follow(invite)
    until("the invite") { field("Invite address") != nil }
    rest(3)
    keep("invite filled in")
    tell("invite filled in")
    XCTAssertEqual(field("Invite address")?.value, invite)
    XCTAssertNil(field("Pairing code"))
    XCTAssertTrue(shown("Confirm device").isEmpty)
    press("Continue")
    wait(for: "Confirm device", seconds: 30)
    keep("invite asks")
    XCTAssertTrue(shown("Library").isEmpty, "it paired without an answer")
    press("Confirm device")
    until("the shared library", seconds: 30) { !shown("Library").isEmpty }
    checkUnderstood(by: "strangers")
  }

  func testALinkWaitsBehindThePin() {
    begin()
    lockTheProfile()
    app.terminate()
    start(opening: downloads)
    wait(for: "Choose a profile first, then use the link again", seconds: 40)
    keep("link before the pin")
    XCTAssertTrue(says("Who’s watching?"))
    follow(invite())
    wait(for: "Finish this first, then the invite opens")
    keep("invite before the pin")
    XCTAssertTrue(says("Who’s watching?"))
    press("\(Self.name), locked")
    write(Self.pin, in: "Four digits")
    wait(for: "Turn on Akaru Link first, then use the invite again")
    waitUntilKeyboardLeaves()
    rest(1)
    keep("invite after the pin")
    follow(downloads)
    until("Downloads") { isAt("Downloads") }
    checkUnderstood(by: "strangers")
  }
}
