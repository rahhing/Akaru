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
    press(Self.series, file: file, line: line)
    wait(for: words, file: file, line: line)
    rest(1)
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
    until("the film", seconds: 30, file: file, line: line) { progress > start }
  }

  func shows(ending: String) -> Bool {
    things.contains { $0.name.hasSuffix(ending) && !$0.frame.isEmpty }
  }

  func showControls(file: StaticString = #filePath, line: UInt = #line) {
    for _ in 0..<4 where shown("Seek").isEmpty {
      at(0.5, 0.25).tap()
      rest(0.6)
    }
    until("the controls", file: file, line: line) { !shown("Seek").isEmpty }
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
