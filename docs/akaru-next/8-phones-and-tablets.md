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
| `narrow` | a slim form narrower than 380 px: small iPhones and many Android phones. Rows of buttons use shorter words or a sign there |
| `roomy` | a phone form at least 600 px in both directions: an upright tablet |
| `sideways` | a phone form lying on its side |

A tablet lying on its side keeps the desktop layout with larger targets and all nine styles. An
upright tablet uses the phone form with wider margins and larger type. Pages ask `Form`, never the
window size or the operating system.

What a mouse uncovers on the desktop is always there under a finger: the names below the cards, the
bar of Cinema, the arrows of Mosaic, the download sign of an episode, and the airing times of the
schedule.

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
- A tap opens a card, holding it for 450 ms opens its menu. The big picture or word of Home answers
  the same way. A finger may slip 10 px and it is still a tap (`Form.tap-room`); anything longer is
  a pull and opens nothing.
- A page scrolls from anywhere, also from a card; a shelf follows the finger sideways and leaves
  the page alone.
- Pulling a page down at its top refreshes it, on phones and upright tablets
  (`phone/refresh.slint`). A tablet on its side has "Refresh this page" in More, as the desktop
  does.
- Bars, sheets and pop-ups keep clear of the status bar, the island and the home line
  (`Form.safe`). What is scrolled past the clock fades out below it (`ClockShade`).
- Back is the sign at the thumb, or the back gesture and key of Android. On a tablet on its side it
  is an arrow at the start of the navigation (`components/back-sign.slint`): Akaru's mark turns into
  it, and a style without the mark has it in front of its first word or tile; a finger pulled in from
  the left edge does the same (`phone/edge.slint`). It closes what is open first, then goes a page
  back, and on Home it leaves the app.
- Two fingers enlarge a manga page up to four times, one finger then moves it, and the next page
  begins at its normal size.
- The keyboard never covers the field that is written in: pages scroll, pop-ups and the chat of
  Akaru Link move above it (`Form.keyboard`). Slint scrolls to the field before a pop-up has shrunk,
  so `form.rs` does it again afterwards (`Form.keyboard-moved`), and keeps the field out from under
  the navigation when the device is turned while somebody writes. Return puts the keyboard away,
  except in that chat, and so does scrolling a page or a pop-up. A library that is searched moves
  up, so that what it finds shows above the keyboard.
- The chosen place in a bar rises a little with one springy move. Reduced motion removes it.
- "Animations" in Settings follows the device until somebody chooses otherwise: Reduce Motion on an
  iPhone or iPad, or animations turned off on Android, make Akaru still. An iPhone or iPad says
  when it changes; Android is asked when Akaru starts and when a setting changes.
- In the player a tap shows or hides the controls, two taps on a side jump 10 seconds, holding
  doubles the speed, a drag across seeks, a drag up on the right changes the volume, a pinch fills
  the screen, and pulling the upright picture down leaves. "Speed" in its settings keeps another
  speed, because there are no keys for it. Neither is offered in a watch party, which sets the
  speed itself to stay together.
- The controls of the player stay while a finger is on one of them, and go 3.5 seconds after the
  last touch. Pressing the picture never counts as a pointer that moved, or the same tap would show
  and hide them.
- In both readers a tap in the middle shows or hides the controls, and a swipe or a tap at the side
  turns the page.
- Turning the device keeps what is open, the page of a manga, the paragraph of a book and the titles
  at the top of a long list. A book tells its place only when its lines have found it again in the new
  width (`settled` in `book-reader.slint`), or it would save where it was passing by. A list has more
  columns on its side, so it holds a `GridPlace` (`components/grid.slint`), which remembers the first
  title in sight whenever a finger scrolls and asks the page to go back to it when the form changes.
  A new page with titles in columns gets one too. It does nothing on the desktop.
- Leaving the app pauses the video. It stays paused when the app comes back. Music and Read Aloud go
  on, with their buttons on the lock screen, on headphones and in a car.
