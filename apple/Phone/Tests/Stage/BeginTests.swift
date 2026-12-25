import XCTest

final class BeginTests: StageTest {
  func testTheAppIsSetUpWithAServer() {
    start()
    wait(for: "Get started", seconds: 40)
    rest(0.8)
    keep("setup welcome")
    press("Get started")
    write(Self.name, in: "Name")
    keep("setup name")
    press("Continue")
    wait(for: "Pick a style")
    waitUntilKeyboardLeaves()

    let style = starting("Today, ")

    reach(style)
    press(style)
    until("the chosen style") { shown(style).contains(where: \.isChosen) }
    rest(0.8)
    keep("setup style")
    press("Continue")
    wait(for: "Connect AniList")
    press("Skip for now")
    wait(for: "Add your media")
    XCTAssertFalse(shown("Skip for now").isEmpty)
    press("Media server")
    connect("Jellyfin")
    wait(for: "Add your media")
    rest(0.8)
    keep("setup media")
    tell("setup media")
    press("Continue")
    wait(for: "Where to start")
    rest(0.8)
    keep("setup end")
    press("Go to Home")
    waitUntilGone("Where to start")
    rest(2)
    keep("first home from a server")
    tell("first home from a server")
    if !isLaid {
      press("More")
      wait(for: Self.name)
    }
    checkUnderstood(by: "jellyfin", "strangers")
  }

  func testTheFirstStartGoesOnWithReduceMotion() {
    addTeardownBlock { await self.reduceMotion(false) }
    reduceMotion(true)
    begin(withServer: "Jellyfin")
    rest(2)
    keep("first home with reduce motion")
    tell("first home with reduce motion")
    checkUnderstood(by: "jellyfin", "strangers")
  }
}
