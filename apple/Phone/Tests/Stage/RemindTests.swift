import XCTest

final class RemindTests: StageTest {
  private let offer = "Get a notification for new episodes?"
  private let promise = "Akaru tells you when an episode is out"
  private let refusal = "Allow notifications for Akaru in the settings of this device"
  private let reason = "This device doesn’t allow them yet"
  private let news = "Episode 2 is out"

  private let board = XCUIApplication(bundleIdentifier: "com.apple.springboard")
  private let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")

  override func tearDown() async throws {
    if [.runningBackground, .runningBackgroundSuspended, .runningForeground].contains(app.state) {
      app.activate()
      announce("forget")
      _ = state()
    }
    try await super.tearDown()
  }

  private var notice: XCUIElement {
    board.descendants(matching: .any)
      .matching(NSPredicate(format: "label CONTAINS %@", news)).firstMatch
  }

  private func followATitle(file: StaticString = #filePath, line: UInt = #line) {
    begin(file: file, line: line)
    connectAniList(file: file, line: line)
    go(to: "Schedule", file: file, line: line)
    wait(for: offer, file: file, line: line)
    rest(1)
    keep("offer")
    tell("offer")
  }

  private func turnOn(
    answering answer: String, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    let button = board.alerts.buttons[answer].firstMatch
    var isAsked = false

    press("Turn on", file: file, line: line)
    until("the answer", file: file, line: line) {
      isAsked = button.exists
      return isAsked || says(promise) || says(refusal)
    }
    guard isAsked else { return false }

    rest(0.6)
    keep("question of the device")
    button.tap()

    return true
  }

  private func waitForPlan(file: StaticString = #filePath, line: UInt = #line) -> Planned? {
    var plan: [Planned] = []

    until("the planned notifications", seconds: 25, file: file, line: line) {
      plan = state(file: file, line: line)?.reminders ?? []
      return !plan.isEmpty
    }

    return plan.first
  }

  func testAnEpisodeIsToldWhileAkaruIsAway() throws {
    followATitle()
    _ = turnOn(answering: "Allow")
    until("what Akaru says about it") { says(promise) || says(refusal) }
    try XCTSkipIf(says(refusal), "somebody refused the notifications on this device")
    keep("promise")
    XCTAssertFalse(says(offer))

    let first = waitForPlan()

    XCTAssertEqual(first?.title, Self.anime)
    XCTAssertEqual(first?.text, news)
    XCTAssertEqual(first?.rings, false)
    XCTAssertLessThanOrEqual(first?.wait ?? .infinity, 600)

    announce("hurry")
    XCUIDevice.shared.press(.home)
    until("the notification", seconds: 40) { notice.exists }
    rest(0.8)
    keep("notification")
    notice.tap()
    until("Akaru", seconds: 30) { app.state == .runningForeground }
    wait(for: "Related", seconds: 30)
    XCTAssertTrue(says(Self.anime))
    rest(1)
    keep("title of the notification")
    tell("title of the notification")
    leaveTitle()
    XCTAssertTrue(isAt("Schedule"))
    checkUnderstood(by: "anilist", "dubs", "strangers")
  }

  func testARefusalSaysWhereToAllowThem() throws {
    followATitle()
    try XCTSkipUnless(turnOn(answering: "Don’t Allow"), "iOS asks only after a new installation")
    wait(for: refusal)
    keep("refusal")
    XCTAssertEqual(state()?.reminders.count, 0)

    go(to: "Settings")
    press("Accounts and sharing")
    reach("\(reason), Open settings", across: isTablet ? 0.7 : 0.5)
    rest(0.6)
    keep("reason")
    tell("reason")
    press("\(reason), Open settings")
    until("the settings of the device", seconds: 30) { settings.state == .runningForeground }
    rest(1.5)
    keep("settings of the device")
    settings.terminate()
    app.activate()
    wait(for: reason)
    press("New episodes")
    waitUntilGone(reason)
    rest(0.6)
    keep("notifications switched off")
    XCTAssertEqual(state()?.reminders.count, 0)
  }

  func testNotNowIsKept() {
    followATitle()
    press("Not now")
    waitUntilGone(offer)
    go(to: "Home")
    until("Home") { isAt("Home") }
    go(to: "Schedule")
    until("the schedule") { isAt("Schedule") }
    rest(3)
    keep("schedule without the offer")
    XCTAssertFalse(says(offer))
    XCTAssertEqual(state()?.reminders.count, 0)
  }
}