- A call pauses what plays, and it goes on afterwards. Pulling out headphones pauses it for good, and
  so does another player. During a short sound Android makes music quieter, while Read Aloud waits,
  so that no word is lost (`native_media/interruptions.rs`, `media_controls/attention.rs`).
- On an iPhone or iPad the pages to sign in to AniList and Plex open inside of Akaru and close by
  themselves (`mobile/ios/web_page.rs`). Other links open in the browser.
- The screen of an iPhone or iPad stays on while something downloads and Akaru is on show, because
  a download would stop with it.

## 8.4 What a phone leaves out

| Left out | Why |
|---|---|
| Stage and Magazine on phones | they need a wide window |
| Discord presence | Discord offers it to desktop programs only |
| Playing pasted web links | the helper is a program of its own, which iOS and Android do not allow. Spotlight offers to open the link in the browser |
| Choosing files and folders: extra library folders, a profile picture from the device, the download folder, settings to and from a file, extensions from a folder | there is no file window yet. The folder Akaru has on the device is a library folder from the start. Settings and the match inbox call it Akaru’s folder, and it can't be removed |
| Sharing one's own library over Akaru Link | a phone has no folders to share. It opens what a paired computer shares and joins its parties |
| Private watching | on the desktop it hides what is played from Discord, which phones do not have |
| Place and look of the navigation bar | on a phone the style decides; an iPad or tablet on its side keeps the settings |
| The switch to OpenGL for video | it concerns desktop graphics drivers |
| Opening Akaru through an `akaru://` link | neither system hands the link to Akaru yet |
| Larger text from the settings of the device | the interface has one text size everywhere, also on the desktop. The readers have their own |
| Picture in picture of the system | the picture is drawn by Akaru itself, not by a video layer of the system |
| The button for the full screen on a tablet on its side | Akaru fills the screen already |
| Saving a picture of the video | the device takes pictures of its screen itself, and Akaru doesn't write into its photos |
| Shaders on iPhone and iPad | the picture is worked out by the processor there, and shaders need the graphics chip |
| "Shortcuts and backup" in Settings, and the cards with keys in the readers | a finger has no keys to choose. A keyboard on a tablet uses the usual ones |
| The width of the text in a book on a slim phone, and the progress bar of a manga on a phone | the screen is as narrow as the text, and the bar at the thumb shows the progress |
| Downloads on iPhone and iPad while Akaru is not on show | iOS stops an app soon after it is left. A download goes on where it stopped when Akaru is opened again |

`settings/device.rs` holds the rows of Settings that are left out, `SettingsSections.offered` the
section, and `Form.picks-files` everything that opens a file window.

## 8.5 The app around it

`crates/akaru-slint` is a library with a small program for the desktop. On phones the same library
is started by the system:

| | iPhone and iPad | Android |
|---|---|---|
| Entry | `akaru_slint::main()` | `android_main` in `crates/akaru-android` calls `akaru_slint::launch` |
| Window and drawing | winit with Skia on Metal | Slint's Android backend with Skia |
| Secrets | the Keychain, readable from the first unlocking on | the Android Keystore |
| Data | `Library/Application Support/Akaru` | the app's internal storage |
| Downloads | `Downloads` in the data folder | `downloads` in the internal storage |
| Library folder | `Documents`, visible in Files | the app's folder on shared storage, which `OwnFiles` shows in the Files app as Akaru |
| Leaving the app | `Occluded` from winit | `Start` and `Stop` of the activity |

`src/mobile/` holds everything that differs, behind the names the rest of the program uses
(`open_link`, `keep_screen_on`, `copy`, `shared_folder`). `build.rs` sets `cfg(mobile)` for both.

`scripts/mobile/check.sh [ios|android]` lets clippy check the whole program for
`aarch64-apple-ios` and `aarch64-linux-android` on any computer, with stand-ins for the C compiler
and the Android tools. It proves that the code fits those systems; it does not build an app.

Some things differ on a real phone from every simulator, and only this keeps them in order:

- An iPhone moves the folder of an app, for example with an update or a new language. A path that is
  stored goes through `akaru_store::remembered_path` and comes back through `present_path`, which
  keep it relative to that folder. The library folder, in the settings and in the index of its
  files, and the places in one's own manga and books are stored that way.
