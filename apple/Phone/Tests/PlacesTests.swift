import XCTest

final class PlacesTests: FingerTest {
  func testEveryPlaceOpensFromTheSheet() {
    let places = [
      ("Stats", "Time spent watching"),
      ("Extensions", "No extensions installed"),
      ("Match inbox", "Library folders"),
      ("Libraries", "On this device"),
      ("Discover", "Placeholder title 1"),
      ("Schedule", "Following"),
      ("Manga", "Offline mode is on"),
      ("Novels", "Light novels"),
      ("Music", "No artists yet"),
      ("My lists", "Watching"),
      ("Downloads", "Nothing is downloading"),
      ("Settings", "Look and feel"),
      ("Home", "Continue watching"),
    ]

    start()
    wait(for: "Glass Harbor", seconds: 40)

    for (place, words) in places {
      go(to: place)
      until("the bar of \(place)") { isAt(place) }
      wait(for: words)
      rest(0.8)
      keep("place \(place)")
    }
  }

  private func height(of words: String) -> CGFloat? {
    things.first { $0.name.contains(words) || $0.value.contains(words) }?.frame.minY
  }

  func testAPulledPageReturnsToItsTop() {
    let pages = [
      ("Stats", "Watched in Akaru"),
      ("Schedule", "Following"),
      ("My lists", "Watching"),
      ("Libraries", "On this device"),
      ("Home", "Continue watching"),
    ]

    start()
    wait(for: "Glass Harbor", seconds: 40)

    for (place, words) in pages {
      var top: CGFloat?

      go(to: place)
      until("the bar of \(place)") { isAt(place) }
      until("\(place) at rest") {
        let before = top

        top = height(of: words)
        return top != nil && top == before
      }

      guard let top else { return }

      for pull in 1...3 {
        drag(from: at(0.5, 0.35), down: 0.5 * screen.height)
        until("the top of \(place) after pull \(pull)") {
          height(of: words).map { abs($0 - top) < 1 } ?? false
        }
      }
    }
  }

  func testEverySettingsSectionOpensAndBackReturns() {
    let sections = [
      ("Look and feel", "Titles as huge words"),
      ("Home", "Choose how Home looks."),
      ("Library and servers", "Akaru watches these folders for new files."),
      ("Media sources", "A debrid service turns torrents into fast streams and downloads."),
      ("Playback", "How the buttons are laid out over the video."),
      ("Reading", "Choose a voice for books and novels."),
      ("Streaming and downloads", "Prefer dubbed episodes"),
      ("Accounts and sharing", "Profiles and trackers"),
      ("About", "Third-party licenses"),
    ]

    start("--route", "settings")
    wait(for: "Accounts and sharing", seconds: 40)

    for (section, words) in sections {
      pressOnThePage(section)
      wait(for: words)
      rest(0.6)
      keep("settings \(section)")

      if section == "Playback" {
        XCTAssertEqual(says("Small window when you leave Akaru"), hasSmallWindow)
      }
      if !isTablet {
        press("Back")
        waitUntilGone(words)
        wait(for: "Accounts and sharing")
      }
    }
  }

  func testSpotlightFindsATitleAndBackReturnsHome() {
    start()
    wait(for: "Glass Harbor", seconds: 40)
    press("Search")
    write("orbit", in: "Search")
    wait(for: "Orbit of Ash")
    rest(0.8)
    keep("spotlight")
    press("Details")
    wait(for: "0 of 12 watched")
    rest(0.8)
    keep("spotlight opens the title")
    press("Back")
    wait(for: "Continue watching")
    until("the bar of Home") { isAt("Home") }
    until("the episode of the title in the middle") { episodeFits }
    keep("back at Home")
  }

  func testAdvancedSearchFilters() {
    start()
    wait(for: "Glass Harbor", seconds: 40)
    press("Search")
    press("Advanced search")
    if !isLaid {
      wait(for: "Filters")
      rest(0.8)
      keep("advanced search")
      press("Filters")
      until("the end of the keyboard") { !app.keyboards.firstMatch.exists }
    }
    wait(for: "Not in my library")
    rest(0.6)
    keep("filters")
    press("Films")
    until("the chosen kind") { shown("Films").contains(where: \.isChosen) }
    keep("filters for films")
  }

