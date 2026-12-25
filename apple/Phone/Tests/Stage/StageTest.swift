import XCTest

struct Heard {
  let method: String
  let host: String
  let path: String
  let query: [String: String]
  let body: [String: Any]
  let isKnown: Bool

  var isPicture: Bool {
    ["ico", "jpeg", "jpg", "png", "svg", "webp"].contains((path as NSString).pathExtension)
  }

  init?(_ written: [String: Any]) {
    guard let method = written["method"] as? String, let host = written["host"] as? String,
      let path = written["path"] as? String, let isKnown = written["known"] as? Bool
    else { return nil }

    self.method = method
    self.host = host
    self.path = path
    self.isKnown = isKnown
    query = written["query"] as? [String: String] ?? [:]
    body = written["body"] as? [String: Any] ?? [:]
  }
}

private struct Place {
  private static let folder = FileManager.default.temporaryDirectory

  private let link = folder.appending(path: "home-\(UUID().uuidString)")

  var home: URL { link.appending(path: "home") }
  private var target: URL { link.appendingPathExtension("own") }

  func open() throws {
    try FileManager.default.createDirectory(at: target, withIntermediateDirectories: true)
    try FileManager.default.createSymbolicLink(at: link, withDestinationURL: target)
  }

  func close() {
    for place in [link, target] { try? FileManager.default.removeItem(at: place) }
  }
}

private final class Reply: @unchecked Sendable {
  var data: Data?
}

class StageTest: FingerTest {
  static let name = "Robin"
  static let user = "test-user"
  static let password = "test-password"
  static let series = "Harbour Lights"

  private let stage = ProcessInfo.processInfo.environment["AKARU_STAGE"].flatMap(URL.init(string:))
  private var place = Place()

  var home: URL { place.home }
  var documents: URL { home.appending(path: "Documents") }

  var wishes: [String] = []

  override var arguments: [String] { ["--stage", stage?.absoluteString ?? ""] + wishes }
  override var environment: [String: String] { ["AKARU_HOME": home.path(percentEncoded: false)] }

  override func setUp() async throws {
    try await super.setUp()
    try XCTSkipIf(stage == nil, "the made-up services are not there")
    try place.open()
    try FileManager.default.createDirectory(at: documents, withIntermediateDirectories: true)
    if isTablet, ProcessInfo.processInfo.environment["AKARU_SIDEWAYS"] == "1" {
      XCUIDevice.shared.orientation = .landscapeLeft
    }
    tellStage("again")
  }

  override func tearDown() async throws {
    app.terminate()
    place.close()
    try await super.tearDown()
  }

  func moveHome() throws {
    let next = Place()

    try next.open()
    try FileManager.default.moveItem(at: home, to: next.home)
    place.close()
    place = next
  }

  private func ask(_ method: String, _ words: String) -> Data? {
    guard let stage else { return nil }

    var request = URLRequest(url: stage.appending(path: "stage/\(words)"), timeoutInterval: 20)
    let reply = Reply()
    let answered = DispatchSemaphore(value: 0)

    request.httpMethod = method
    URLSession.shared.dataTask(with: request) { data, response, _ in
      if (response as? HTTPURLResponse)?.statusCode == 200 { reply.data = data }
      answered.signal()
    }.resume()
    answered.wait()

    return reply.data
  }

  @discardableResult
  func tellStage(
    _ words: String, file: StaticString = #filePath, line: UInt = #line
  ) -> [String: Any] {
    guard let data = ask("POST", words) else {
      XCTFail("the stage did not do \(words)", file: file, line: line)
      return [:]
    }

    return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
  }

  func askStage(_ words: String) -> [String: Any] {
    let written = ask("GET", words).flatMap { try? JSONSerialization.jsonObject(with: $0) }

    return written as? [String: Any] ?? [:]
  }

  func heard(_ service: String) -> [Heard] {
    let written = ask("GET", "heard/\(service)").flatMap {
      try? JSONSerialization.jsonObject(with: $0) as? [[String: Any]]
    }

    return (written ?? []).compactMap(Heard.init)
  }

  func told(_ service: String, _ path: String) -> [Heard] {
    heard(service).filter { $0.method != "GET" && $0.path == path }
  }

  func checkUnderstood(
    by services: String..., file: StaticString = #filePath, line: UInt = #line
  ) {
    for service in services {
      let unknown = heard(service)
        .filter { !$0.isKnown && !(service == "strangers" && $0.isPicture) }
        .map { "\($0.method) \($0.host)\($0.path)" }

      XCTAssertEqual(unknown, [], "\(service) did not understand this", file: file, line: line)
    }
  }

  private func isInTheClear(_ thing: Thing) -> Bool {
    thing.middle.y > screen.minY + 60 && thing.middle.y < screen.maxY - bar
  }

  func starting(
    _ start: String, file: StaticString = #filePath, line: UInt = #line
  ) -> String {
    name(like: start, file: file, line: line) { $0.hasPrefix(start) }
  }

  func containing(
    _ part: String, file: StaticString = #filePath, line: UInt = #line
  ) -> String {
    name(like: part, file: file, line: line) { $0.contains(part) }
  }