- An app on an iPhone may write only into `Documents`, `Library` and `tmp`. A simulator allows more.
- Downloads and voices can be fetched again, so they stay out of the backup of an iPhone
  (`App::replaceable_folders`).
- iOS puts an app to sleep a few seconds after it is left, and Akaru has to be awake to hear the
  answer of a sign-in. A question to a server that was under way then goes unheard, so a sign-in
  that waits for a server asks again up to five times.
- iOS opens a link only from the main thread, so `mobile/ios/web_page.rs` goes there first.
- An iPhone gives an app 256 open files, and a torrent with a whole season may need more. Akaru asks
  for 4,096 at its start. It also ends an app that takes too much memory, so a phone keeps at most
  192 MB of pictures, half as much as a desktop.
- `AndroidApp::set_window_flags` waits forever when it is called while Slint handles an event, which is
  nearly always, so the window is asked in Java (`AkaruActivity.keepScreenOn`).
- A Back key reaches an Android app twice: its press as a key, its release as a call to the
  activity, which is also what the gesture of the system makes. Akaru listens to the call only
  (`AkaruActivity.listenForBack`), and `Form.takes-back` lets the page drop the key. Before
  Android 13 there is no such call, and the key goes to the page.
- Akaru on Android leaves its process with `_exit`. The usual way takes apart the C++ parts while
  the drawing threads of the system still use them, which Android counts as a crash.
- Screen readers get the elements of Slint through AccessKit (`mobile/android/screen_reader.rs`),
  since Slint has no bridge for Android. The Java class of AccessKit is built into the app, because
  Android 9 can't load the copy the library brings along. Only code that is called from Java finds
  the classes of the app, so the bridge is made in `AkaruActivity.connectScreenReader`.
- A secure connection is checked by Android itself, with its own list of authorities. rustls asks it
  through `org.rustls.platformverifier.CertificateVerifier`, whose names are given by the crate. Web
  sockets read the same list from the files of the system.
- Android has no home folder for an app, so the torrent engine is told where to keep its list of
  peers, and libass finds no fonts there, so subtitles bring Inter along. It knows Latin, Greek and
  Cyrillic letters; other writing needs the fonts that are inside of the video.

### Building the apps

| | Script | Needs |
|---|---|---|
| iPhone and iPad Simulator | `scripts/mobile/run-ios-sim.sh [ARGUMENTS FOR AKARU]` | a Mac with Xcode and XcodeGen; MPVKit comes from its package |
| libmpv for Android | `scripts/mobile/fetch-libmpv-android.sh FOLDER` | nothing; it downloads version 1.1.0 of `dev.jdtech.mpv:libmpv` from Maven Central and checks it |
| Android | `packaging/android/build-apk.sh OUTPUT.apk FOLDER/arm64-v8a` | the Android SDK 35 and NDK, whose licence has to be accepted, named by `ANDROID_HOME` and `ANDROID_NDK_HOME`, and a JDK |

The iPhone script builds `akaru-slint` as a static library, hands the frameworks it names to Xcode
and starts `apple/Phone/main.m`, which only calls `akaru_start`. It takes a Simulator that is
running, or the first iPhone it finds, and these variables:

| Variable | What it does |
|---|---|
| `AKARU_DEVICE=ipad` | takes an iPad |
| `AKARU_SIMULATOR=UDID` | takes this Simulator |
| `AKARU_PROFILE=dev` | builds without optimising, which is quicker |
| `AKARU_STAGE=1` | builds Akaru so that it can use the made-up services of 8.6, starts them, sends Akaru there, and stops them at the end |
| `AKARU_STAGE_PORT=4710` | another port for those services than 4700 |
| `AKARU_PROPS=FOLDER`, `AKARU_VOICES=FOLDER` | where those services find their film, their music and the voices |
| `AKARU_INSTALL_ONLY=1` | installs the app and does not start it |

Without `--silent` a video plays through the speakers of the Mac. An argument Akaru does not know
ends it at once.

