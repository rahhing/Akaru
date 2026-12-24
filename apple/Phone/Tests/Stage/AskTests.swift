import XCTest

final class AskTests: StageTest {
  func testASeasonIsRequested() {
    begin()
    go(to: "Settings")
    press("Library and servers")
    reach("Requests, Manage", across: isTablet ? 0.7 : 0.5)
    press("Requests, Manage")
    write("https://seerr.example", in: "Server address")
    press("Check")
    uncover("Email")
    write("viewer@example.invalid", in: "Email")
    uncover("Password")
    write("made-up", in: "Password")
    keep("seerr sign in")
    tell("seerr sign in")
    uncover("Connect")
    press("Connect")
    wait(for: "Disconnect")
    rest(1)
    keep("seerr connected")
    tell("seerr connected")
    go(to: "Discover")
    press(starting("AniList"))
    press("Movies & TV")
    until("the wish") { things.contains { $0.name.hasPrefix("Northern Line") } }
    rest(1)
    keep("movies and tv")
    tell("movies and tv")

    let wish = starting("Northern Line")

    reach(wish)
    press(wish)
    wait(for: "Seasons")
    rest(1)
    press("Season 2")
    until("the request button") { !shown("Request 1 season").isEmpty }
    keep("seerr request")
    tell("seerr request")
    press("Request 1 season")
    until("the request on Seerr") { !told("seerr", "/api/v1/request").isEmpty }
    rest(1)
    keep("seerr after the request")

    let request = told("seerr", "/api/v1/request").first?.body

    XCTAssertEqual(request?["mediaId"] as? Int, 1399)
    XCTAssertEqual(request?["seasons"] as? [Int], [2])
    checkUnderstood(by: "seerr", "strangers")
  }
}