  func testAccountsAndProfiles() {
    start("--route", "settings:sharing")
    wait(for: "Profiles and trackers", seconds: 40)
    press("Profiles and accounts, Manage")
    wait(for: "Connect AniList")
    rest(0.8)
    keep("accounts")
    press(isTablet ? "Accounts and sharing" : "Back")
    wait(for: "Profiles and trackers")
    showPlaces()
    press("Local")
    wait(for: "Switch profile")
    rest(0.5)
    keep("profile menu")
    press("Switch profile")
    wait(for: "Who’s watching?")
    rest(0.6)
    keep("profiles")
    press("Back to Akaru")
    waitUntilGone("Who’s watching?")
    showPlaces()
    press("Local")
    press("Add profile")
    wait(for: "Make it yours")
    rest(0.6)
    keep("new profile")
  }

  func testLiveTVJoinsThePlaces() {
    start("--route", "settings:library")
    wait(for: "Unmatched files", seconds: 40)
    reach("Show Live TV", across: isTablet ? 0.7 : 0.5) { $0.kind == .switch }
    press("Show Live TV")
    until("the switch") { shown("Show Live TV").contains(where: \.isChosen) }
    go(to: "Live TV")
    wait(for: "No channels yet")
    rest(0.6)
    keep("live tv")
  }

  func testTheHomeMenu() {
    let panels = [
      ("Pick for tonight", "Up to three titles you can play right now."),
      ("Smart shelves", "Choose what goes on the shelf"),
      ("Playlists", "There are no video playlists on your servers."),
      ("Queue", "The queue is empty."),
    ]

    start()
    wait(for: "Glass Harbor", seconds: 40)

    for (panel, words) in panels {
      if shown("Home menu").isEmpty { reach("Home menu") }
      press("Home menu")
      press(panel)
      wait(for: words)
      rest(0.8)
      keep("home menu \(panel)")
      press("Close")
      waitUntilGone(words)
    }
  }

  func testNotificationsOpenAndClose() {
    start()
    wait(for: "Glass Harbor", seconds: 40)
    press("Notifications")
    wait(for: "No notifications yet")
    rest(0.6)
    keep("notifications")
    press("Close notifications")
    waitUntilGone("No notifications yet")
  }

  func testTheTabsOfDownloads() {
    let tabs = [
      ("Saved", "Nothing saved offline yet"),
      ("Rules", "No download rules yet"),
      ("Trip", "Take your next episodes with you"),
      ("Connections", "Check servers"),
      ("Queue", "Nothing is downloading"),
    ]

    start("--route", "downloads")
    wait(for: "Nothing is downloading", seconds: 40)

    for (tab, words) in tabs {
      press(tab)
      wait(for: words)
      rest(0.6)
      keep("downloads \(tab)")
    }
  }

  func testExtensionsAndTheirMarketplace() {
    start()
    wait(for: "Glass Harbor", seconds: 40)
    go(to: "Extensions")
    wait(for: "No extensions installed")
    press("Browse")
    wait(for: "Install")
    rest(0.8)
    keep("marketplace")
    press("Installed")
    wait(for: "No extensions installed")
  }

  func testTheBellKeepsClearOfAPageOnItsSide() throws {
    try XCTSkipIf(isTablet, "a tablet has room for both")

    let head = ["Notifications", "Local and everything else"]

    start()
    wait(for: "Glass Harbor", seconds: 40)
    XCUIDevice.shared.orientation = .landscapeLeft
    until("the turn") { screen.width > screen.height }
    rest(1)
    for (place, words) in [
      ("Libraries", "On this device"),
      ("My lists", "Filters"),
      ("Downloads", "Nothing is downloading"),
      ("Match inbox", "Library folders"),
      ("Extensions", "Add repository"),
    ] {
      go(to: place)
      wait(for: words)
      rest(0.6)
      keep("\(place) on its side")

      let things = things
      let own = things.filter { head.contains($0.name) }
      let covered = things.filter { thing in
        !thing.name.isEmpty && !head.contains(thing.name) && thing.frame.height < 100
          && own.contains { $0.frame.intersects(thing.frame) }
      }

      XCTAssertEqual(own.count, 2, "\(place): the bell is gone")
      XCTAssertTrue(covered.isEmpty, "\(place): the bell lies on \(covered.map(\.name))")
    }
  }
}
