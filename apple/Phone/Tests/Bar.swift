import XCTest

extension FingerTest {
  private var top: CGFloat { screen.minY + (screen.height < 700 ? 140 : 110) }

  var isLaid: Bool {
    let size = screen.size

    return isTablet && size.width >= 700 && size.height >= 500 && size.width > size.height
  }

  private var own: Thing? {
    things.last { $0.kind == .button && $0.name.hasSuffix(" everything else") && !$0.frame.isEmpty }
  }

  private func isTab(_ thing: Thing) -> Bool {
    thing.frame.minY > screen.maxY - 130 && thing.frame.width < 200
  }

  private func tab(_ name: String) -> Thing? {
    things.last { $0.name == name && isTab($0) }
  }

  func title() -> Thing? {
    guard isLaid else { return own }

    let links = things.filter { $0.kind == .button && $0.frame.maxY < top }

    return links.first(where: \.isChosen) ?? links.first { $0.name == "More" }
  }

  func isAt(_ place: String) -> Bool {
    guard isLaid else {
      if let tab = tab(place) { return tab.isChosen }

      return shown(place).contains { $0.frame.minY < screen.minY + 200 }
    }

    return shown(place).contains { $0.isChosen || $0.frame.minY > top }
  }

  func pressOnThePage(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
    let thing = find(name, file: file, line: line) { isLaid ? $0.frame.minY > top : !isTab($0) }

    if let thing { at(spot(of: thing)).tap() }
  }

  func showPlaces(file: StaticString = #filePath, line: UInt = #line) {
    if !isLaid, title() == nil, let home = tab("Home") { at(home.middle).tap() }

    var bar: Thing?

    until("the bar", file: file, line: line) {
      bar = title()
      return bar != nil
    }
    guard !isLaid else { return }

    if let bar { at(bar.middle).tap() }
    until("the places", file: file, line: line) {
      !shown("Change profile").isEmpty || !shown("My lists").isEmpty
    }
    rest(0.5)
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

    if let tab = tab(place) { return at(tab.middle).tap() }

    showPlaces(file: file, line: line)
    if shown(place).isEmpty {
      drag(from: at(0.5, 0.8), down: -screen.height * 0.4)
      rest(0.6)
    }

    guard let chosen = find(place, file: file, line: line, { $0.kind == .button }) else {
      return
    }

    at(chosen.middle).tap()
    rest(0.4)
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
