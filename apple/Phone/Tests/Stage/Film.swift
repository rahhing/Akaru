import XCTest

extension StageTest {
  static let episodes = ["Opening Signal", "Second Signal", "The Long Pier", "Low Water"]

  var lies: Bool { screen.width > screen.height }

  var progress: Double {
    let line = things.first { $0.name == "Seek" }

    return (line.flatMap { Double($0.value) } ?? -100) / 100
  }

  func openSeries(
    showing words: String = episodes[0], file: StaticString = #filePath, line: UInt = #line
  ) {
    go(to: "Libraries", file: file, line: line)
    reach("Series", file: file, line: line) { $0.kind == .button }
    if let tile = find("Series", file: file, line: line, { $0.kind == .button }) {
      at(spot(of: tile)).tap()
    }
    rest(1.2)
    press(Self.series, file: file, line: line)
    wait(for: words, file: file, line: line)
    rest(1)
  }

  func choose(
    _ setting: String, on: Bool, file: StaticString = #filePath, line: UInt = #line
  ) {
    go(to: "Settings", file: file, line: line)
    press("Playback", file: file, line: line)
    reach(setting, file: file, line: line)
    press(setting, file: file, line: line)
    until("the setting", file: file, line: line) {
      shown(setting).contains { $0.isChosen == on }
    }
    rest(0.4)
    keep(setting)
    if !isTablet { press("Back", file: file, line: line) }
  }

  func choose(look: String) {
    let isChosen = {
      self.things.contains {
        $0.name == look && $0.isChosen || $0.name == "Controls" && $0.value == look
      }
    }

    go(to: "Settings")
    press("Playback")
    wait(for: "Player look")
    rest(0.6)
    if shown(look).isEmpty { press("Controls") }
    press(look)
    until("the look \(look)", seconds: 5, isChosen)
    rest(0.4)
    keep("look \(look)")
    if !isTablet { press("Back") }
  }

  func turn(_ side: UIDeviceOrientation) {
    XCUIDevice.shared.orientation = side
    until("the turn") { lies == side.isLandscape }
    rest(1.2)
  }

  func name(of episode: Int) -> String { "Episode \(episode + 1), \(Self.episodes[episode])" }

  func play(_ episode: Int, file: StaticString = #filePath, line: UInt = #line) {
    reach("Play \(name(of: episode))", file: file, line: line)
    press("Play \(name(of: episode))", file: file, line: line)
    waitForFilm(file: file, line: line)
  }

  func waitForFilm(
    after start: Double = 0.01, file: StaticString = #filePath, line: UInt = #line
  ) {
    until("the film", seconds: 30, file: file, line: line) {
      if isBareFilm { touchThePicture() }
      return progress > start
    }
  }

  func waitForNext(_ episode: Int, file: StaticString = #filePath, line: UInt = #line) {
    until(name(of: episode), seconds: 30, file: file, line: line) {
      showControls(file: file, line: line)
      return says(Self.episodes[episode]) && (0.005...0.4).contains(progress)
    }
  }

  func shows(ending: String) -> Bool {
    things.contains { $0.name.hasSuffix(ending) && !$0.frame.isEmpty }
  }

  private var isBareFilm: Bool {
    let names = Set(things.map(\.name).filter { !$0.isEmpty })

    guard !names.contains("Seek") else { return false }
    return names.count < 5 || !names.isDisjoint(with: ["Subtitles", "Picture and sound"])
  }

  private func touchThePicture() {
    at(0.5, isTablet && !lies ? 0.32 : 0.257).tap()
    rest(0.6)
  }

  func showControls(file: StaticString = #filePath, line: UInt = #line) {
    if Set(things.map(\.name)).isSuperset(of: ["Seek", "Pause"]) { touchThePicture() }
    until("the controls", file: file, line: line) {
      guard shown("Seek").isEmpty else { return true }

      touchThePicture()
      return !shown("Seek").isEmpty
    }
  }

  func pressControl(
    _ names: String..., file: StaticString = #filePath, line: UInt = #line
  ) {
    showControls(file: file, line: line)

    guard let name = names.first(where: { !shown($0).isEmpty }) else {
      keep("no \(names[0])")
      tell("no \(names[0])")
      return XCTFail("the controls have no \(names)", file: file, line: line)
    }

    press(name, file: file, line: line)
  }

  func pause(file: StaticString = #filePath, line: UInt = #line) {
    pressControl("Pause", file: file, line: line)
    until("the pause", file: file, line: line) { !shown("Play").isEmpty }
  }

  func goOn(file: StaticString = #filePath, line: UInt = #line) {
    pressControl("Play", file: file, line: line)
    until("the film to go on", file: file, line: line) { !shown("Pause").isEmpty }
  }

  func seek(to share: Double, file: StaticString = #filePath, line: UInt = #line) {
    showControls(file: file, line: line)

    guard let line = find("Seek", file: file, line: line) else { return }

    let from = CGPoint(
      x: line.frame.minX + line.frame.width * progress.clamped(to: 0.01...0.99),
      y: line.frame.midY)

    drag(from: at(from), across: line.frame.width * (share - progress))
  }

  func leaveFilm(file: StaticString = #filePath, line: UInt = #line) {
    pressControl("Back", file: file, line: line)
    until("the title page", file: file, line: line) {
      shown("Seek").isEmpty && shows(ending: " watched")
    }
    rest(0.6)
  }
}

extension Double {
  fileprivate func clamped(to room: ClosedRange<Double>) -> Double {
    min(max(self, room.lowerBound), room.upperBound)
  }
}
