# Part 8: Phones and tablets

The phone and tablet version of Akaru is the same interface as the desktop app, laid out again for
a finger. The Rust core, the pages, the nine styles, the glow, the player and the readers are
shared; what changes is how a page is arranged on a small upright screen.

## 8.1 How a form is chosen

`Form` (`crates/akaru-ui/ui/form.slint`) is the only place that decides. Rust sets `touch`, the
window size and the safe edges; everything else is derived.

| Name | True when |
|---|---|
| `touch` | Akaru was built for a phone or tablet, or started with `--touch` |
| `phone` | touch, and the window is upright, narrower than 700 px or lower than 500 px |
| `slim` | a phone form narrower than 600 px |
| `roomy` | a phone form at least 600 px in both directions: an upright tablet |
| `sideways` | a phone form lying on its side |

A tablet lying on its side keeps the desktop layout with larger targets and all nine styles. An
upright tablet uses the phone form with wider margins and larger type. Pages ask `Form`, never the
window size or the operating system.

A small window of Akaru on an iPad takes the form of a phone. Since iPadOS 26 the buttons that close
and size such a window lie over its upper left corner; `Form.safe` begins below them.

## 8.2 Styles

Seven of the nine styles have a phone form. Stage and Magazine need a wide window: they are left
out on phones, and a profile that uses one of them gets Deck there. The stored choice stays, so the
desktop app keeps it.

| Style | On a phone |
|---|---|
| Floating | **Deck**, the default: one large card in the middle and its neighbours at the edges, the name of the page at the thumb |
| Poster | **Cover**: one cover fills the screen |
| Cinema | the picture bleeds under the words, a row of words as the bar |
| Compact | **List**: dense rows, sections at the foot |
| Big type | the names of the titles are the page |
| Mosaic | one column of tiles |
| Today | the day of the week and what airs on it |

A phone form is a folder: `styles/<key>/phone/home.slint` and `styles/<key>/phone/navigation.slint`,
plus `phone: Some(&Style { … })` in `crates/akaru-slint/src/styles/<key>.rs`. The build finds the
folder and mounts it. Removing the folder and the entry removes the form, and the style falls back
to Deck.

Shared pieces are in `crates/akaru-ui/ui/phone/`: the scrolling page, shelves, lines, the sheet with
every place, the button bar of a title, and the thumb signs. They hold no style of their own.

## 8.3 Touch

- A target is at least 44 px high. `strict` touch tests measure every page.
- A tap opens a card, holding it for 450 ms opens its menu.
- A page scrolls from anywhere, also from a card; a shelf follows the finger sideways and leaves
  the page alone.
- Back is the sign at the thumb, or the back gesture and key of Android. It closes what is open
  first, then goes a page back, and on Home it leaves the app.
- Two fingers enlarge a manga page up to four times, one finger then moves it, and the next page
  begins at its normal size.
- The keyboard never covers the field that is written in: pages scroll, pop-ups and the chat of
  Akaru Link move above it (`Form.keyboard`). Return puts it away, except in that chat, and so does
  scrolling a page. A library that is searched moves up, so that what it finds shows above the
  keyboard.
- The chosen place in a bar rises a little with one springy move. Reduced motion removes it. On an
  iPhone and iPad, Reduce Motion of the system decides until something else is chosen in Settings.
- What is scrolled past the clock fades out below it (`ClockShade`).
- In the player a tap shows or hides the controls, two taps on a side jump 10 seconds, holding
  plays faster, a drag across seeks, a drag up on the right changes the volume, a pinch fills the
  screen, and pulling the upright picture down leaves. A tablet on its side has the player of the
  desktop, with the same gestures.
- Leaving the app pauses the video. It stays paused when the app comes back. Music goes on.

## 8.4 What a phone leaves out

| Left out | Why |
|---|---|
| Stage and Magazine on phones | they need a wide window |
| Discord presence | Discord offers it to desktop programs only |
| Playing pasted web links | the helper is a program of its own, which iOS and Android do not allow. Spotlight offers to open the link in the browser |
| Choosing files and folders: extra library folders, a profile picture from the device, the download folder, settings to and from a file, extensions from a folder | there is no file window yet. The folder Akaru has on the device is a library folder from the start |
| Sharing one's own library over Akaru Link | a phone has no folders to share. It opens what a paired computer shares and joins its parties |
| Private watching | on the desktop it hides what is played from Discord, which phones do not have |
| Place and look of the navigation bar | on a phone the style decides; an iPad or tablet on its side keeps the settings |
| The switch to OpenGL for video | it concerns desktop graphics drivers |
| Opening Akaru through an `akaru://` link | neither system hands the link to Akaru yet |
| Picture in picture of the system | the picture is drawn by Akaru itself, not by a video layer of the system |
| Buttons on the lock screen of Android | they need a media session written in Java; iPhone and iPad have them |