The app has run on an iPhone 18 Pro and an iPad Pro 11-inch (M5) with iOS 27.2 in the Simulator of
Xcode 27.3. It has not run on a real iPhone or iPad yet, which also needs it signed.

The Android script puts `libakaru.so` beside libmpv and compiles every Java file under
`packaging/android/java` into the app. `AkaruActivity` there is the activity Android starts; what the
Rust code can't ask of Android itself gets a class beside it. The icon and the first picture of the
app are in `packaging/android/res`. The script takes these variables:

| Variable | What it does |
|---|---|
| `AKARU_TARGET=x86_64-linux-android` | builds for the emulator, with `FOLDER/x86_64` as the folder of libmpv |
| `AKARU_PROFILE=emulator` | builds without optimising Akaru itself, which is quicker |
| `AKARU_FEATURES=stand-in` | builds Akaru so that it can use the made-up services of 8.6 and takes arguments |
| `AKARU_VERSION_CODE=2` | the number by which Android tells an update from the version before |
| `AKARU_KEYSTORE=FILE`, `AKARU_KEYSTORE_PASSWORD=WORD` | signs with this key; without them the script makes one for tests |

An app with `stand-in` reads the arguments for Akaru from the intent that starts it, with commas
between them. Any other build ignores them:

```sh
adb shell "am start -S -n app.akaru.mobile/.AkaruActivity --esa arguments '--silent,--route,library'"
```

### After Akaru is left on Android

Android stops an app that is not on show unless one of its services stands in a notification. Akaru
has two. The Java classes only hold what Android wants from a class; Rust decides, and
`mobile/android/java.rs` names every method that either side calls.

| | Music and Read Aloud | Downloads |
|---|---|---|
| Service | `PlaybackService`, type `mediaPlayback` | `DownloadService`, type `dataSync` |
| Decided in | `native_media/android.rs` | `mobile/android/downloads.rs`, `transfers.rs` |
| Begins | when the sound begins | when a download begins |
| Ends | when the queue ends, and ten minutes after a pause | when no download is left that can go on |
| Holds | the processor, while something plays | the processor and the Wi-Fi |

- The buttons belong to a `MediaSession` (`MediaControls`), which the lock screen, headphones and a
  car use too. `SoundWatch` hears of calls, other players and headphones that were pulled out.
- Between two chapters of Read Aloud nothing plays. The service then waits twenty seconds for more,
  because Android does not let an app that is not on show start one.
- The notification of the downloads says the title, how far it is and how many more wait. "Pause" and
  "Stop" both pause all of them and delete nothing; after "Pause" a notification with "Resume" stays.
  It changes at most once a second, and with the screen off only for another title.
- Android 15 gives `dataSync` six hours a day. Then the downloads wait, a notification says so, and
  they go on when Akaru is opened. Android 14 also knows data transfer jobs without that limit, but
  a job may only begin while Akaru is on show, starts the app without its window, which Akaru can't
  do, and would leave Android 9 to 13 on the service anyway.
- Akaru asks to show notifications when the first download begins, and once more at a later one after
  a "no". Everything works without them. The buttons of music are shown either way.
- Back at Home puts Akaru into the background (`AkaruActivity.finish`). Android 9 to 11 would end it
  otherwise, and the music with it.
- Swiping Akaru out of the list of open apps ends it, with its music and downloads. The downloads go
  on at the next start.

## 8.6 Looking at it without a phone

```sh
cargo run -p akaru-slint -- --offline --touch --size 390x844
```

`review_shots::phone` draws the player, `every_style` draws each page in each style at a chosen
size, `overlays` draws every pop-up at three sizes, and `idle::touch_walk` starts a real session
with made-up data and uses it with a finger, on a phone, an upright tablet and a tablet on its side:
it scrolls every page in every style, opens every place, taps every choice, opens and holds a card,
pulls a shelf, enlarges a manga page, writes in every field with the keyboard shown, goes back,
turns the device and turns it back without losing anything, also with a sheet open or far down in a
long list, and leaves the app while a video plays.

