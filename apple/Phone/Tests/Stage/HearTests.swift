import XCTest

final class HearTests: StageTest {
  private let album = "Low Orbit"
  private let songs = ["Signal at Dusk", "The Last Frequency"]

  func testAnAlbumPlays() {
    begin(withServer: "Jellyfin")
    go(to: "Music")
    press("Albums")
    rest(1)
    keep("albums")
    tell("albums")
    press(starting(album))
    wait(for: songs[1])
    rest(1)
    keep("album")
    tell("album")
    press("Play")
    wait(for: "Open now playing")
    until("the song") { state()?.title == songs[0] }
    XCTAssertEqual(state()?.songs, true)
    XCTAssertEqual(state()?.jumps, false, "the lock screen jumps instead of changing the song")
    press("Open now playing")
    wait(for: "Close now playing")
    rest(1)
    keep("now playing")
    tell("now playing")
    if !shown("Lyrics").isEmpty { press("Lyrics") }
    rest(1)
    keep("lyrics")
    tell("lyrics")
    if !shown("Queue").isEmpty {
      press("Queue")
      until("the queue") {
        isLaid ? !shown("Close").isEmpty : shown("Queue").contains(where: \.isChosen)
      }
      rest(1)
      keep("queue")
      tell("queue")
      if isLaid {
        press("Close")
        until("the closed queue") { shown("Close").isEmpty }
      }
    }
    announce("call")
    until("the pause during a call") { !shown("Play").isEmpty }
    announce("hang-up")
    until("the song after the call") { !shown("Pause").isEmpty }
    announce("unplug")
    until("the pause without headphones") { !shown("Play").isEmpty }
    press("Play")
    until("the song to go on") { !shown("Pause").isEmpty }
    XCTAssertEqual(state()?.awake, false, "music keeps the screen on")
    press("Next")
    until("the second song") { state()?.title == songs[1] }
    keep("second song")
    press("Close now playing")
    waitUntilGone("Close now playing")
    checkUnderstood(by: "jellyfin", "strangers")
  }

  func testAChannelPlays() {
    begin(withServer: "Jellyfin")
    go(to: "Settings")
    press("Library and servers")
    reach("Show Live TV", across: isTablet ? 0.7 : 0.5)
    press("Show Live TV")
    until("the switch") { shown("Show Live TV").contains(where: \.isChosen) }
    go(to: "Live TV")
    wait(for: "Island One")
    rest(1)
    keep("live tv")
    tell("live tv")
    press(starting("Morning Ferry"))
    wait(for: "Close")
    rest(0.8)
    keep("programme")
    if isTablet {
      press("Close")
    } else {
      let title = shown("Close")[0].frame
      XCTAssertGreaterThan(shown("Record")[0].frame.midY, screen.height * 0.75)
      drag(from: at(CGPoint(x: screen.midX, y: title.midY)), down: 180)
    }
    waitUntilGone("Close")
    press("Channels")
    press("Watch Island One")
    until("the channel", seconds: 30) { !shown("Pause").isEmpty || !shown("Back").isEmpty }
    rest(4)
    keep("channel")
    tell("channel")
    pressControl("Back")
    wait(for: "Channels")
    until("the tuner to be given back") { !told("jellyfin", "/LiveStreams/Close").isEmpty }
    checkUnderstood(by: "jellyfin", "strangers")
  }
}