`settings/device.rs` holds the rows of Settings that are left out, `Form.picks-files` everything
that opens a file window.

## 8.5 The app around it

`crates/akaru-slint` is a library with a small program for the desktop. On phones the same library
is started by the system:

| | iPhone and iPad | Android |
|---|---|---|
| Entry | `akaru_slint::main()` | `android_main` in `crates/akaru-android` calls `akaru_slint::launch` |
| Window and drawing | winit with Skia on Metal | Slint's Android backend with Skia |
| Secrets | the Keychain | the Android Keystore |
| Data | the app's own container | the app's internal storage |
| Library folder | `Documents`, visible in Files | the app's folder on shared storage |
| Leaving the app | `Occluded` from winit | `Start` and `Stop` of the activity |

`src/mobile/` holds everything that differs, behind the names the rest of the program uses
(`open_link`, `keep_screen_on`, `copy`, `shared_folder`). `build.rs` sets `cfg(mobile)` for both.

`scripts/mobile/check.sh [ios|android]` lets clippy check the whole program for
`aarch64-apple-ios` and `aarch64-linux-android` on any computer, with stand-ins for the C compiler
and the Android tools. It proves that the code fits those systems; it does not build an app.

### Building the apps

| | Script | Needs |
|---|---|---|
| iPhone and iPad Simulator | `scripts/mobile/run-ios-sim.sh [ARGUMENTS FOR AKARU]` | a Mac with Xcode and XcodeGen; MPVKit comes from its package |
| Android | `packaging/android/build-apk.sh OUTPUT.apk LIBMPV_DIRECTORY` | the Android SDK 35 and NDK, whose licence has to be accepted, and `libmpv.so` for the processor |

The iPhone script builds `akaru-slint` as a static library, hands the frameworks it names to Xcode
and starts `apple/Phone/main.m`, which only calls `akaru_start`. It takes a Simulator that is
running, or the first iPhone it finds, and these variables:

| Variable | What it does |
|---|---|
| `AKARU_DEVICE=ipad` | takes an iPad |
| `AKARU_SIMULATOR=UDID` | takes this Simulator |
| `AKARU_PROFILE=dev` | builds without optimising, which is quicker |
| `AKARU_INSTALL_ONLY=1` | installs the app and does not start it |

Without `--silent` a video plays through the speakers of the Mac. An argument Akaru does not know
ends it at once.

The app has run on an iPhone 18 Pro and an iPad Pro 11-inch (M5) with iOS 27.2 in the Simulator of
Xcode 27.3. It has not run on a real iPhone or iPad yet, which also needs it signed.

The Android script puts `libakaru.so` beside libmpv into an app without Java code of its own. It
has not run yet.

## 8.6 Looking at it without a phone

```sh
cargo run -p akaru-slint -- --offline --touch --size 390x844
```

`review_shots::phone` draws the player, `every_style` draws each page in each style at a chosen
size, `overlays` draws every pop-up at three sizes, and `idle::touch_walk` starts a real session
with made-up data and uses it with a finger: it scrolls every page in every phone style and on an
upright tablet, opens every place, taps every choice, opens and holds a card, pulls a shelf,
enlarges a manga page, writes in every field with the keyboard shown, goes back, and leaves the app
while a video plays.

`idle::touch_walk::live` goes further. Each of its tests starts the whole app with its own empty
data folder, stands a made-up service up on the same computer, and does one thing from beginning to
end with a finger, once at 390x844 and once at 834x1194:

