import XCTest

final class OwnTests: StageTest {
  private let folder = "Harbour Lights"
  private let film = "Harbour Lights - 01.mkv"
  private let later = "Winter Orchard - 01.mkv"
  private let own = "Akaru’s folder"
  private let manga = "Paper Boats"

  private func putIn(_ film: String, folder: String) throws {
    let props = try XCTUnwrap(ProcessInfo.processInfo.environment["AKARU_PROPS"])
    let inside = documents.appending(path: folder)

    try FileManager.default.createDirectory(at: inside, withIntermediateDirectories: true)
    try FileManager.default.copyItem(
      at: URL(filePath: props).appending(path: "clip-120.mkv"), to: inside.appending(path: film))
  }

  private func numberOfFolders() -> Int {
    things.filter { $0.name == own && $0.kind == .staticText }.count
  }

  private func openFolders() {
    go(to: "Match inbox")
    press("Library folders")
    wait(for: "Scan again")
    rest(0.8)
  }

  private func pullTheStrip(of field: String) {
    guard !isTablet, let strip = self.field(field) else { return }

    drag(from: at(CGPoint(x: screen.width * 0.8, y: strip.middle.y)), across: -200)
    rest(0.6)
  }

  private func nameTheFilm() {
    press(film)
    wait(for: "1 selected")
    rest(0.8)

    let field = isTablet && !isLaid ? "AniList or TMDB" : "AniList or TMDB number"

    pullTheStrip(of: field)
    write("1", in: field)
    pullTheStrip(of: field)
    press("Use this number")
    wait(for: "Apply")
    waitUntilKeyboardLeaves()
    rest(0.8)
    keep("match change")
    tell("match change")
    press("Apply")
    wait(for: "Nothing to review")
  }

  private func playTheFilm() {
    go(to: "Libraries")
    press("All titles")
    until("the film in its library") { shown(folder).contains { $0.kind == .button } }
    rest(1)
    keep("library with the own film")
    tell("library with the own film")
    press(folder)
    until("the title page") { things.contains { $0.name.hasPrefix("Play Episode 1") } }
    rest(1)
    keep("title of the own film")

    let episode = starting("Play Episode 1")

    reach(episode)
    press(episode)
    waitForFilm(after: 0.02)
    rest(0.6)
    keep("own film")
    pressControl("Back")
    until("the title page again") { shown("Seek").isEmpty && says("Details") }
  }

  func testAFilmOfItsOwnFolderPlaysAndSurvivesAMove() throws {
    begin()
    connectAniList()
    try putIn(film, folder: folder)
    go(to: "Home")
    go(to: "Match inbox")
    wait(for: film, seconds: 30)
    rest(1)
    keep("match inbox with a film")
    tell("match inbox with a film")
    XCTAssertTrue(says("\(own)/\(folder)"))
    openFolders()
    keep("own folder")
    tell("own folder")
    XCTAssertEqual(numberOfFolders(), 1)
    XCTAssertFalse(says("Remove"))
    press("Close")
    waitUntilGone("Scan again")
    nameTheFilm()
    playTheFilm()

    app.terminate()
    try moveHome()
    start()
    until("the bar of Home", seconds: 40) { isAt("Home") }
    rest(1)
    openFolders()
    keep("own folder after the move")
    XCTAssertEqual(numberOfFolders(), 1)
    XCTAssertFalse(says("The last scan didn’t finish"))
    press("Close")
    waitUntilGone("Scan again")
    wait(for: "Nothing to review")
    playTheFilm()
    leaveTitle()
    try putIn(later, folder: "Winter Orchard")
    go(to: "Match inbox")
    wait(for: later, seconds: 30)
    rest(0.6)
    keep("match inbox after the move")
    checkUnderstood(by: "anilist", "numbers", "strangers")
  }

  func testAProfileMadeLaterHasTheFolderToo() {
    begin()
    lockTheProfile()
    app.terminate()
    start()
    wait(for: "Who’s watching?", seconds: 40)
    rest(1)
    keep("start with a locked profile")
    if let name = find("Add profile", { $0.kind == .staticText }) { at(spot(of: name)).tap() }
    introduce("Sasha")
    openFolders()
    keep("own folder of a second profile")
    tell("own folder of a second profile")
    XCTAssertEqual(numberOfFolders(), 1)
    XCTAssertFalse(says("Remove"))
    checkUnderstood(by: "strangers")
  }

  private func putAMangaIn() throws {
    let inside = documents.appending(path: manga)
    let colors: [UIColor] = [
      .systemRed, .systemGreen, .systemBlue, .systemYellow, .systemPurple, .systemOrange,
      .systemTeal, .systemPink,
    ]

    try FileManager.default.createDirectory(at: inside, withIntermediateDirectories: true)
    for (index, color) in colors.enumerated() {
      let page = CGRect(x: 0, y: 0, width: 600, height: 900)
      let picture = UIGraphicsImageRenderer(bounds: page).pngData { context in
        color.setFill()
        context.fill(page)
      }

      try picture.write(to: inside.appending(path: "\(index + 1).png"))
    }
  }

  private func openTheManga() {
    go(to: "Manga")

    let card = starting(manga)

    reach(card)
    press(card)
    wait(for: "Reader settings")
    waitUntilGone("Loading page")
    rest(0.8)
  }

  func testThePlaceInAnOwnMangaSurvivesAMove() throws {
    try putAMangaIn()
    begin()
    go(to: "Manga")
    wait(for: "On this device")
    rest(1)
    keep("own manga")
    tell("own manga")
    openTheManga()

    let first = look(at: picture)

    keep("own manga first page")
    drag(from: at(0.7, 0.5), across: -screen.width * 0.35)
    until("the second page") { look(at: picture).difference(from: first) > 10 }
    waitUntilGone("Loading page")
    rest(1)

    let second = look(at: picture)

    keep("own manga second page")
    showReaderBar()
    press("Close the reader")
    wait(for: "Continue reading")
    rest(0.6)
    keep("own manga with its place")
    tell("own manga with its place")

    app.terminate()
    try moveHome()
    start()
    until("the bar of Home", seconds: 40) { isAt("Home") }
    rest(1)
    go(to: "Manga")
    wait(for: "Continue reading")
    openTheManga()
    XCTAssertLessThan(look(at: picture).difference(from: second), 2, "another page is open")
    keep("own manga after the move")
  }
}
