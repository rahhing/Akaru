import XCTest

final class KeepingTests: FingerTest {
  private let home = "home-\(UUID().uuidString)"

  override var arguments: [String] { [] }
  override var environment: [String: String] { ["AKARU_HOME": home] }

  func testANewProfileAndItsStyleAreKept() {
    start()
    wait(for: "Get started", seconds: 40)
    rest(0.8)
    keep("first start")
    press("Get started")
    wait(for: "Make it yours")
    waitForKeyboard()
    app.typeText("Finger")
    rest(0.8)
    keep("first start name")
    tell("first start name")

    guard let keyboard, let onward = find("Continue") else { return }

    XCTAssertLessThanOrEqual(onward.frame.maxY, keyboard.minY)
    press("Continue")
    wait(for: "Pick a style")
    waitUntilKeyboardLeaves()
    rest(0.6)
    keep("first start style")
    press(isLaid ? "Poster, The cover beside the title" : "Cover, One cover fills the top")
    press("Continue")
    wait(for: "Connect AniList")
    rest(0.6)
    keep("first start tracker")
    press("Skip for now")
    wait(for: "Add your media")
    rest(0.6)
    keep("first start sources")
    press("Skip for now")
    wait(for: "Where to start")
    rest(0.6)
    keep("first start guide")
    press("Torrent")
    wait(for: "Choose a torrent release")
    rest(0.6)
    keep("first start guide for torrents")
    press("Go to Home")
    waitUntilGone("Where to start")
    rest(1.5)
    keep("first home")
    tell("first home")
    press("More")
    wait(for: "Finger")
    rest(0.6)
    keep("first places")
    app.terminate()
    start()
    wait(for: "More", seconds: 40)
    XCTAssertFalse(says("Get started"), "the profile is gone")
    rest(1)
    keep("second start")
    press("More")
    wait(for: "Finger")
    rest(0.6)
    keep("second places")
  }
}
