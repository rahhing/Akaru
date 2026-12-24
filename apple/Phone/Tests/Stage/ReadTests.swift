import XCTest

extension StageTest {
  var picture: CGRect { screen.insetBy(dx: screen.width * 0.2, dy: screen.height * 0.25) }

  func showReaderBar(file: StaticString = #filePath, line: UInt = #line) {
    if shown("Reader settings").isEmpty { at(0.5, 0.5).tap() }
    wait(for: "Reader settings", file: file, line: line)
    rest(0.6)
  }

  func install(
    _ name: String, from file: String, showing step: String? = nil,
    in source: StaticString = #filePath, line: UInt = #line
  ) {
    go(to: "Extensions", file: source, line: line)
    press("Add repository", file: source, line: line)
    write(
      "https://market.example/\(file).json", in: "Repository address", file: source, line: line)
    if let step { keep("\(step) repository") }
    press("Add repository", file: source, line: line)
    until("the closed sheet", file: source, line: line) { field("Repository address") == nil }
    waitUntilKeyboardLeaves(file: source, line: line)
    press("Browse", file: source, line: line)
    until("the search", file: source, line: line) { field("Search extensions") != nil }
    clear("Search extensions", file: source, line: line)
    write(name, in: "Search extensions", file: source, line: line)
    until("the extension", file: source, line: line) { !shown("Install").isEmpty }
    rest(0.6)
    if let step { keep("\(step) found") }
    press("Install", file: source, line: line)
    wait(for: "Install \(name)?", file: source, line: line)
    waitUntilKeyboardLeaves(file: source, line: line)
    rest(0.8)
    if let step {
      keep("\(step) consent")
      tell("\(step) consent")
    }
    press("Install", file: source, line: line)
    waitUntilGone("Install \(name)?", file: source, line: line)
    rest(1)
    XCTAssertNil(keyboard, "the keyboard came back", file: source, line: line)
    press("Installed", file: source, line: line)
    until("the installed extension", file: source, line: line) {
      things.contains { $0.name.hasPrefix(name) && $0.kind != .textField }
    }
    rest(0.6)
  }
}

final class ReadTests: StageTest {
  private let chapter = "Across the bay"
  private let words = "The harbour lights went out one after the other."
  private let parts = [
    ("The Storm Gate", "Tidal charts"), ("Side stories", "A night without oil"),
    ("Main story", "Across the bay"),
  ]

  private var ring: Thing? {
    things.first { $0.name.hasSuffix("% · Open Downloads") && !$0.name.hasPrefix("0%") }
  }

  private func waitForAnotherPage(_ before: Look, _ what: String) -> Look {
    var now = before

    until(what) {
      now = look(at: picture)
      return now.difference(from: before) > 2
    }
    rest(0.8)

    return look(at: picture)
  }

  func testAWebNovelIsReadFromANewExtension() {
    begin()
    install("Lantern Library", from: "lantern", showing: "extension")
    keep("extension installed")
    go(to: "Novels")
    press("Web novels")
    rest(1.5)
    keep("web novels")
    tell("web novels")
    press("Details")
    until("the edition") { says("Lantern Library") && (isLaid || !shown("Read").isEmpty) }
    rest(1)
    keep("web novel")
    tell("web novel")
    if !isLaid {
      press("Read")
    } else if let edition = find("The Midnight Atlas", { $0.kind == .button }) {
      at(spot(of: edition)).tap()
    }
    wait(for: "Start reading")
    rest(1)
    keep("web novel chapters")
    tell("web novel chapters")

    for (part, chapter) in parts {
      press(part)
      rest(0.6)
      reach(chapter)
      keep("web novel \(part)")
    }

    tell("web novel parts")
    press(chapter)
    wait(for: words)
    rest(1)
    keep("web novel reader")
    tell("web novel reader")
    checkUnderstood(by: "market", "novels", "strangers")
  }

  func testAMangaChapterIsSavedAndRead() {
    begin()
    install("Harbour Manga", from: "manga")
    connectAniList()
    tellStage("slow/on")
    go(to: "Manga")
    press("Details")
    until("the chapters") { !shown("Download").isEmpty }
    rest(1)
    keep("manga title")
    tell("manga title")

    reach("Download")
    rest(0.6)

    guard let saved = topmost("Download") else { return }

    at(spot(of: saved)).tap()
    until("the ring") { ring != nil }
    keep("manga ring")
    until("the saved chapter", seconds: 40) { ring == nil && says("aved") }
    rest(1)
    keep("manga saved")
    tell("manga saved")
    tellStage("close/pages")
    at(CGPoint(x: screen.width * 0.4, y: saved.frame.midY)).tap()
    wait(for: "Reader settings")
    rest(1.5)
    keep("manga page")
    tell("manga page")

    let first = look(at: picture)

    at(0.5, 0.5).tap()
    until("the page alone") { shown("Reader settings").isEmpty }
    rest(0.8)
    keep("manga page alone")

    let alone = look(at: picture)

    drag(from: at(0.4, 0.5), across: screen.width * 0.35)

    var before = alone
    var now = waitForAnotherPage(first, "the next page")

    keep("manga second page")
    if !isLaid {
      before = now
      at(0.15, 0.5).tap()
      now = waitForAnotherPage(before, "the third page")
      keep("manga third page")
    }
    at(0.85, 0.5).tap()

    let again = waitForAnotherPage(now, "the page before")

    XCTAssertLessThan(again.difference(from: before), 1, "the page before is another one")
    at(0.5, 0.5).tap()
    press("Reader settings")
    wait(for: "Long strip")
    rest(0.8)
    keep("manga settings")
    tell("manga settings")
    press("Long strip")
    until("the strip") { shown("Long strip").contains(where: \.isChosen) }
    press("Close")
    waitUntilGone("Long strip")
    rest(1)
    keep("manga strip")
    drag(from: at(0.5, 0.7), down: -0.4 * screen.height)
    rest(0.6)
    keep("manga strip after a drag")
    checkUnderstood(by: "market", "strangers")
  }
}