  private func name(
    like words: String, file: StaticString, line: UInt, _ fits: (String) -> Bool
  ) -> String {
    var found: String?

    until("something like \(words)", file: file, line: line) {
      let likely = things.filter { fits($0.name) && !$0.frame.isEmpty }

      found = (likely.last { isInTheClear($0) } ?? likely.last)?.name
      return found != nil
    }

    return found ?? words
  }

  func connect(_ brand: String, file: StaticString = #filePath, line: UInt = #line) {
    press(brand, file: file, line: line)
    guard brand != "Plex" else {
      return press("Continue", file: file, line: line)
    }

    write("https://\(brand.lowercased()).example", in: "Server address", file: file, line: line)
    write(Self.user, in: "Username", file: file, line: line)
    write(Self.password, in: "Password", file: file, line: line)
    keep("sign in")
    tell("sign in")
    press("Sign in", file: file, line: line)
    waitUntilKeyboardLeaves(file: file, line: line)
    press("Continue", file: file, line: line)
  }

  func begin(
    withServer brand: String? = nil, file: StaticString = #filePath, line: UInt = #line
  ) {
    start()
    wait(for: "Get started", seconds: 40, file: file, line: line)
    press("Get started", file: file, line: line)
    introduce(Self.name, withServer: brand, file: file, line: line)
  }

  func introduce(
    _ name: String, withServer brand: String? = nil, file: StaticString = #filePath,
    line: UInt = #line
  ) {
    write(name, in: "Name", file: file, line: line)
    press("Continue", file: file, line: line)
    wait(for: "Pick a style", file: file, line: line)
    waitUntilKeyboardLeaves(file: file, line: line)
    press("Continue", file: file, line: line)
    wait(for: "Connect AniList", file: file, line: line)
    press("Skip for now", file: file, line: line)
    wait(for: "Add your media", file: file, line: line)

    if let brand {
      press("Media server", file: file, line: line)
      connect(brand, file: file, line: line)
      wait(for: "Add your media", file: file, line: line)
      press("Continue", file: file, line: line)
    } else {
      press("Skip for now", file: file, line: line)
    }

    wait(for: "Where to start", file: file, line: line)
    press("Go to Home", file: file, line: line)
    waitUntilGone("Where to start", file: file, line: line)
    rest(1)
  }
}

struct Planned: Decodable {
  let title: String
  let text: String
  let wait: Double
  let rings: Bool
}

struct State: Decodable {
  let files: Int
  let awake: Bool
  let title: String
  let artist: String
  let rate: Double
  let playback: Int
  let songs: Bool
  let jumps: Bool
  let reminders: [Planned]
}

extension StageTest {
  func announce(_ event: String) {
    CFNotificationCenterPostNotification(
      CFNotificationCenterGetDarwinNotifyCenter(),
      CFNotificationName("app.akaru.mobile.tests.\(event)" as CFString), nil, nil, true)
  }

  func state(file: StaticString = #filePath, line: UInt = #line) -> State? {
    let place = home.appending(path: "state.json")
    var state: State?

    try? FileManager.default.removeItem(at: place)
    announce("describe")
    until("the state of the app", file: file, line: line) {
      state = (try? Data(contentsOf: place)).flatMap {
        try? JSONDecoder().decode(State.self, from: $0)
      }
      return state != nil
    }

    return state
  }

  func leaveTitle(file: StaticString = #filePath, line: UInt = #line) {
    if isLaid {
      drag(from: at(CGPoint(x: screen.minX + 4, y: screen.midY)), across: 240)
    } else {
      press("Back", file: file, line: line)
    }
    until("the bar", file: file, line: line) { title() != nil }
    rest(0.6)
  }

  func staysOutOfBackups(_ folder: String) throws -> Bool {
    let place = home.appending(path: "Library/Application Support/Akaru/\(folder)")

    return try place.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup == true
  }

  func topmost(
    _ name: String, file: StaticString = #filePath, line: UInt = #line,
    _ fits: (Thing) -> Bool = { _ in true }
  ) -> Thing? {
    var found: Thing?

    until("the first \(name)", file: file, line: line) {
      let before = found?.frame

      found = shown(name).filter(fits).min { $0.frame.minY < $1.frame.minY }
      return found != nil && found?.frame == before
    }

    return found
  }

  func uncover(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
    let found = things.filter { $0.name == name }

    guard let keys = keyboard, found.isEmpty || found.contains(where: { $0.frame.maxY > keys.minY })
    else { return }

    drag(from: at(0.5, 0.16), down: -screen.height * 0.08)
    waitUntilKeyboardLeaves(file: file, line: line)
    rest(0.4)
  }

  func clear(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
    guard let field = field(name), !field.value.isEmpty else { return }

    at(CGPoint(x: field.frame.maxX - 8, y: field.frame.midY)).tap()
    waitForKeyboard(file: file, line: line)
    app.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: field.value.count))
    until("the empty field \(name)", file: file, line: line) {
      self.field(name)?.value.isEmpty == true
    }
  }

  func pressTopmost(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
    if let thing = topmost(name, file: file, line: line) { at(spot(of: thing)).tap() }
  }
}