| File | What the finger does |
|---|---|
| `touch_watch` | signs in to Jellyfin or Emby, plays an episode, skips the opening, changes subtitles, goes to the next one; every look of the player on its side |
| `touch_plex` | signs in to Plex, plays an episode, and the server hears how far it came |
| `touch_stream` | connects Real-Debrid and plays an episode from a stream site, a torrent and the debrid service |
| `touch_save` | saves an episode and plays it with the server gone |
| `touch_manga` | opens a manga from the list, saves a chapter, and reads it with the source gone |
| `touch_extend` | adds a repository, installs an extension, and reads a web novel from it |
| `touch_listen` | starts Read Aloud from a tapped line of a book |
| `touch_hear`, `touch_tune` | plays an album with its words, and a channel of Live TV |
| `touch_track` | edits a list entry, and watching reaches AniList, MyAnimeList, Trakt, Simkl and MDBList |
| `touch_browse` | turns the seasons of a series, follows the schedule to a title with its related titles and characters, opens a title of Discover, and pastes a web link into Spotlight |
| `touch_find` | finds a film with search and its filters, and hides spoilers |
| `touch_ask` | asks Seerr for a season |
| `touch_pair` | pairs with a computer over Akaru Link and plays from its library |
| `touch_guard` | opens a profile with its PIN |

The feature `stand-in` of `akaru-app` points a service at an address on the same computer. Only the
tests of `akaru-slint` turn it on; the app is never built with it. The tests need no network, and
run best without one: `unshare -rn` with the loopback device up. They take memory, so run a few at a
time, each in a process of its own.

Video is played by libmpv without a window, and pictures are drawn in software, so blur and the
video itself are missing in them. The Simulator shows both.

## 8.7 A finger in the Simulator

```sh
AKARU_SIMULATOR=UDID scripts/mobile/test-ios-sim.sh
AKARU_SIMULATOR=UDID AKARU_BUILT=1 scripts/mobile/test-ios-sim.sh PlayerTests StylesTests/testEveryStyleOnHome
```

`apple/Phone/Tests` uses the app with real touches through XCUITest. Slint hands its elements to iOS
through AccessKit, so a test finds a button by the name VoiceOver reads out. The script builds the
app, starts the Simulator without its window, runs all tests or the named ones, and leaves a picture
of each step in `target/ios-app/phone/pictures/UDID`. `AKARU_BUILT=1` takes the app of the last
build.

| Tests | What the finger does |
|---|---|
| `PlacesTests` | opens every place from the bar and its sheet, every section of Settings, the filters of a search, Spotlight, notifications, the panels of Home, the marketplace, the tabs of Downloads, Live TV and the profiles, and goes back |
| `LibraryTests` | searches a library, upright and turned, and opens what it finds |
| `TitleTests` | reads the episodes and details of a title, saves it, marks it as watched, opens it from a card, holds a card, pulls a shelf, flicks a page, and changes an entry of My lists |
| `WritingTests` | writes with the keys of the device, above the keyboard, and puts the keyboard away with return, by scrolling and by closing |
| `PlayerTests` | plays a film of two minutes and sees that its picture moves, pauses, jumps, seeks, holds, changes subtitles and sound, opens the episodes, turns the device, fills the screen, leaves the app and comes back |
| `TurningTests` | turns the device on every kind of page |
| `WindowTests` | makes the window of Akaru small on an iPad and sees that nothing lies under its buttons |
| `StylesTests` | puts on every style of a phone and looks at Home |
| `KeepingTests` | goes through the first start, ends the app, and finds the profile and its style again |
| `SystemTests` | Reduce Motion, light and dark of the system |

Every test starts Akaru with `--silent`, so nothing is heard, and with `OnlyThisMac`, a small library
that refuses each connection of the app that does not go to this Mac. Services made up on the same
Mac can be reached, the internet cannot. The pictures of the made-up catalogue come from the
internet, so a Simulator that has never loaded them shows none.

A new test inherits `FingerTest`:

```swift
final class LibraryTests: FingerTest {
  func testALibraryIsSearched() {
    start("--route", "library")
    wait(for: "All titles", seconds: 40)
    write("orbit", in: "Search this library")
    waitUntilGone("Continue watching")
    keep("library search")
    press("Orbit of Ash")
    wait(for: "0 of 12 watched")
  }
}
```

`start` takes more arguments for Akaru; a class sets `arguments` and `environment` for all its
tests. `wait(for:)` waits for words, `press`, `hold`, `drag` and `reach` move the finger, `write`
fills a field, `keep` stores a picture and `tell` a list of all names with their places. `press`,
`hold` and `write` wait until the thing stands still. `go(to:)` in `Bar.swift` opens a place through
the sheet, `moves(in:)` in `Sight.swift` compares two pictures. `AKARU_HOME` in the environment gives
a test an empty data folder of its own.

None of this replaces a device: sound, speed, heat, the edges around the camera and the keyboard of
a real iPhone, iPad or Android device are untested.
