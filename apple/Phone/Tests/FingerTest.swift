import XCTest

struct Thing {
  let name: String
  let value: String
  let kind: XCUIElement.ElementType
  let frame: CGRect
  let isChosen: Bool

  var middle: CGPoint { CGPoint(x: frame.midX, y: frame.midY) }

  init(_ snapshot: any XCUIElementSnapshot) {
    name = snapshot.label
    value = snapshot.value.map { "\($0)" } ?? ""
    kind = snapshot.elementType
    frame = snapshot.frame
    isChosen = snapshot.isSelected || ([.button, .switch].contains(kind) && value == "1")
  }
}

@MainActor
class FingerTest: XCTestCase {
  let app = XCUIApplication()

  var arguments: [String] { ["--offline"] }

  override func setUp() async throws {
    continueAfterFailure = false
    XCUIDevice.shared.orientation = .portrait
  }

  func start(_ more: String..., file: StaticString = #filePath, line: UInt = #line) {
    guard let fence = Bundle(for: FingerTest.self).path(
      forResource: "OnlyThisMac", ofType: nil, inDirectory: "Frameworks/OnlyThisMac.framework")
    else {
      XCTFail("the app would reach the network", file: file, line: line)
      return
    }

    app.launchArguments = ["--silent"] + arguments + more
    app.launchEnvironment = ["DYLD_INSERT_LIBRARIES": fence]
    app.launch()
  }

  var screen: CGRect { app.frame }

  var isTablet: Bool { UIDevice.current.userInterfaceIdiom == .pad }

  var things: [Thing] {
    guard let root = try? app.snapshot() else { return [] }

    var found: [Thing] = []
    var open: [any XCUIElementSnapshot] = [root]

    while let next = open.popLast() {
      found.append(Thing(next))
      open.append(contentsOf: next.children.reversed())
    }

    return found
  }

  func shown(_ name: String) -> [Thing] {
    let screen = screen

    return things.filter { $0.name == name && !$0.frame.isEmpty && screen.contains($0.middle) }
  }

  func says(_ words: String) -> Bool {
    things.contains { $0.name.contains(words) || $0.value.contains(words) }
  }

  func until(
    _ what: String, seconds: TimeInterval = 15, file: StaticString = #filePath, line: UInt = #line,
    _ ready: () -> Bool
  ) {
    let end = Date(timeIntervalSinceNow: seconds)

    while !ready() {
      guard Date() < end else {
        keep("stuck \(what)")
        XCTFail("waited for \(what)", file: file, line: line)
        return
      }
      rest(0.15)
    }
  }

  func rest(_ seconds: TimeInterval) {
    RunLoop.current.run(until: Date(timeIntervalSinceNow: seconds))
  }

  func wait(
    for words: String, seconds: TimeInterval = 15, file: StaticString = #filePath,
    line: UInt = #line
  ) {
    until("the words \(words)", seconds: seconds, file: file, line: line) { says(words) }
  }

  func waitUntilGone(
    _ words: String, seconds: TimeInterval = 15, file: StaticString = #filePath,
    line: UInt = #line
  ) {
    until("the end of \(words)", seconds: seconds, file: file, line: line) { !says(words) }
  }

  func find(
    _ name: String, seconds: TimeInterval = 15, file: StaticString = #filePath,
    line: UInt = #line, _ fits: (Thing) -> Bool = { _ in true }
  ) -> Thing? {
    var found: Thing?

    until(name, seconds: seconds, file: file, line: line) {
      found = shown(name).last(where: fits)
      return found != nil
    }

    return found
  }

  func press(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
    guard let thing = find(name, file: file, line: line) else { return }

    at(thing.middle).tap()
  }

  func reach(
    _ name: String, across: CGFloat = 0.5, file: StaticString = #filePath, line: UInt = #line,
    _ fits: (Thing) -> Bool = { _ in true }
  ) {
    let screen = screen
    let clear = screen.insetBy(dx: 0, dy: screen.height * 0.18)
    var tries = 0

    while !things.contains(where: { $0.name == name && fits($0) && clear.contains($0.middle) }) {
      guard tries < 20 else {
        keep("no \(name)")
        XCTFail("found no \(name)", file: file, line: line)
        return
      }
      drag(from: at(across, 0.65), down: -screen.height * 0.3)
      tries += 1
    }
  }

  func hold(
    _ name: String, seconds: TimeInterval = 0.8, file: StaticString = #filePath,
    line: UInt = #line
  ) {
    guard let thing = find(name, file: file, line: line) else { return }

    at(thing.middle).press(forDuration: seconds)
  }

  func at(_ point: CGPoint) -> XCUICoordinate {
    app.coordinate(withNormalizedOffset: .zero)
      .withOffset(CGVector(dx: point.x - screen.minX, dy: point.y - screen.minY))
  }

  func at(_ across: CGFloat, _ down: CGFloat) -> XCUICoordinate {
    app.coordinate(withNormalizedOffset: CGVector(dx: across, dy: down))
  }

  func drag(
    from start: XCUICoordinate, across: CGFloat = 0, down: CGFloat = 0, flung: Bool = false
  ) {
    let end = start.withOffset(CGVector(dx: across, dy: down))

    start.press(
      forDuration: 0.01, thenDragTo: end, withVelocity: flung ? .fast : .slow,
      thenHoldForDuration: flung ? 0 : 0.2)
  }

  func write(
    _ text: String, in field: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    press(field, file: file, line: line)
    until("the keyboard for \(field)", seconds: 8, file: file, line: line) {
      app.keyboards.firstMatch.exists
    }
    app.typeText(text)
  }

  func keep(_ name: String) {
    let picture = XCUIScreen.main.screenshot()
    let kept = XCTAttachment(screenshot: picture)

    kept.name = name
    kept.lifetime = .keepAlways
    add(kept)
    store(picture.image, as: name)
  }

  func tell(_ name: String) {
    guard let folder = pictures else { return }

    let lines = things.filter { !$0.name.isEmpty || !$0.value.isEmpty }.map { thing in
      let frame = thing.frame.integral
      let place = "\(Int(frame.minX)),\(Int(frame.minY)) \(Int(frame.width))x\(Int(frame.height))"

      return "\(thing.kind.rawValue)\t\(place)\t\(thing.name)\t\(thing.value)\(thing.isChosen ? "\t*" : "")"
    }

    try? lines.joined(separator: "\n").write(
      to: folder.appending(path: fileName(name)).appendingPathExtension("txt"), atomically: true,
      encoding: .utf8)
  }

  private var pictures: URL? {
    ProcessInfo.processInfo.environment["AKARU_PICTURES"].map { URL(filePath: $0) }
  }

  private func fileName(_ name: String) -> String {
    String(name.map { $0.isLetter || $0.isNumber ? $0 : "-" })
  }

  private func store(_ image: UIImage, as name: String) {
    guard let folder = pictures else { return }

    let longest = max(image.size.width, image.size.height) * image.scale
    let share = min(1, 1600 / longest) * image.scale
    let size = CGSize(width: image.size.width * share, height: image.size.height * share)
    let file = folder.appending(path: fileName(name)).appendingPathExtension("jpg")

    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    format.opaque = true
    let kept = UIGraphicsImageRenderer(size: size, format: format).image { _ in
      image.draw(in: CGRect(origin: .zero, size: size))
    }

    do {
      try kept.jpegData(compressionQuality: 0.85)?.write(to: file)
    } catch {
      XCTFail("\(name) was not kept: \(error)")
    }
  }
}
