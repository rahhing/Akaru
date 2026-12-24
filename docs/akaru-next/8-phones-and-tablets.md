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

What a mouse uncovers on the desktop is always there under a finger: the names below the cards, the
bar of Cinema, the arrows of Mosaic, the download sign of an episode, and the airing times of the
schedule.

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
  (`Form.safe`). A page that scrolls under the clock is shaded there (`ClockShade`), and a small
  window on an iPad leaves room for the window's own buttons.
- Back is the sign at the thumb, or the back gesture and key of Android. It closes what is open
  first, then goes a page back, and on Home it leaves the app.
- Two fingers enlarge a manga page up to four times, one finger then moves it, and the next page
  begins at its normal size.
- The keyboard never covers the field that is written in: pages scroll, pop-ups and the chat of
  Akaru Link move above it (`Form.keyboard`).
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
- Leaving the app pauses the video. It stays paused when the app comes back. On an iPhone or iPad
  music and Read Aloud go on, with their buttons on the lock screen.
- On an iPhone or iPad a call pauses what plays, and it goes on afterwards. Pulling out headphones
  pauses it too (`native_media/interruptions.rs`).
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
| Picture in picture of the system | the picture is drawn by Akaru itself, not by a video layer of the system |
| The button for the full screen on a tablet on its side | Akaru fills the screen already |
| Saving a picture of the video | the device takes pictures of its screen itself, and Akaru doesn't write into its photos |
| Shaders on iPhone and iPad | the picture is worked out by the processor there, and shaders need the graphics chip |
| "Shortcuts and backup" in Settings, and the cards with keys in the readers | a finger has no keys to choose. A keyboard on a tablet uses the usual ones |
| The width of the text in a book on a slim phone, and the progress bar of a manga on a phone | the screen is as narrow as the text, and the bar at the thumb shows the progress |
| Sound after leaving Akaru, and buttons on the lock screen, on Android | both need a media service written in Java |
| Downloads while Akaru is not on show | both systems stop an app soon after it is left. A download goes on where it stopped when Akaru is opened again |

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
| Library folder | `Documents`, visible in Files | the app's folder on shared storage |
| Leaving the app | `Occluded` from winit | `Start` and `Stop` of the activity |

`src/mobile/` holds everything that differs, behind the names the rest of the program uses
(`open_link`, `keep_screen_on`, `copy`, `shared_folder`). `build.rs` sets `cfg(mobile)` for both.

`scripts/mobile/check.sh [ios|android]` lets clippy check the whole program for
`aarch64-apple-ios` and `aarch64-linux-android` on any computer, with stand-ins for the C compiler
and the Android tools. It proves that the code fits those systems; it does not build an app.

Some things differ on a real phone from every simulator, and only this keeps them in order:

- An iPhone moves the folder of an app, for example with an update or a new language. A path that is
  stored goes through `akaru_core::remembered_path` and comes back through `present_path`, which
  keep it relative to that folder. The library folder and the places in one's own manga and books
  are stored that way.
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
- Android has no home folder for an app, so the torrent engine is told where to keep its list of
  peers, and libass finds no fonts there, so subtitles bring Inter along. It knows Latin, Greek and
  Cyrillic letters; other writing needs the fonts that are inside of the video.

### Building the apps

| | Script | Needs |
|---|---|---|
| iPhone and iPad simulator | `scripts/mobile/run-ios-sim.sh` (`AKARU_DEVICE=ipad` for an iPad) | a Mac with Xcode and XcodeGen; MPVKit comes from its package |
| Android | `packaging/android/build-apk.sh OUTPUT.apk LIBMPV_DIRECTORY` | the Android SDK 35 and NDK, whose licence has to be accepted, and `libmpv.so` for the processor |

The iPhone script builds `akaru-slint` as a static library, hands the frameworks it names to Xcode
and starts `apple/Phone/main.m`, which only calls `akaru_start`. The Android script puts
`libakaru.so` beside libmpv into an app without Java code of its own. The iPhone script has run in
the simulators of an iPhone and an iPad. The Android script has not run yet.

## 8.6 Looking at it without a phone

```sh
cargo run -p akaru-slint -- --offline --touch --size 390x844
```

`review_shots::phone` draws the player, `every_style` draws each page in each style at a chosen
size, `overlays` draws every pop-up at three sizes, and `idle::touch_walk` starts a real session
with made-up data and uses it with a finger, on a phone, an upright tablet and a tablet on its side:
it scrolls every page in every style, opens every place, taps every choice, opens and holds a card,
pulls a shelf, enlarges a manga page, writes in every field with the keyboard shown, goes back, and
leaves the app while a video plays.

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
| `touch_manga` | opens a manga from the list, saves a chapter, reads it with the source gone, turns its pages with a swipe and a tap, and makes it one long strip |
| `touch_extend` | adds a repository, installs an extension, and reads a web novel from it |
| `touch_listen` | starts Read Aloud from a tapped line of a book, and scrolls the book instead of turning its pages |
| `touch_hear`, `touch_tune` | plays an album with its words, and a channel of Live TV |
| `touch_track` | connects AniList through the browser and with a token, edits a list entry, and watching reaches AniList, Trakt, Simkl and MDBList |
| `touch_browse` | turns the seasons of a series, follows the schedule to a title with its related titles and characters, opens a title of Discover, and pastes a web link into Spotlight |
| `touch_find` | finds a film with search and its filters, and hides spoilers |
| `touch_ask` | asks Seerr for a season |
| `touch_pair` | pairs with a computer over Akaru Link and plays from its library |
| `touch_guard` | opens a profile with its PIN |

They take memory, so run a few at a time. Each starts a process of its own, on Linux without any
network but the computer itself.

Video is played by libmpv without a window, and pictures are drawn in software, so blur and the
video itself are missing in them. None of this replaces a phone: touch, sound, speed and the
keyboard of a real iPhone, iPad or Android device are untested.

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
```

`--props FOLDER` keeps the film and the music it makes with ffmpeg, so a computer without ffmpeg can
use a folder made elsewhere. `--voices FOLDER` offers the files that
`scripts/mobile/fetch-voices.sh FOLDER` downloads. While it runs, `GET /stage/heard/SERVICE` lists
what a service was asked, and `POST /stage/again` starts from the beginning; `close/SERVICE`,
`open/SERVICE`, `slow/on`, `slow/off`, `season` and `invite` change what happens.

A phone build with the feature takes `--stage http://127.0.0.1:4700` and, because no page connects
the smaller trackers yet, `--every-tracker`, which signs in to all four. A desktop build never takes
either, so made-up answers can't end up among real ones.
