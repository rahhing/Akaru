import XCTest

final class TitleTests: FingerTest {
  private let card = "Orbit of Ash, Episode 3"

  private func openTitle() {
    start("--route", "title")
    wait(for: "0 of 12 watched", seconds: 40)
    rest(0.8)
  }

  private func openHome() {
    start()
    wait(for: "Glass Harbor", seconds: 40)
    rest(0.8)
  }

  private func place(of name: String) -> CGPoint? {
    things.last { $0.name == name && !$0.frame.isEmpty }?.frame.origin
  }

  func testEpisodesAndDetailsOfATitle() {
    openTitle()
    keep("title")
    press("Details")
    wait(for: "Synopsis")
    rest(0.6)
    keep("title details")
    press("Episodes")
    wait(for: "Play Episode 1, A Door Left Open")
    reach("Play Episode 12, First Light")
    rest(0.6)
    keep("title last episode")
  }

  func testAPageRollsOnAfterAFlick() {
    let episode = "Play Episode 4, A Name on the Map"
    let way = 120.0

    openTitle()

    guard let before = place(of: episode) ?? place(of: "Play Episode 3, Long Way Home") else {
      XCTFail("no episode")
      return
    }

    let name = place(of: episode) == nil ? "Play Episode 3, Long Way Home" : episode

    drag(from: at(0.5, 0.7), down: -way, flung: true)
    rest(2)

    let after = place(of: name) ?? CGPoint(x: 0, y: -screen.height)

    XCTAssertGreaterThan(before.y - after.y, 1.4 * way)
    keep("title after a flick")
  }

  func testATitleIsKeptInMyLists() {
    openTitle()
    press("Save to My lists")
    wait(for: "Saved to My lists")
    rest(0.5)
    keep("title saved")
    wait(for: "Remove from My lists")
    press("Remove from My lists")
    wait(for: "Save to My lists")
  }

  func testMoreActionsOfATitle() {
    openTitle()
    press("More actions")
    wait(for: "Choose where details come from…")
    rest(0.6)
    keep("title more")
    press("Mark as watched")
    wait(for: "12 of 12 watched")
    rest(0.6)
    keep("title watched")
  }

  func testAHeldCardShowsItsMenu() {
    openHome()
    hold(card)
    wait(for: "Save to My lists")
    rest(0.6)
    keep("held card")
    tell("held card")
    press("Save to My lists")
    waitUntilGone("Save to My lists")
    XCTAssertFalse(says("0 of 12 watched"), "holding opened the title")
  }

  func testACardOpensItsTitleAndBackReturns() {
    start("--route", "library")
    wait(for: "Glass Harbor", seconds: 40)
    rest(0.8)
    press("Glass Harbor")
    wait(for: "1 of 12 watched")
    rest(0.8)
    keep("card opened")
    press("Back")
    waitUntilGone("1 of 12 watched")
    wait(for: "Glass Harbor")
    rest(0.6)
    keep("card closed")
  }

  func testAShelfFollowsTheFinger() {
    openHome()

    guard let before = find(card) else { return }

    let way = -0.3 * screen.width

    drag(from: at(spot(of: before)), across: way)
    rest(0.8)
    keep("shelf after a drag")

    guard let after = place(of: card) else {
      XCTFail("the card is gone")
      return
    }

    XCTAssertEqual(after.x, before.frame.minX + way, accuracy: 40)
    XCTAssertEqual(after.y, before.frame.minY, accuracy: 1)
  }

  private var foot: CGFloat { keyboard?.minY ?? screen.maxY }

  func testAnEntryOfMyListsIsChanged() {
    start("--route", "my-lists")
    wait(for: "Watching", seconds: 40)
    rest(0.8)
    hold("Frieren: Beyond Journey’s End")
    press("List options…")
    press("Edit list entry")
    wait(for: "Finish date")
    rest(0.6)
    keep("list editor")
    tell("list editor")
    write("2026-12-24", in: "Finish date")
    rest(0.6)
    keep("list editor with the keyboard")
    tell("list editor with the keyboard")

    guard let keyboard, let date = field("Finish date") else {
      XCTFail("no keyboard or no field")
      return
    }

    XCTAssertLessThanOrEqual(date.frame.maxY, keyboard.minY)
    XCTAssertGreaterThanOrEqual(date.frame.minY, screen.minY + 20)
    for _ in 0..<4 where shown("Save changes").allSatisfy({ $0.frame.maxY > foot }) {
      drag(from: at(0.5, 0.4), down: -120)
      rest(0.4)
    }
    keep("list editor scrolled")
    press("Save changes")
    waitUntilKeyboardLeaves()
    waitUntilGone("Finish date")
    hold("Frieren: Beyond Journey’s End")
    press("List options…")
    press("Edit list entry")
    until("the kept date") { field("Finish date")?.value == "2026-12-24" }
    rest(0.6)
    keep("list editor after saving")
  }
}