The drawings made for the desktop can be held in the hand too. `AKARU_IN_HAND=390x844` opens any of
the ignored `review_…` tests in `review_shots` with a phone's margins, look and finger, at that
size. `360x740` is a small phone, `844x390` a turned one, `834x1194` and `1194x834` are a tablet
upright and on its side:

```sh
AKARU_IN_HAND=390x844 AKARU_REVIEW_SHOTS=$PWD/target/shots cargo test -p akaru-slint --lib \
  screenshot::review_shots::review_screens -- --ignored --exact --test-threads=1
```

`idle::touch_walk::live` goes further. Each of its tests starts the whole app with its own empty
data folder beside the made-up services of `akaru-stage`, and does one thing from beginning to end
with a finger, once at 390x844, once at 834x1194 and once at 1194x834:

| File | What the finger does |
|---|---|
| `touch_begin` | goes through the first start: a name, a style, a media server, Home |
| `touch_visit` | opens every place and both kinds of novels with all services there, and nothing asked stays without an answer; pulls a page down to refresh it |
| `touch_watch` | signs in to Jellyfin or Emby, plays an episode, skips the opening, changes the subtitles, finds them kept in the next one, plays it faster; every look of the player on its side, and its controls come, stay and go as they should |
| `touch_own` | finds a film somebody put into Akaru's folder, gives it its AniList number, and plays it from the library |
| `touch_plex` | signs in to Plex, plays an episode, and the server hears how far it came |
| `touch_stream` | connects Real-Debrid and plays an episode from a stream site, a torrent and the debrid service |
| `touch_save` | saves an episode and plays it with the server gone |
| `touch_manga` | opens a manga from the list, saves a chapter, reads it with the source gone, turns its pages with a swipe and a tap, makes it one long strip, and stays on its page when the device turns |
| `touch_extend` | adds a repository, installs an extension, goes through the arcs and side stories of a web novel, and reads it |
| `touch_listen` | starts Read Aloud from a tapped line of a book, scrolls the book instead of turning its pages, and stays at its paragraph when the device turns |
| `touch_hear`, `touch_tune` | plays an album with its words, and a channel of Live TV |
| `touch_track` | connects AniList through the browser and with a token, edits a list entry, and watching reaches AniList, Trakt, Simkl and MDBList |
| `touch_browse` | turns the seasons of a series, follows the schedule to a title with its related titles and characters, opens a title of Discover, and pastes a web link into Spotlight |
| `touch_find` | finds a film as the best match and among everything in the library, opens the filters, and hides spoilers |
| `touch_ask` | asks Seerr for a season |
| `touch_pair` | pairs with a computer over Akaru Link and plays from its library |
| `touch_guard` | opens a profile with its PIN |

They take memory, so run a few at a time. Each starts a process of its own, on Linux without any
network but the computer itself.

Video is played by libmpv without a window, and pictures are drawn in software, so blur and the
video itself are missing in them. The Simulator shows both.

### The made-up services

`crates/akaru-stage` answers for Jellyfin, Emby, Plex, AniList, the numbers that link a series of a
library to AniList, the list of dubbed episodes, MyAnimeList, Trakt, Simkl, MDBList, the web novels
of MangaBaka, Real-Debrid, Seerr, a shop with four extensions, a torrent with one seeder, the voices
of Read Aloud and a computer on Akaru Link. All of them share one address, and the first part of the
path names the service: `http://127.0.0.1:4700/graphql.anilist.co/`.

An app built with the feature `stand-in` can be told to send everything there. `akaru-net` then
turns each outside address into its place on the stage before it connects, and refuses to connect
anywhere else; torrents and Akaru Link stop looking beyond the network they are in. The rest of the
app runs unchanged and keeps seeing the real addresses. Without the feature none of this is in the
program, and the feature is never part of a release.

The same services work for the tests on this computer, for a simulator and for a device:

```sh
cargo run -p akaru-stage --features link -- --listen 127.0.0.1:4700
AKARU_STAGE=1 scripts/mobile/run-ios-sim.sh --silent
```

The second line starts them by itself.

