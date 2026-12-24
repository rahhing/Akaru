import XCTest

final class ListenTests: StageTest {
  private let book = "The Island Beyond the Reef"
  private let lines = [
    "In the last hour before dawn the wind returned. It came in little breaths at first, just "
      + "enough to stir the canvas.",
    "Beyond the headland the lanterns burned yellow through the mist. One by one the lights "
      + "slipped out of view.",
    "The chart lay open on the deck. A thin blue line wound between the shoals and stopped just "
      + "short of the reef.",
    "For a long while the only sound was the sea.",
    "Then a bell rang twice in the distance. The crew turned to look at the empty horizon.",
    "Nobody had marked a bell on any chart of these waters.",
    "The helm was put over without a word. The bow came round slowly, as if it were listening "
      + "too.",
    "By sunrise the island had a shape, and by noon it had a name.",
  ]

  private let heading = "The crossing"
  private var rested: [String: Look] = [:]

  private func place(of words: String) -> CGRect? {
    let shown = things
    let line = shown.last { $0.name.isEmpty && $0.value == words }

    return (line ?? shown.last { $0.name == words })?.frame
  }

  private func remember(_ lines: [String]) {
    for line in lines {
      if let frame = place(of: line) { rested[line] = look(at: frame) }
    }
  }

  private func isLit(_ words: String) -> Bool {
    guard let frame = place(of: words), let before = rested[words] else { return false }

    return look(at: frame).difference(from: before) > 3
  }

  private func moves(_ words: String) -> Bool {
    guard let frame = place(of: words) else { return false }

    let before = look(at: frame)

    rest(0.8)

    return look(at: frame).difference(from: before) > 0.02
  }

  private func note(_ words: String) {
    XCTContext.runActivity(named: words) { _ in }
  }

  private func openTheBook() throws {
    try Epub(title: book, lines: lines).write(to: documents.appending(path: "\(book).epub"))
    begin()
    go(to: "Manga")
    press("Books")
    press(book)
    wait(for: "Reader settings")
    rest(1)
    keep("book")
    tell("book")
    remember([heading] + lines.prefix(3))
    press("Read aloud")
    wait(for: "Stop reading aloud")
    rest(0.8)
  }

  func testTheDeviceReadsFromTheTappedLine() throws {
    try openTheBook()
    keep("the device is ready")
    tell("the device is ready")
    press("Play")
    listen()
    press("Reader settings")
    until("the settings of the book") { shown("Pages").contains(where: \.isChosen) }
    rest(0.8)
    keep("book settings")
    tell("book settings")
    press("Scroll")
    until("one long page") { shown("Scroll").contains(where: \.isChosen) }
    press("Close")
    until("the closed settings") { shown("Scroll").isEmpty }
    rest(0.8)
    keep("book as one long page")
  }

  func testADownloadedVoiceReadsFromTheTappedLine() throws {
    try openTheBook()
    press("Read aloud settings")
    rest(0.8)
    keep("read aloud settings")
    tell("read aloud settings")
    press("Compare models")
    rest(0.8)
    press("Kokoro 82M")
    rest(0.5)
    keep("voice models")
    tell("voice models")
    press("Download")
    rest(1)
    keep("voice arrives")

    let ordered = Date()

    until("the voice", seconds: 120) { says("Choose a voice") }
    note("the voice took \(Date().timeIntervalSince(ordered)) s to arrive")
    XCTAssertTrue(try staysOutOfBackups("tts/models"))
    press("Heart, English · American · Female")
    rest(0.6)
    keep("voices")
    tell("voices")
    press("Start listening")
    listen()
  }

  private func listen() {
    let asked = Date()

    wait(for: "Stop reading aloud")
    until("the first words", seconds: 60) { isLit(heading) }
    note("the first words took \(Date().timeIntervalSince(asked)) s")
    keep("reading aloud")
    tell("reading aloud")

    guard let second = place(of: lines[1]) else { return XCTFail("the second line is gone") }

    at(CGPoint(x: second.minX + 40, y: second.minY + 14)).tap()

    let tapped = Date()

    until("the tapped line", seconds: 60) { isLit(lines[1]) }
    note("the tapped line took \(Date().timeIntervalSince(tapped)) s")
    keep("reading the tapped line")
    XCTAssertTrue(moves(lines[1]), "the marked words do not move on")
    XCTAssertEqual(state()?.title, book)
    until("the next line", seconds: 60) { isLit(lines[2]) }
    keep("reading the next line")
    press("Pause")
    until("the pause") { !shown("Play").isEmpty }
    rest(1)
    XCTAssertFalse(moves(lines[2]), "the words go on")
    press("Play")
    until("the voice to go on") { !shown("Pause").isEmpty }
    announce("call")
    until("the pause during a call") { !shown("Play").isEmpty }
    announce("hang-up")
    until("the voice after the call") { !shown("Pause").isEmpty }
    announce("unplug")
    until("the pause without headphones") { !shown("Play").isEmpty }
    press("Stop reading aloud")
    waitUntilGone("Stop reading aloud")
    XCTAssertEqual(state()?.title, "")
  }
}
