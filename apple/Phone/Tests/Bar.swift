import XCTest

extension FingerTest {
  private var top: CGFloat { screen.minY + (screen.height < 700 ? 140 : 110) }

  var isLaid: Bool {
    let size = screen.size

    return isTablet && size.width >= 700 && size.height >= 500 && size.width > size.height
  }

  func title() -> Thing? {
    guard !isLaid else {
      let links = things.filter { $0.kind == .button && $0.frame.maxY < top }

      return links.first(where: \.isChosen) ?? links.first { $0.name == "More" }
    }

    let foot = screen.maxY - 130

    return things.last { thing in
      thing.kind == .button && thing.frame.minY > foot && thing.frame.minX < 90
        && thing.frame.width > 100
    }
  }

  func isAt(_ place: String) -> Bool {
    guard isLaid else { return title()?.name == place }

    return shown(place).contains { $0.isChosen || $0.frame.minY > top }
  }

  func pressOnThePage(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
    let thing = find(name, file: file, line: line) { !isLaid || $0.frame.minY > top }

    if let thing { at(spot(of: thing)).tap() }
  }

  func showPlaces(file: StaticString = #filePath, line: UInt = #line) {
    var bar: Thing?

    until("the bar", file: file, line: line) {
      bar = title()
      return bar != nil
    }
    guard !isLaid else { return }

    if let bar { at(bar.middle).tap() }
    until("the places", file: file, line: line) { !shown("My lists").isEmpty }
    rest(0.4)
  }

  private func goAlongTheTop(to place: String, file: StaticString, line: UInt) {
    let isInTheBar = { (thing: Thing) in thing.kind == .button && thing.frame.maxY < self.top }

    until("the bar", file: file, line: line) { title() != nil }
    if let chosen = shown(place).first(where: isInTheBar) {
      return at(chosen.middle).tap()
    }
    if let more = find("More", file: file, line: line, isInTheBar) { at(more.middle).tap() }
    if let chosen = find(place, file: file, line: line, { $0.kind == .button }) {
      at(chosen.middle).tap()
    }
  }

  func go(to place: String, file: StaticString = #filePath, line: UInt = #line) {
    guard !isLaid else { return goAlongTheTop(to: place, file: file, line: line) }

    showPlaces(file: file, line: line)

    let foot = title()?.frame.minY ?? screen.maxY

    guard let chosen = find(place, file: file, line: line, { $0.frame.maxY <= foot }) else {
      return
    }

    at(chosen.middle).tap()
  }

  var episodeFits: Bool {
    let episodes = ["Glass Harbor": "episode 2", "Orbit of Ash": "episode 3"]
    let things = things

    guard let offer = things.first(where: { $0.name.hasPrefix("Resume episode") }),
      let featured = things.first(where: {
        $0.kind == .button && episodes[$0.name] != nil && $0.frame.width > 300
      }), let episode = episodes[featured.name]
    else { return true }

    return offer.name.hasSuffix(episode)
  }
}
