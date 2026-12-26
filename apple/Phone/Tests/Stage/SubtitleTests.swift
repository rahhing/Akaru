import XCTest

final class SubtitleTests: StageTest {
  private let skip = "Skip intro"
  private let card = "Up next"
  private let unlock = "Unlock the controls"
  private let edgeOfTheCard: CGFloat = 18

  private var hasControls: Bool { !shown("Seek").isEmpty }

  private func top(of name: String) -> CGFloat? {
    things.first { $0.name.hasPrefix(name) && !$0.frame.isEmpty }?.frame.minY
  }

  private var topOfTheCard: CGFloat? { top(of: card).map { $0 - edgeOfTheCard } }

  private var topOfTheBar: CGFloat? {
    let screen = screen
    let parts = things.filter { thing in
      !thing.name.isEmpty && !thing.name.hasPrefix(skip) && thing.frame.minY > screen.midY + 40
        && thing.frame.width < screen.width * 0.95
    }

    return parts.map(\.frame.minY).min()
  }

  private func words(above top: CGFloat) -> ClosedRange<CGFloat>? {
    let screen = screen
    let height = screen.height * 0.3
    let rows = rowsOfWords(
      in: CGRect(
        x: screen.width * 0.36, y: top - height, width: screen.width * 0.23, height: height))

    guard let end = rows.last else { return nil }

    let start = rows.reversed().reduce(end) { start, row in start - row > 3 ? start : row }

    return start...end
  }

  @discardableResult
  private func check(
    _ picture: String, above name: String, at top: CGFloat?, tall least: CGFloat = 8,
    file: StaticString = #filePath, line: UInt = #line
  ) -> CGFloat {
    let found = top.flatMap { words(above: $0 - 1) }

    keep(picture)
    tell(picture)

    guard let top, let found else {
      XCTFail("\(picture): no words above \(name)", file: file, line: line)
      return 0
    }

    XCTAssertGreaterThan(
      found.upperBound - found.lowerBound, least, "\(picture): \(name) at \(top) cuts the words",
      file: file, line: line)
    XCTAssertLessThan(
      found.upperBound, top - 2, "\(picture): the words run into \(name)", file: file, line: line)

    return found.upperBound
  }

  private func waitForTheBareFilm(file: StaticString = #filePath, line: UInt = #line) {
    until("the bare film", file: file, line: line) { !hasControls }
    rest(0.8)
  }

  private func showTheBar(file: StaticString = #filePath, line: UInt = #line) {
    showControls(file: file, line: line)
    rest(0.8)
  }

  private func checkTheUprightOpening(in look: String) {
    let least: CGFloat = isTablet ? 8 : 4

    showTheBar()
    check(
      "\(look) words upright above the line", above: "the line", at: top(of: "Seek"), tall: least)
    waitForTheBareFilm()
    check("\(look) words upright above skip intro", above: skip, at: top(of: skip), tall: least)
  }

  private func checkTheOpening(in look: String) {
    showTheBar()
    check("\(look) words above skip intro and the bar", above: skip, at: top(of: skip))
    waitForTheBareFilm()
    check("\(look) words above skip intro", above: skip, at: top(of: skip))
  }

  private func checkTheBar(in look: String) {
    seek(to: 0.5)
    until("the new place") { abs(progress - 0.5) < 0.06 }
    showTheBar()

    let raised = check("\(look) words above the bar", above: "the bar", at: topOfTheBar)

    waitForTheBareFilm()

    let low = check("\(look) words at the foot", above: "the edge", at: screen.maxY)

    XCTAssertGreaterThan(low, raised + 20, "the words stay up in \(look)")
  }

  private func checkTheButtonThatUnlocks() {
    showControls()
    press("Lock the controls")
    until("the locked film") { !hasControls }
    rest(4)
    at(0.5, 0.2).tap()
    wait(for: unlock)
    rest(0.8)
    check("words above the button that unlocks", above: unlock, at: top(of: unlock))
    press(unlock)
    waitUntilGone("The controls are locked")
  }

  private func checkTheCard(in look: String) {
    seek(to: 0.86)
    until("the next episode") { !shown("Play now").isEmpty }
    showTheBar()
    check("\(look) words above up next and the bar", above: card, at: topOfTheCard)
    waitForTheBareFilm()
    check("\(look) words above up next", above: card, at: topOfTheCard)
  }

  func testSubtitlesStandAboveEverythingAtTheFoot() {
    begin(withServer: "Jellyfin")

    for (episode, look) in ["Islands", "Big type"].enumerated() {
      choose(look: look)
      openSeries()
      play(episode)

      if !lies {
        checkTheUprightOpening(in: look)
        turn(.landscapeLeft)
        seek(to: 0.02)
        until("the beginning") { (0...0.1).contains(progress) }
      }

      checkTheOpening(in: look)
      checkTheBar(in: look)
      if look == "Islands", !isTablet { checkTheButtonThatUnlocks() }
      checkTheCard(in: look)
      turn(.portrait)
      leaveFilm()
      press("Back")
      press("Back")
    }

    checkUnderstood(by: "jellyfin", "strangers")
  }
}
