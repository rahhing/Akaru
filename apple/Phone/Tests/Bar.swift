import XCTest

extension FingerTest {
  func title() -> Thing? {
    let foot = screen.maxY - 130

    return things.last { thing in
      thing.kind == .button && thing.frame.minY > foot && thing.frame.minX < 90
        && thing.frame.width > 100
    }
  }

  func showPlaces(file: StaticString = #filePath, line: UInt = #line) {
    var bar: Thing?

    until("the bar", file: file, line: line) {
      bar = title()
      return bar != nil
    }
    if let bar { at(bar.middle).tap() }
    until("the places", file: file, line: line) { !shown("My lists").isEmpty }
    rest(0.4)
  }

  func go(to place: String, file: StaticString = #filePath, line: UInt = #line) {
    showPlaces(file: file, line: line)

    let foot = title()?.frame.minY ?? screen.maxY

    guard let chosen = find(place, file: file, line: line, { $0.frame.maxY <= foot }) else {
      return
    }

    at(chosen.middle).tap()
  }
}