`--props FOLDER` keeps the film and the music it makes with ffmpeg, so a computer without ffmpeg can
use a folder made elsewhere. `--voices FOLDER` offers the files that
`scripts/mobile/fetch-voices.sh FOLDER` downloads. While it runs, `GET /stage/heard/SERVICE` lists
what a service was asked, and `POST /stage/again` starts from the beginning; `close/SERVICE`,
`open/SERVICE`, `slow/on`, `slow/off`, `season` and `invite` change what happens.

A phone build with the feature takes `--stage http://127.0.0.1:4700` and, because no page connects
the smaller trackers yet, `--every-tracker`, which signs in to all four. A desktop build never takes
either, so made-up answers can't end up among real ones.

An emulator reaches the services of the computer after `adb reverse tcp:4700 tcp:4700`.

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
| `LibraryTests` | searches a library, upright and turned, opens what it finds, opens a card low on the page after writing on the side and turning back, and goes on writing while the device is turned |
| `TitleTests` | reads the episodes and details of a title, saves it, marks it as watched, opens it from a card, holds a card, pulls a shelf, flicks a page, and changes an entry of My lists |
| `WritingTests` | writes with the keys of the device, above the keyboard, and puts the keyboard away with return, by scrolling and by closing |
| `PlayerTests` | plays a film of two minutes and sees that its picture moves, pauses, jumps, seeks, holds, changes subtitles and sound, opens the episodes, turns the device, fills the screen, leaves the app and comes back |
| `TurningTests` | turns the device on every kind of page, and finds the play button of a title in each position |
| `WindowTests` | makes the window of Akaru small on an iPad and sees that nothing lies under its buttons |
| `StylesTests` | puts on every style of a phone and looks at Home; on an iPad on its side it opens a library in every style and goes back with the Back sign |
| `KeepingTests` | goes through the first start, ends the app, and finds the profile and its style again |
| `SystemTests` | Reduce Motion, light and dark of the system |

Every test starts Akaru with `--silent`, so nothing is heard, and with `OnlyThisMac`, a small library
that refuses each connection of the app that does not go to this Mac. Services made up on the same
Mac can be reached, also under the address the Mac has in its network, the internet cannot. The
pictures of the made-up catalogue come from the internet, so a Simulator that has never loaded them
shows none.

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

### With the made-up services

```sh
AKARU_STAGE=1 AKARU_PROPS=FOLDER AKARU_VOICES=FOLDER AKARU_SIMULATOR=UDID scripts/mobile/test-ios-sim.sh
AKARU_STAGE=1 AKARU_BUILT=1 AKARU_SIMULATOR=UDID scripts/mobile/test-ios-sim.sh WatchTests SaveTests
```

The classes in `apple/Phone/Tests/Stage` do in the Simulator what `idle::touch_walk::live` does on
the computer, against the services of 8.6. Without `AKARU_STAGE=1` they are skipped.
`AKARU_SIDEWAYS=1` lays an iPad on its side before each of them, where Akaru has the layout of the
desktop. `AKARU_PICTURES=FOLDER` keeps the pictures of such a run apart.

| Tests | What the finger does |
|---|---|
| `BeginTests` | goes through the first start with a name, a style and Jellyfin, to Home |
| `WatchTests` | plays an episode from Jellyfin or Emby, skips the opening, changes subtitles, sound and speed, and goes on to the next one; puts on every look of the player with the device turned; leaves the app and comes back; gets a call and loses its headphones |
| `PlexTests` | signs in to Plex on its page inside of Akaru and plays an episode |
| `SaveTests` | saves an episode, plays it with the server gone, and once more after the app's folder has moved |
| `ListenTests` | fetches the voice and lets it read a book from a tapped line |
| `TrackTests` | connects AniList on its page and with a token, edits a list entry, and watching reaches AniList, Trakt, Simkl and MDBList |
| `ReadTests` | installs an extension, goes through the parts of a web novel from it and reads it, saves a chapter of a manga and reads it with the source gone |
| `StreamTests` | connects Real-Debrid and plays an episode from a stream site, a torrent and the debrid service |
| `HearTests` | plays an album with its words and its queue, and a channel of Live TV |
| `BrowseTests` | turns the seasons of a series, follows the schedule to a title, opens a title of Discover, and opens a pasted web link in Safari |
| `FindTests` | finds a film with the filters of the search, and hides spoilers |
| `AskTests` | asks Seerr for a season |
| `PairTests` | pairs with a computer over Akaru Link and plays from its library |
| `GuardTests` | locks a profile with a PIN and opens it again |
| `VisitTests` | opens every place with all services there, pulls a page down to refresh it, and goes back from a title, a library and a manga with the Back sign of an iPad on its side |
| `OwnTests` | names a film in Akaru’s folder and plays it, reads a manga of one's own, and finds both again after the app's folder has moved |

They inherit `StageTest`, which tells the services to begin again and gives each test an empty home
of its own. That home lies behind a link, as the one of a real iPhone does. `begin()` goes through
the first start, `begin(withServer:)` with a media server. `heard("jellyfin")` lists what a service
was asked, `checkUnderstood(by:)` fails when it did not understand something, and
`tellStage("close/jellyfin")` closes it. `moveHome()` moves the app's folder as an update does.
`announce("call")`, `"hang-up"` and `"unplug"` let `OnlyThisMac` tell the app about a call and about
headphones that were pulled out, and `state()` reads what the lock screen shows, whether the screen
stays on, and how many files the app may open.

AniList sends its answer to port 43230 of the Mac, which all Simulators share. Run
`TrackTests/testAniListIsConnectedInItsSheet` on one Simulator at a time, and give each a port of its
own for the services with `AKARU_STAGE_PORT`.

## 8.8 A finger in the Android emulator

```sh
export ANDROID_HOME=FOLDER AKARU_EMULATOR=NAME AKARU_APK=akaru.apk
scripts/mobile/test-android.sh places_test
AKARU_STAGE_PROGRAM=target/debug/akaru-stage scripts/mobile/test-android.sh flows_test.WatchTest
```

`AKARU_APK` is an app built with `AKARU_FEATURES=stand-in` for the processor of the emulator, and
`AKARU_EMULATOR` a virtual device made with `avdmanager`. The script starts that device without a
window and without sound, in a network of its own that has no way out, installs the app and a small
helper, runs all tests or the named ones, and shuts the device down. It removes an Akaru that is
already on the virtual device, with its data.

| Variable | What it does |
|---|---|
| `AKARU_STAGE_PROGRAM=FILE` | the program of the made-up services of 8.6, which `flows_test` needs; without it those tests are skipped |
| `AKARU_PROPS=FOLDER`, `AKARU_VOICES=FOLDER`, `AKARU_STAGE_PORT=4710` | as in 8.5 |
| `AKARU_EMULATOR_PORT=5610` | another port than 5600, for a second device at the same time |
| `AKARU_GPU=host` | draws with the graphics chip of the computer; the default needs none |
| `AKARU_PICTURES=FOLDER` | where the pictures go, instead of `target/android-tests/pictures` |

The helper in `scripts/mobile/android/finger` is an instrumentation of its own. It reads the elements
Akaru tells screen readers about, moves up to two fingers, and turns the device. The tests are Python
and use nothing but its standard library: `FingerTest` in `finger_test.py` finds things by their
names and waits until they stand still, as its namesake in 8.7 does, and `StageTest` in
`stage_test.py` starts with an empty Akaru and the services.

| Tests | What the finger does |
|---|---|
| `places_test` | opens every place, every section of Settings and every style of a phone, goes back with the key, turns the device, leaves and returns |
| `flows_test.BeginTest` | goes through the first start with Jellyfin, ends the app and finds the profile again |
| `flows_test.WatchTest` | plays an episode, pauses, seeks, turns the device, leaves and returns |
| `flows_test.SaveTest` | saves an episode and plays it with the server gone |
| `flows_test.ReadTest` | connects AniList with a token, installs an extension and reads a chapter of a manga |
| `flows_test.ListenTest` | puts a book into Akaru's folder, fetches the voice and lets it read from a tapped line |

None of this replaces a device: sound, speed, heat, the edges around the camera and the keyboard of
a real iPhone, iPad or Android device are untested.
