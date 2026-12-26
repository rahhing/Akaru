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
| `narrow` | a slim form narrower than 380 px: small iPhones and many Android phones. Rows of buttons use shorter words or a sign there, and the words in the bar of Cinema are smaller |
| `pocket` | a phone in the hand, upright (`slim`) or on its side (`sideways`) |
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
out on phones, and a profile that uses one of them gets Full picture there. The stored choice stays,
so the desktop app keeps it.

| Style | On a phone |
|---|---|
| Floating | **Full picture**, the default: one picture up to the edges of the screen, rows below it, and a bar with four places and the search |
| Poster | **Cover**: one cover fills the screen |
| Cinema | the picture bleeds under the words, a row of words as the bar |
| Compact | **List**: dense rows, sections at the foot |
| Big type | the names of the titles are the page |
| Mosaic | one column of tiles |
| Today | the day of the week and what airs on it |

A phone form is a folder: `styles/<key>/phone/home.slint` and `styles/<key>/phone/navigation.slint`,
plus `phone: Some(&Style { … })` in `crates/akaru-slint/src/styles/<key>.rs`. The build finds the
folder and mounts it. Removing the folder and the entry removes the form, and the style falls back
to Full picture.

Shared pieces are in `crates/akaru-ui/ui/phone/`: the scrolling page, shelves, lines, the sheet with
every place, the button bar of a title, and the thumb signs. They hold no style of their own.

Full picture keeps the places that are used most in its bar: Home, Discover, Schedule and Libraries,
with the search as a round button beside them. Everything else is behind the picture of the profile
at the top right (`OwnPicture` and `OwnSheet` in `phone/own.slint`): the profiles, Manga, Novels,
Music and My lists as tiles, then Akaru Link, which is also the remote control of a computer,
Downloads, Live TV, Stats, the match inbox, Extensions and Settings. A place that is turned off is
not in the list. While Akaru Link is off, its line opens the section of Settings that turns it on.
A page that was opened from another one has a round Back button beside the bar, and on the page of a
title the bar holds what can be done with it (`DeedBar`). The bell and the picture fade when a page
is scrolled. `NavigationFrame.titles-pages` tells the pages that this look has no name of the page
in its bar, so each page begins with its own title.

A window can be much smaller than a phone: an iPad lets one shrink to 375 by 486 points, and two apps
share the screen of an Android phone. The sheet with every place then puts its words into two columns,
or into three with smaller words, and scrolls from its foot where even that is too tall. The first
card of Home ends above the bar.
The sign of a missing picture stands above the words, and is left out where there is no room for it.

## 8.3 Touch

- A target is at least 44 px high. `strict` touch tests measure every page. A shared control that is
  drawn smaller answers up to 4 px beside its edge (`Form.reach`), so it looks the same and does not
  take a tap from its neighbour. A row of a menu is 44 px high with a finger.
- A tap opens a card, holding it for 450 ms opens its menu. The big picture or word of Home answers
  the same way. A finger may slip 10 px and it is still a tap (`Form.tap-room`); anything longer is
  a pull and opens nothing.
- The large pictures of Home follow the finger in the direction in which it moves, in every style.
  `Finger` in `components/finger.slint` decides once per touch whether it goes sideways or up and
  down, and holds the page while a row or a picture is pulled. The picture turns when it was thrown
  or pulled more than half of the way, and springs back otherwise. Three pictures are there at most,
  the one in the middle and its neighbours.
- The menu of a held episode also marks this one episode as watched or unwatched, if it lies on
  Plex, Jellyfin or Emby. Only the server hears of it: the episodes before it and the trackers stay
  as they are. The menu of the desktop has no such row.
- A page scrolls from anywhere, also from a card; a shelf follows the finger sideways and leaves the
  page alone. A shelf that is let go rolls on and stops with a card at its left edge; without motion
  a flick goes one card further at once. Both move with the first step of the finger. Slint holds a
  press back for 100 ms while a `Flickable` or a `SwipeGestureHandler` around it waits for a swipe,
  and a flick is over in 80 ms, so nothing of that kind lies around a page: what has to know about
  the finger there watches it with a plain `TouchArea`. A shelf follows the moves that arrive before
  its press (`Grip` in `components/carousel.slint`), and the page stays where it is as long as a
  shelf is held (`RailPointer.holding`).
- Pulling a page down at its top refreshes it, on phones and upright tablets
  (`phone/refresh.slint`). A pull that begins further down only scrolls. A tablet on its side has
  "Refresh this page" in More, as the desktop does. A page with a sheet of its own open leaves the
  pull to the sheet (`page-under-a-sheet` in `app.slint`).
- Bars, sheets and pop-ups keep clear of the status bar, the island and the home line
  (`Form.safe`). What is scrolled past the clock fades out below it (`ClockShade`). On an iPhone or
  iPad a tap at the clock leads every page back to its top (`Clock` in `mobile/ios.rs`), as a tap on
  the chosen place in a bar does.
- **A picture that fades into the page ends with a `PictureFoot`**, a strip of two points in the colour of
  the page. On Android a point is often not a whole number of pixels. The lowest row of the picture is then
  covered only in part, by the picture as well as by its fade, and shows as a thin line.
- A notification that pops up goes with a flick to a side or upwards.
- Offline mode ends with one tap on the page itself: with a finger every notice about it, the line on
  Home and "Why won't this play?" offer "Go online" (`Notices.action`, `go_online` in
  `pages/notice.rs`), which turns it off and loads the page again. Home leaves out the rows that need a
  server. The desktop offers "Open Downloads" instead.
- The sheet "Why won't this play?" has room for two buttons on a slim phone. It leaves out "Try again"
  while "Go online" is there, because a second try fails the same way, and "Close" beside two others:
  the cross, a pull and a tap next to the sheet close it as well.
- A sheet stands at the lower edge of a slim phone, over the bar, and goes with a pull downwards
  (`PulledSheet` in `components/overlay.slint`; `Modal`, `Drawer`, `PagePanel`, the source chooser
  and the notifications are built on it, and the panels of Home and of a title and the choice of a
  style take its `SheetPull`, as the menus of an upright player do, `MenuPull` in
  `phone/player.slint`). The short line at its top says so. A sheet with a list of its own
  sets `own-list` and is pulled at its head only, so that the list keeps the finger. A pull while
  somebody writes only puts the keyboard away. On tablets and the desktop a sheet stays in the
  middle and cannot be pulled.
- A field tells the keyboard what is written in it (`TextField.writing`, `Keyboard.hints` in
  `components/field.slint`). `exact` is the default, for addresses, user names, codes and keys: no
  correction, no suggestions, no capitals. A search (`words`) gets suggestions only, a name or title
  (`names`) also begins with a capital, and only the chat (`prose`) is corrected. With a finger a
  number (`digits`) takes nothing but digits, and Android opens its pad of digits for it. The iPhone
  gets letters one by one from its keyboard and corrects nothing in any field.
- A row of words or chips that is wider than a slim phone runs to the edge of the screen and is
  pushed sideways (`SideStrip`, `GenreChips`). It never wraps into a second row; the filters of a
  search do the same.
- A library begins with its titles: no large picture above them on a phone (`pocket`), and none
  above the list of libraries on any phone form.
- Back is the sign at the thumb, or the back gesture and key of Android. On a tablet on its side it
  is an arrow at the start of the navigation (`components/back-sign.slint`): Akaru's mark turns into
  it, and a style without the mark has it in front of its first word or tile; a finger pulled in from
  the left edge does the same (`phone/edge.slint`). It closes what is open first, then goes a page
  back, and on Home it leaves the app.
- The ring that shows where a keyboard is comes with an arrow key or Tab, never with Back
  (`akaru-focus/src/input.rs`): the back gesture of Android arrives as a key. The mouse puts the ring
  away, and so does a finger on an iPhone or iPad (`window_chrome.rs`). On Android nothing tells Akaru
  about the finger there, so the ring stays after a keyboard was used, until Akaru is started anew.
- Two fingers enlarge a manga page up to four times, one finger then moves it, and the next page
  begins at its normal size.
- The keyboard never covers the field that is written in: pages scroll, pop-ups and the chat of
  Akaru Link move above it (`Form.keyboard`). Slint scrolls to the field before a pop-up has shrunk,
  so `form.rs` does it again afterwards (`Form.keyboard-moved`), and keeps the field out from under
  the navigation when the device is turned while somebody writes. Return leads to the next field of a
  sign-in, a server or a catalog and sends at the last one; elsewhere it puts the keyboard away,
  except in that chat, and so does scrolling a page or a pop-up. A library that is searched moves
  up, so that what it finds shows above the keyboard, and the quick search measures its covers by
  the room above it.
- The chosen place in a bar rises a little with one springy move. Reduced motion removes it.
- "Animations" in Settings follows the device until somebody chooses otherwise: Reduce Motion on an
  iPhone or iPad, or animations turned off on Android, make Akaru still. An iPhone or iPad says
  when it changes; Android is asked when Akaru starts and when a setting changes.
- In the player a tap shows or hides the controls, two taps on a side jump 10 seconds, holding
  doubles the speed, a drag across seeks, a drag up on the right changes the volume, a pinch fills
  the screen, and pulling the upright picture down leaves. A drag across the whole screen seeks at
  most ten minutes, so that a place in a film can be met (`PlayerTouch.reach`). "Speed" is the first
  row of its settings, because there are no keys for it. Neither is offered in a watch party, which
  sets the speed itself to stay together.
- With the device on its side a drag up on the left changes the brightness of the screen
  (`mobile/light.rs`). The usual brightness comes back when the player closes or Akaru is left.
- The lock among the buttons of the player on its side puts them away until "Unlock the controls" is
  tapped, which shows for three seconds after a tap or after Back. While it is locked a finger
  changes nothing.
- Upright the film stands at the top of a page. Its buttons lie on the film and go by themselves, as
  they do on its side. Below it one page scrolls: the title and its story, the next episodes or the
  titles that go with a film, the scenes, and what the film is made of (`phone/player.slint`,
  `phone/watching.slint`). Previous and next are on the film only where there is no list of
  episodes. A channel has them in the middle, where a film has the jumps of ten seconds.
- On iOS 26 and later the buttons of the player are made of the Liquid Glass of the system, in the
  same places and with the same meaning (`akaru-present/src/glass.rs`). The glass is a view between
  the film and what Slint draws, so it bends the film and nothing else. The interface tells where a
  piece lies through `PlayerStage.put`, and seven pieces are enough for every look of the player.
  While the controls show, the film is a little darker (`PlayerStage.dim`), so that white words can
  be read on a white film. Older systems, Android and "Reduce Transparency" get the blurred or plain
  controls of before. `--frosted` starts an app for tests without the glass.
- The controls of the player stay while a finger is on one of them, and go 3.5 seconds after the
  last touch. Pressing the picture never counts as a pointer that moved, or the same tap would show
  and hide them.
- The subtitles stand above everything Akaru shows at the foot of the film, and lower again when it
  goes: the bar of the controls, the large title of "Big type", "Skip intro", the card "Up next" and
  "Unlock the controls". The page tells which share of the film is covered
  (`VideoData.subtitles-lifted`), and mpv leaves that much free (`sub-pos`). Upright the card lies at
  the foot of the page, and the film is small: the line with the time lifts the subtitles while the
  buttons show, "Skip intro" does once they are gone, so the words never run through the buttons in
  the middle. In the small window of the system nothing covers the film, and on a PC the subtitles
  stay where they are.
- What a film is waiting for ("Loading…", "Buffering…", "Reconnecting…") stands below the buttons in
  the middle while they show, and in the middle without them.
- In both readers a tap in the middle shows or hides the controls, and a swipe or a tap at the side
  turns the page.
- Turning the device keeps what is open, the page of a manga, the paragraph of a book and the titles
  at the top of a long list. A book tells its place only when its lines have found it again in the new
  width (`settled` in `book-reader.slint`), or it would save where it was passing by. A list has more
  columns on its side, so it holds a `GridPlace` (`components/grid.slint`), which remembers the first
  title in sight whenever a finger scrolls and asks the page to go back to it when the form changes.
  A new page with titles in columns gets one too. It does nothing on the desktop.
- A film that plays goes on in the small window of the system when somebody leaves the app (8.5).
  Without one, because the device has none, because it is turned off or because the film is paused,
  the video pauses and stays paused when the app comes back. After a minute away the film is let go,
  and it is opened again at its place when somebody returns. Music and Read Aloud go on, with their
  buttons on the lock screen, on headphones and in a car. Apple shows either ten seconds or the song
  before and after there, and prefers the ten seconds, so music does not offer them.
- A call pauses what plays, and it goes on afterwards. Pulling out headphones pauses it for good, and
  so does another player. During a short sound Android makes music quieter, while Read Aloud waits,
  so that no word is lost (`native_media/interruptions.rs`, `media_controls/attention.rs`).
- The pages to sign in to AniList and Plex open inside of Akaru on an iPhone or iPad
  (`mobile/ios/web_page.rs`) and as a tab of the browser in front of it on Android
  (`AkaruActivity.openSignIn`), and close by themselves. Other links open in the browser.
- The screen of an iPhone or iPad stays on while something downloads and Akaru is on show, because
  a download would stop with it. Where the system carries the downloads (8.5) it turns off as usual.
- The motor of a phone answers with a light tap: firm when a held card opens its menu, a held chapter
  or picture answers, or a pulled page lets go; a small step when a switch turns, a slider with up to
  24 steps moves by one, or a finger on the seek bar passes one of its gaps, which is a chapter or the
  end of an intro; a warning when a video can't be played. A page calls `Motor.tap(MotorTap.…)`
  (`crates/akaru-ui/ui/motor.slint`), `motor.rs` lets 50 ms pass between two of them, and
  `mobile/*/motor.rs` asks the system. Only a finger causes one, never a film that plays by itself,
  and a slider whose value changes from elsewhere stays silent. Akaru has no switch for it: iOS and
  Android each have one for all apps, and both are kept to.

## 8.4 What a phone leaves out

| Left out | Why |
|---|---|
| Stage and Magazine on phones | they need a wide window |
| Discord presence | Discord offers it to desktop programs only |
| Playing pasted web links | the helper is a program of its own, which iOS and Android do not allow. Spotlight offers to open the link in the browser |
| Choosing files and folders: extra library folders, a profile picture from the device, the download folder, settings to and from a file, extensions from a folder | there is no file window yet. The folder Akaru has on the device becomes a library folder of each profile when that profile is opened. Settings and the match inbox call it Akaru’s folder, and it can't be removed |
| Sharing one's own library over Akaru Link | a phone has no folders to share. It opens what a paired computer shares and joins its parties |
| Private watching | on the desktop it hides what is played from Discord, which phones do not have |
| Place and look of the navigation bar | on a phone the style decides; an iPad or tablet on its side keeps the settings |
| The switch to OpenGL for video | it concerns desktop graphics drivers |
| Larger text from the settings of the device | the interface has one text size everywhere, also on the desktop. The readers have their own |
| The button for the full screen on a tablet on its side | Akaru fills the screen already |
| Saving a picture of the video | the device takes pictures of its screen itself, and Akaru doesn't write into its photos |
| Qwen3-TTS in Read Aloud | it needs a good graphics card, or a third of a second of work of eight desktop threads for every second of speech |
| Shaders on iPhone and iPad | they keep the graphics chip busy with every picture of a film, which empties the battery, and nobody has tried them there |
| "Shortcuts and backup" in Settings, and the cards with keys in the readers | a finger has no keys to choose. A keyboard on a tablet uses the usual ones |
| The width of the text in a book on a slim phone, and the progress bar of a manga on a phone | the screen is as narrow as the text, and the bar at the thumb shows the progress |
| Downloads on an iPhone or iPad with iOS 18 or older while Akaru is not on show | those systems give an app half a minute after it is left. A download goes on where it stopped when Akaru is opened again |
| Notifications about new episodes on a computer | Akaru would have to run all the time to show them |

`settings/device.rs` holds the rows of Settings that are left out, `SettingsSections.offered` the
section, and `Form.picks-files` everything that opens a file window.

## 8.5 The app around it

`crates/akaru-slint` is a library with a small program for the desktop. On phones the same library
is started by the system:

| | iPhone and iPad | Android |
|---|---|---|
| Entry | `akaru_slint::main()` | `android_main` in `crates/akaru-android` calls `akaru_slint::launch` |
| Window and drawing | winit with Skia on Metal | Slint's Android backend with Skia |
| Films and episodes | a video layer of the system behind the interface shows what mpv decodes | mpv draws with the graphics chip on a surface of its own below the interface; where that fails, OpenGL in the window or the processor |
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

On an iPhone or iPad a film is not part of what Slint draws, so a new picture of it costs no redraw of
the interface (`crates/akaru-present/src/avfoundation.rs`):

- A view behind the one of the window holds an `AVSampleBufferDisplayLayer`, and mpv hands it the
  pictures as the decoder leaves them (`vo=avfoundation`). Nobody draws the film, which is kindest to
  the battery. The window has no background while a film is open, so the film shows wherever the
  interface draws nothing.
- The interface tells where the film belongs, and the system moves and scales the layer there, crops
  it for "Fill" and turns a film that its file turns. mpv's own zoom and turning stay off, because it
  would have to draw each picture again for them.
- mpv writes the subtitles into a second layer beside the first, in the size of the screen. They don't
  turn with a film that its file turns.
- Subtitles bring two fonts along (`mobile/ios/subtitles.rs`): Inter, and the Chinese and Japanese
  characters of Noto Sans SC under the same family name, so libass takes the one that has a character.
  For any other writing it asks the system. The system would answer with PingFang for a Chinese
  character, whose outlines the FreeType inside mpv can't read: it drew boxes.
- Glass over a film is a blurred view of the system behind the interface. A page tells where its glass
  lies through `VideoData.frost-changed`, as on Linux. The chat of a watch party lies above the pages
  and leaves its place in `LinkData.chat-frost` for the player.
- iOS does not let an app decode a film while it is not on show, so mpv gives its picture up when Akaru
  is left and takes it up again on return. A paused film gets its picture back too. Only a film in
  the small window of the system keeps its picture (8.5).
- mpv changes its layers on the main thread, so nothing there may wait for mpv. A session of the
  player therefore ends on a thread of its own.
- A trailer still goes through the processor (`software.rs`), because on a tablet on its side it plays
  in a sheet over a page. So does a film when the system refuses the layer.

Both systems open Akaru for an `akaru://` link, from a browser, a chat or the camera:

- The links are the ones a desktop takes as an argument: `open`, `play`, `live`, `auto-downloader`
  and `link`, read by `DeepLink::parse`, which refuses anything longer than 8,192 bytes. Any app and
  any web page may send one, so a link names a page or a title and never a file, and one that can't be
  read is answered with one sentence.
- `links.rs` opens them, the same way for a start and for the app that runs. A link to a profile with
  a PIN leads to the profiles and has to be used again afterwards. While nobody has chosen a profile, a
  link that names none is refused.
- `akaru://link?invite=…` fills an invite into Akaru Link and does nothing else: the person presses
  "Continue", and both devices ask before they are paired. An invite waits while the profiles or the
  first steps are open.
- The QR code a computer shows under "Pair a device" holds the bare invite, `akaru-link:1:…`. Phones
  take that as a link too, so a camera that opens links of other apps opens Akaru with the invite
  filled in.
- Android hands the link to `AkaruActivity`, which forgets it once Akaru has read it, and at a start
  from the list of apps. So it is opened once.
- On an iPhone and iPad a link arrives at the delegate of the scene. Slint's own is empty, and
  `apple/Phone/project.yml` names Akaru's in its place (`mobile/ios/links.rs`). Apple's header promises
  a set of links at every start, but there is none when Akaru was started without a link, so the
  delegate asks for something that may be missing.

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
- iOS opens a link only from the main thread, so `mobile/ios/web_page.rs` goes there first. It asks iOS
  itself, because Slint opens only `http` and `https` there, and Apple's settings have an address of
  their own.
- An iPhone gives an app 256 open files, and a torrent with a whole season may need more. Akaru asks
  for 4,096 at its start. It also ends an app that takes too much memory, so a phone keeps at most
  192 MB of pictures, half as much as a desktop.
- A phone doesn't go on with a torrent that nobody watches. Its engine ends 45 seconds after the
  film was closed, and of the episodes it streamed the newest stay, at most 2 GB and for a week
  (`streaming/engine.rs` in `akaru-app`, `keep_newest` in `akaru-torrent`). The torrent of a paused
  film that was left rests with the film and loads nothing (`TorrentSession::rest`). A desktop keeps
  one engine for the whole run and all it streamed.
- Every packet keeps the radio of a phone awake for about ten seconds more. So a phone loads a
  stream in bursts: it fills the buffer with two and a half minutes, at most 128 MB, and rests until
  a minute is left (`CacheProfile::IN_BURSTS` in `akaru-player`). It also asks for the film in pieces
  of 1 MB, because a server that has more to send than the phone takes keeps knocking every few
  seconds, and each knock wakes the radio. With an episode of 4.8 Mbit/s over a line of 50 Mbit/s the
  radio is awake for 90 of the first 300 seconds. Bursts without the pieces need 249, and a buffer
  that is topped up all the time needs all 300. A server that hangs up on a quiet connection gets a
  new one, which costs about 20 seconds more. Larger pieces save a little more, but a phone with a
  small network buffer can't take the rest of such a piece and is knocked at again. The mpv of an
  iPhone loads through FFmpeg and the one of Android through curl, so the pieces are asked for in both
  ways (`stream-lavf-o` and `curl-max-request-size`). curl also asks after a quiet minute whether the
  server is still there, so an Android phone needs 113 seconds instead of 90, and 240 without pieces.
- Films above about 18 Mbit/s fill 128 MB with less than a minute and load without a rest. A channel
  has no end, so it isn't asked for in pieces (`MediaSource::without_end`).
- Covers and seek pictures lie in the folder for caches of the system (`Library/Caches`, and `cache`
  beside the files of the app on Android), which it may empty when room gets short. A phone fills it
  with 256 MB of each at most.
- `AndroidApp::set_window_flags` waits forever when it is called while Slint handles an event, which is
  nearly always, so the window is asked in Java (`AkaruActivity.keepScreenOn`).
- Android takes the window of an app that is left, also in the middle of a drawing. Slint calls that an
  error and leaves its loop, which would end Akaru. `run` in `mobile/android.rs` enters the loop again
  and waits for the next window. Sixty lost drawings without a new window in between are a real fault
  and still end it, but only while somebody sees Akaru: in the background a download or a voice counts
  more than a picture, and nothing that goes wrong with the window ends Akaru there.
- Android shows its own last picture of an app, or the sign of a starting one, until the app says that
  it has drawn. `android-activity` says so before anything is drawn, and the screen stayed black until
  Slint was done. `AkaruActivity.surfaceRedrawNeededAsync` keeps the answer back until `follow` in
  `mobile/android.rs` has seen the drawing, for three seconds at most.
- Android 9 now and then takes the window of an app that is left without calling `surfaceDestroyed`.
  Slint went on drawing for every percent of a download, and the sixty lost drawings ended Akaru.
  `AkaruActivity.noticeALostSurface` looks for itself when Akaru stops, and tells Slint.
- With the window of Android Slint throws away its measured texts, and with them the way a width
  hears that its text has changed. A time or the words of a button then kept the width of before and
  were cut off. Whenever there is a new window, `form::measure_texts_again` names a scale that is a
  thousandth larger and then the right one, which makes Slint ask for every width again.
- A Back key reaches an Android app twice: its press as a key, its release as a call to the
  activity, which is also what the gesture of the system makes. Akaru listens to the call only
  (`AkaruActivity.listenForBack`), and `Form.takes-back` lets the page drop the key. Before
  Android 13 there is no such call, and the key goes to the page.
- Akaru on Android leaves its process with `_exit`. The usual way takes apart the C++ parts while
  the drawing threads of the system still use them, which Android counts as a crash.
- Screen readers get the elements of Slint through AccessKit (`mobile/android/screen_reader.rs`),
  since Slint has no bridge for Android. The Java class of AccessKit is built into the app, because
  Android 9 can't load the copy the library brings along. Only code that is called from Java finds
  the classes of the app, so the bridge is made in `AkaruActivity.connectScreenReader`. A new list is
  told when a property it was made from changes. The place of the cursor is no property of Slint's
  window, so it is read from `has-focus` of the field.
- Slint calls the `changed` handlers before it takes the next event from Android, not after the last
  one. The height of the keyboard arrives as an event of its own. On a device without animations
  nothing followed it, so a page kept the place it had above the keyboard until the next touch, which
  then met the wrong button. `settle_what_changed` in `mobile/android.rs` calls them at once. An
  iPhone or iPad needs no such step: its keyboard comes in many small ones, and the timer behind
  `Form.keyboard-moved` lets the loop turn once more after each. That is read in the code of Slint,
  and the first start goes on with Reduce Motion on both (`BeginTests`).
- A swipe that begins at the edge is Android's own "Back", and the lines of the player, of the
  readers and of Music begin there. `EdgeHold` (`phone/edge.slint`) lies over such a line and tells
  its place, and `mobile/android/grip.rs` passes it to Android, which leaves that one strip to the
  finger. It is given back with the page.
- A keyboard of Android may hold back the word that is being written. Slint keeps such a word out of
  `text`, so a search would wait for the space behind it. `mobile/android/typing.rs` takes the place
  of the method Slint's Java class calls with each letter, and writes the whole text into the field.
- Slint answers every letter with the text of the field. On a slow device such an answer comes after
  the next letter was typed. It then puts the older text back, the keyboard loses the word it is
  writing and writes it a second time ("OrbOrbit"). `packaging/android/slint-typing.patch` changes
  Slint's Java class: while letters are on their way to Akaru it puts its answers aside, and takes
  the last one when `typedIsWritten` says that the newest letter is in the field. It also tells the
  keyboard which word that is when the cursor moves, or an old keyboard deletes at the end of the word
  instead of the cursor; and it starts the keyboard anew when Akaru replaces the word, as Android's
  own fields do, or the word comes back into a field that was cleared. The app brings the
  changed class along, and Android takes it because the class loader of Slint asks the one of the app
  first. `AkaruActivity` logs which of the two runs, and `typing_test` looks for that line. Of its
  twenty words, 15 came out wrong on Android 9 without the patch and none with it.
- Android 9 to 12 name no folder for temporary files. `AkaruActivity` names one in `TMPDIR` before
  anything of Akaru runs. When the start fails, the activity ends its task as well, or Android would
  start Akaru again and again.
- A secure connection is checked by Android itself, with its own list of authorities. rustls asks it
  through `org.rustls.platformverifier.CertificateVerifier`, whose names are given by the crate. Web
  sockets read the same list from the files of the system.
- Android has no home folder for an app, so the torrent engine is told where to keep its list of
  peers.
- Subtitles bring Inter along, which knows Latin, Greek and Cyrillic letters. For every other writing
  libass asks fontconfig, which reads its list from the file that `AkaruActivity` names in
  `FONTCONFIG_FILE` before anything of Akaru runs. `with_subtitle_font` writes that file: the fonts of
  Android without the ones with serifs, and a folder in the cache for what fontconfig has learned
  about them. Without that folder every film would begin with reading two hundred fonts.

### Power, mobile data and memory

`akaru-device` is the one place that knows the state of the phone. `app.device().condition()` says
whether Akaru is on show, whether somebody left it for longer than three seconds (`away`), whether the
device saves power, is too hot, is on a metered network or in low data mode. While a film goes on in a
small window (`small_window`) nobody has left, but `shown` is still false, so the interface rests and
the film doesn't. `watch` tells every change, `watch_memory` every warning that memory is short. On a
desktop `is_handheld` is false, the condition never changes, and nothing below happens.

| | iPhone and iPad (`mobile/ios/device_state.rs`) | Android (`DeviceState.java`) |
|---|---|---|
| On show | `form::show_seen` from the window | the same, from the activity |
| Saving power | `isLowPowerModeEnabled` | `isPowerSaveMode` |
| Too hot | `thermalState` serious or critical | thermal status moderate or higher |
| Metered, low data | `NWPathMonitor`: expensive, constrained | the capabilities of the network, Data Saver |
| Memory short | the memory warning | `onTrimMemory`, `onLowMemory` |

What Akaru does with it is asked of `Condition` by name (`spares_power`, `spares_data`,
`preloading`, `shares_torrents`), so a rule stands in one place:

- **Away**: Akaru Link closes its connection unless a party runs, the watch over the library folders
  rests, looking for new episodes, refreshing AniList and trying to reach a server again wait, and a
  paused film gives back its decoder, its stream and its preview pictures after a minute
  (`pages/player/away.rs`). A film from a paired computer stays open, and Link with it; Link also
  stays while a computer reads aloud. An episode
  that ends after Akaru was left waits: the next one doesn't begin where nobody sees it. On return
  Link connects again and folders and servers are looked at once. Music, Read Aloud, a party and what
  downloads go on.
- **Saving power or too hot**: `Motion.calm` stops movement that only decorates, `Veil` draws a plain
  surface where there was blur, only the next page is loaded ahead, seek pictures are made only when
  asked for, and pauses between refreshes are four times as long.
- **Metered or low data**: automatic downloads wait for Wi-Fi. A download somebody starts asks once,
  and the answer is the switch "Download over mobile data" in Settings. It holds for Akaru's own voice
  too. Nothing downloads before the device has said which line it has
  (`DownloadEngine::open_until_traffic_is_known`). A stream takes the largest
  version that is not taller than 720 lines when the server has several and nobody chose one
  (`little_data.rs`). It doesn't ask a server to convert a film.
- **Not on show, saving power or metered**: a torrent uploads at most 16 KB a second, no matter
  whether it is streamed or downloaded. Nothing at all isn't possible, the engine needs a little to
  stay in touch with others.
- **Memory short**: `ArtworkStore` keeps 24 MB, the picture cache of the servers is emptied, and a
  manga keeps two pages on each side. What is on show stays, because the interface holds it itself.

A download tells the interface once a second on a phone, every five seconds when Akaru is not on
show, and is written to the disk every five or fifteen seconds. If the app is ended in between, it
goes on from the length of the file.

A phone loses its line in tunnels, lifts and flight mode. While it has no network at all
(`Condition::cut_off`, `Traffic::CutOff`), downloads stop, say "Waiting for a connection" and use up
none of their tries. They go on as soon as there is a network again. An iPhone counts as cut off until
it has said for the first time which line it has.

There may also be a line while the server is out of reach. A download then tries again on a phone
for about ten minutes and not for 15 seconds, and a try that moved it forward starts the
count anew (`Coverage::Patchy` in `akaru-downloads`). That holds only for tries that cost next to
nothing. A server that begins the file anew each time, a torrent and a video from the web keep the
usual four, or they would empty the battery and use up the mobile data.

Drawing video in software waits for mpv to announce a picture instead of asking every 16 ms, on every
system.

The radio of a phone stays awake for some seconds after every request, so while a film plays nothing
asks at a fixed pace of its own. The server hears the place in the film together with a burst of the
stream, because the radio is awake then anyway (`stream_loading.rs`, `playback/reporting.rs`), and
otherwise once a minute. It hears at once when the film is paused, moved or ended. Plex, and a
server that repacks or converts the film, hear at least every 30 seconds, because Jellyfin stops
converting after a minute without a word; a film that Plex converts stays at 10. The place on the
device itself is still written every 10 seconds. The bell doesn't look for new episodes, open
connections are probed once a minute instead of every 15 seconds, and one that nobody uses closes
after five seconds, while the radio is awake anyway.

An open Home asks its servers again as on the desktop (`pages/home/renewal.rs`). On a phone somebody
looks at it while Akaru is shown. Its timer stops when Akaru is left. Whoever comes back after a
minute or more has the new rows about five seconds later, and an open Home asks every five minutes,
or every twenty when the device saves power or is too hot.

A desktop feeds its sound output silence for ten minutes of a pause, so that the first moment of
sound isn't swallowed (`output_rest`, 2.12). A phone leaves that out, because it would cost power for
as long as the pause lasts.

A new timer or loop on a phone has to say what ends it: `resting::follow` tells a page when Akaru is
left and when somebody is back, `Device::pause_between_refreshes` is a pause that lasts until Akaru
is on show.

### What moving costs

A phone draws the whole window again for every step of a scroll: on Metal and Vulkan Slint has no
part of it that stays. Two passes over the window are the least, a page makes ten to twenty draws,
and at 120 pictures a second there are 8 ms for each. What Akaru does on touch (`Form.touch`), a
desktop looks and works as it did:

- **A card, a row and a tile are drawn once** and then move as one picture (`KeptCard`,
  `KeptDrawing` in `components/kept.slint`). `rests` is false while something in it moves, a light or
  a picture that fades in, because it would be drawn into its picture again each time. A card gives
  its picture back when it is no longer `near` the window.
- **No blur scrolls.** Each blur copies and draws what lies behind it, about eight passes. Glass
  buttons, tabs and the sign of a pull are plain on a phone; the bar and sheets keep their blur, they
  stand still.
- **`opacity` belongs on a single picture or text.** On anything with parts Slint draws the parts
  into a layer as large as the window first. The alpha goes into the colours instead, as in a sign
  that leads nowhere (`spent` of `ThumbSign`), or the dimmed
  part lies inside a `KeptDrawing`, as a past episode in Today does. A cover that comes in fades
  through `strength` of `FillPicture`, which belongs to the picture itself; `opacity` on the whole
  `FillPicture` costs a layer for every cover that arrives.
- **What is scaled has one clip.** A round clip around another clip makes Skia draw a mask on the
  processor and upload it for each step, 1.6 million points for a big card of Home. The round
  corner belongs to the picture itself (`corner` of `FillPicture`), and the words on such a card are
  a `KeptDrawing`, because every new size draws their letters again.
- **A sign that lights up changes its opacity, not its colour.** Every new colour of an `Icon` draws
  its picture again and uploads it. A light that is already dark takes no time to fall
  (`Glow` in `components/glow.slint`), otherwise the row under a lifted finger would be drawn anew
  for as long as the light fades.
- **A fade starts only when its value changes.** Slint starts an animated property over whenever
  something it reads is touched, even when the value stays the same, and a kept drawing around it is
  drawn anew until the fade is over. `FocusRing` therefore keeps its state in a property of its own
  that a `changed` handler sets; before, every card that came into a library drew its ring for
  180 ms.
- **Long lists keep their places.** A row that leaves at the top is used for the one that comes at
  the bottom (`Slots`), and what depends on the scroll is a whole number that only changes when a
  row does (`KeptNumber`), so nothing is shaped or uploaded twice. The big pictures of Home
  do the same: a turn moves three cards on, and only the new one gets a new cover
  (`FeaturePicture`, `KeptPicture`).
- **What nobody can see is not drawn.** A backdrop without a picture leaves its shades away. The
  paragraphs of a novel that are more than half a screen from the page are invisible, so Slint skips
  their parts and only the visible ones look at the scroll. Slint draws a kept drawing even where
  nobody sees it, so a shelf keeps those of the cards in sight only (`near` of a card): otherwise a
  shelf that comes in would upload its hidden covers too, in the picture that has the most to do.

`--scroll-bench` measures it on any page (part 6, 6.13.9).

### Read Aloud with the voices of the device

iOS and Android bring good voices along. They are ready at once, need no download and cost little
power, so a phone starts with them: "Read aloud" shows the buttons and no sheet. The best voice in
the language of the book is taken, otherwise one in English, then one in a language of the device. A
voice somebody picks stays, also for other books in its language; a book in another language gets a
voice that can read it, unless somebody picks one for that language too.

- `akaru_tts::DeviceVoices` is what a system has to offer: its voices, and speech for one line of
  text with the place of each word. `Speaker` makes a `Synthesizer` of it, so everything after it is
  the same as for the other engines. `App::offer_device_voices` is called once at the start
  (`mobile::offer_voices`). Without that call the family doesn't exist, which is the desktop.
- The system never plays the sound itself. Akaru asks for the samples, brings them to 24 kHz and
  plays them through mpv like any other speech, which keeps the clock, the pauses, the lock screen
  and going on in the background as they are. The voice always speaks at its usual speed, because
  Android's engine doesn't keep to the speed it is asked for; `tempo::stretch` changes it.
- Android (`mobile/android/voices.rs`, `SpeechEngine.java`): `synthesizeToFile` writes to
  `/dev/null`, and the samples come through `onAudioAvailable`. For files `onRangeStart` tells its
  three numbers in another order than the documentation (frame, start, end), on Android 9 as on 16;
  `marks_from_android` understands both. Only voices that are installed and work without a
  connection are offered, so nothing a person reads leaves the phone. Without an engine the sheet
  says which one to get and offers Kokoro.
- Google's engine lists a bare entry for each language, `en-US-language`, and offers it as its
  default. It only stands for another voice, which can be one on Google's servers, and on one
  emulator it refused every sentence. `Cast` leaves it out where a real voice for the same language
  and country exists.
- When a voice Akaru chose by itself refuses its first line, the next best voice of the same language
  reads it, three voices in all, and only then does the sheet say that none answers. A voice that
  refused is passed over until Akaru is started again (`TriedVoices`), and nothing of it is stored. A
  voice somebody picked is never replaced, and neither is one that has already read a line.
- Android reports an engine's error for `synthesizeToFile` only if the engine calls `done()` after
  it. `SpeechEngine` therefore queues a silence of a millisecond behind each line: when the silence
  starts and the line has not ended, the voice refused. A voice that says nothing at all within the
  time below counts as one that refused, too.
- An engine that has just been started lists only the voices on its servers at first, and takes its
  time for the first line. Akaru waits up to six seconds for a voice it can use and up to 25 seconds
  for that line, and says "Getting the voice ready…" when opening takes longer than most of a
  second. An engine that ended is connected again.
- The lock screen names the chapter that is read, not the one that is shown, and keeps one card
  while sentences and chapters change.
- iPhone and iPad (`mobile/ios/voices.rs`): `writeUtterance:toBufferCallback:toMarkerCallback:` of
  `AVSpeechSynthesizer`, asked for on the main thread. The best quality comes first, the voices
  Apple calls novelties are left out, and the old robot voices come last.
- A place of a word that can't be true (out of order, or at a speed nobody speaks) makes the line
  fall back to the estimate from its syllables (`device/marks.rs`).
- The device speaks a line in a fraction of a second. So a minute is prepared in one go and the
  processor rests until twenty seconds are left (`Supply::Batches`). The engine is let go half a
  minute after listening ends.
- Kokoro stays a choice, with a sentence about its download and the battery. It gets half of the
  processors at most. While enough speech waits, its threads tell the system that there is no hurry
  (`tts/haste.rs`: `QOS_CLASS_UTILITY` on iOS, a nice value of 10 on Android), so it may use its
  small cores. Akaru never loads it before somebody opens the buttons of Read Aloud, and while the
  phone saves power not before Play is pressed.
- A paired computer with Akaru Host turned on reads for a phone with the voices it has (part 2.10).
  The phone then computes nothing. It fetches a minute of sound in one go, about 3 MB, and asks for
  more when twenty seconds are left. The connection stays open in between, and iroh sends a small
  packet over it every five seconds, so the radio doesn't rest completely.
- To switch the voices of one system off, remove its `offer_voices`. The phone then has Kokoro and
  the two Qwen models, as before.

### Building the apps

| | Script | Needs |
|---|---|---|
| iPhone and iPad Simulator | `scripts/mobile/run-ios-sim.sh [ARGUMENTS FOR AKARU]` | a Mac with Xcode and XcodeGen; mpv comes as the Swift package `edde746/mpv-build`, about 1 GB |
| iPhone and iPad | `scripts/mobile/run-ios-device.sh [ARGUMENTS FOR AKARU]` | the same Mac, a device connected to it, and an Apple developer team to sign the app |
| libmpv for Android | `scripts/mobile/fetch-libmpv-android.sh FOLDER` | nothing; it downloads version 1.1.0 of `dev.jdtech.mpv:libmpv` from Maven Central and checks it |
| Android | `packaging/android/build-apk.sh OUTPUT.apk FOLDER/arm64-v8a` | the Android SDK 35 with the platform of Android 16 (`platforms;android-36`) and NDK, whose licence has to be accepted, named by `ANDROID_HOME` and `ANDROID_NDK_HOME`, and a JDK |

Both iPhone scripts build `akaru-slint` as a static library, hand the frameworks it names to Xcode
and start `apple/Phone/main.m`, which only calls `akaru_start`. `scripts/mobile/ios.sh` holds what
they share. The first one takes a Simulator that is running, or the first iPhone it finds. These
variables change what they do:

| Variable | What it does |
|---|---|
| `AKARU_DEVICE=ipad` | takes an iPad in the Simulator; for a real device it is the name or number `xcrun devicectl list devices` shows |
| `AKARU_SIMULATOR=UDID` | takes this Simulator |
| `AKARU_PROFILE=dev` | builds without optimising, which is quicker |
| `AKARU_STAGE=1` | builds Akaru so that it can use the made-up services of 8.6, starts them, sends Akaru there, and stops them at the end |
| `AKARU_STAGE_PORT=4710` | another port for those services than 4700 |
| `AKARU_PROPS=FOLDER`, `AKARU_VOICES=FOLDER` | where those services find their film, their music and the voices |
| `AKARU_INSTALL_ONLY=1` | installs the app in the Simulator and does not start it |
| `AKARU_TEAM=ID` | signs the app with this team, installs it on the connected iPhone or iPad and starts it there |
| `AKARU_BUNDLE=NAME` | gives the app another bundle name than `app.akaru.mobile`, which belongs to one team only |

Without `--silent` a video plays through the speakers of the Mac. An argument Akaru does not know
ends it at once.

Without `AKARU_TEAM` the script for a real device only builds the app and leaves it unsigned, which
proves that it compiles and links for one.

The app has run on an iPhone 18 Pro and an iPad Pro 11-inch (M5) with iOS 27.2 in the Simulator of
Xcode 27.3. It builds for a real iPhone and iPad. Signed, it was put on one iPhone and tried there by
hand; none of the tests below has run on a real device.

Two parts are built differently for an iPhone or iPad. mpv arrives only when Xcode puts the app
together, so `crates/akaru-player/src/mpv/sys.rs` names its functions itself there and `libmpv2-sys`
stays out. And the torrent engine uses the copy of `librqbit-dualstack-sockets` in
`crates/akaru-torrent/dualstack-sockets`, because version 0.7.0 ties a socket to a network the way of
Linux on iOS and does not build. The copy can go once a newer version builds for iOS.

The Android script puts `libakaru.so` beside libmpv and compiles every Java file under
`packaging/android/java` into the app. `AkaruActivity` there is the activity Android starts; what the
Rust code can't ask of Android itself gets a class beside it. The icon and the first picture of the
app are in `packaging/android/res`.

The script also takes the Java class of the Slint version in `Cargo.lock` and applies
`packaging/android/slint-typing.patch` to a copy of it. When Slint was updated and the patch no longer
fits, the script stops. Then look at `setText` and `update` in the new
`java/SlintAndroidJavaHelper.java` of `i-slint-backend-android-activity`. If Slint still lets an older
answer replace newer letters, make the same change there and write the patch anew with `diff -u`; if
it doesn't, leave out the patch, `typedIsWritten` and the count in `mobile/typed.rs`. `typing_test` on
Android 9 shows which of the two it is.

The script takes these variables:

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

### Films on Android

A film has a surface of its own below the interface (`VideoSurface.java`,
`akaru-present/src/surface_view.rs`). libmpv draws into it by itself, and the interface is drawn only
when something in it changes. That is what keeps a phone cool during a film.

- The view is the first child of the outermost view of the window (`getDecorView`). Its place then
  equals the place in the window on every Android; the content view ends at the bars before
  Android 15. The window above is see-through while `VideoData.subsurface` is set.
- Android gives and takes the surface on its own thread. From there it goes straight to libmpv
  (`WindowOutput`), never through Slint's loop: Android's thread waits for Slint's whenever the window
  changes, so both would wait for each other. Nothing in Rust waits for Android's thread either.
- From Android 10 on the film lies in a layer of its own (`FilmLayer.java`) that hangs below the view.
  The view loses its surface whenever Akaru is left or the screen goes dark; the layer is only taken
  off and stays for 90 seconds, and with it libmpv's window, the decoder and everything loaded ahead.
  Back in that time the picture is there at once. Turning the device only gives the layer another
  size.
- The first picture after a change of size still has the old one, because Android hands out a buffer
  ahead. A film that plays draws the next one anyway. A paused film would stay torn, so it is drawn
  again 100 and 500 milliseconds later (`WindowOutput::draw_again`).
- After those 90 seconds, and on Android 9 right away, the video track is switched off. No decoder
  runs then, and the place stays. With the next surface the track comes back at the same place, but
  libmpv has thrown away what it had loaded and loads it again.
- A film that was let go (8.5) is opened again only once the surface is there: a picture that is added
  to a film already open moves its place by up to a second. While a film loads, libmpv has no output
  yet. So `WindowOutput::show` calls a surface refused only when libmpv itself has set `force-window`
  back to "no"; only then does Akaru turn to OpenGL, and the film stays at its place.
- One view serves every film. `Lending` keeps apart who wants its surface and who has it, and `show`
  always begins with a new surface, so that a film never starts on the one of the film before.
- A trailer has a player of its own, and the processor draws it.
- `StartupProfile::surface_view` lets the chip decode. If the chip can't hand its pictures over they
  are copied, and what the chip doesn't know the processor decodes. The picture is scaled the
  cheapest way. Dithering stays on: the surface has 8 bits for each colour, and dark gradients of a
  film with 10 would show steps.
- The screen hears how many pictures the film has each second (`Surface.setFrameRate`), so that a
  screen with 120 pictures can show each one equally long.
- The blur behind the controls doesn't reach the film; they stay dark glass. The menus of a phone lie
  over Akaru's own words and buttons as well, so they are all but solid there (`PlayerStage.sheet`),
  and so is the chat of a watch party (`Popout.solid`). Beside the list of episodes on a tablet the
  film has square corners, and the interface draws a ring over them.
- A decoder of Android can stop answering. FFmpeg then asks it again and again inside libmpv's own
  thread, and whoever asks libmpv something waits with it. So the surface is given, changed and taken
  back on a thread of its own (`akaru-present/src/errands.rs`), and Android waits three seconds at
  most. A film that should move and has been silent for two seconds is asked for a sign of life
  (`SignsOfLife` in `akaru-player/src/policy.rs`). Without an answer within six seconds the session is
  given up, never ended, because its end would wait, too. The router then opens the film again with
  a new one that decodes in software (`PlayerHost::start_in_software`), and Akaru keeps it until it
  is started anew. The page below an upright film stays filled (`PlayerTouch.opened`), and a message
  that is being written in the chat of a watch party keeps the keyboard. The H.264 decoder of
  Google's arm64 emulator on a Mac really hangs, and there the film plays by itself after 12 to 14
  seconds. During three of them Android's main thread waits for the surface of the session that was
  given up.
- If libmpv refuses the surface, the film is drawn into Slint's own window as on the desktop
  (`GlUnderlayPresenter`), and without OpenGL by the processor. libmpv says no by setting
  `force-window` back to "no". When the surface comes while a film is still loading, libmpv opens its
  window only with the first picture (`FilmWindow::OpensWithTheFilm`), so the presenter goes on asking
  until then. Whenever Akaru is left, Slint's window goes, and mpv then puts the picture track away.
  With the next window the presenter switches the track off and on again
  (`RenderSource::show_the_picture_again`), because mpv still takes it for chosen.
- A track that is switched on while the film is paused shows no picture if the next one lies more than
  50 milliseconds ahead, as in a film with fewer than 20 a second. So a paused film is sent to the same
  place once more (`MpvHandle::seek_to_the_same_place`), as on iPhones.
- The bars of Android are hidden while a film fills the screen (`Form.bars-changed`,
  `AkaruActivity.showBars`). Slint's own full screen isn't used on phones: there it hides nothing and
  only reports the safe edges as zero.
- A film that fills the screen turns a phone on its side (`lie_sideways`). A tablet with Android 12L or
  newer stays the way it is held: when an app asks for a turn, those systems leave the screen as it is
  and shrink the app into the middle, where nothing beside it answers a finger.

### A film in the small window of the system

A film, an episode or a channel goes on in the picture in picture of Android or Apple, by a button in
the player or by itself when somebody leaves Akaru while it plays. "Small window when you leave
Akaru" in Settings turns the second off. A device without small windows shows neither the button nor
the setting. A paused film opens none, and neither do music, Read Aloud and films the processor
draws.

| | Android | iPhone and iPad |
|---|---|---|
| Code | `PictureInPicture.java`, `PictureButton.java`, `mobile/android/small_window.rs` | `mobile/ios/small_window.rs` |
| What is small | the whole activity; the interface hides and only the film is left | the layer of the film; Akaru stays behind it or in front |
| Opens by itself | Android 12 and later: the system, told beforehand (`setAutoEnterEnabled`). Android 9 to 11: Akaru, when it is left (`onUserLeaveHint`, and `onPause` for makers that leave the first out) | the system (`canStartPictureInPictureAutomaticallyFromInline`) |
| Buttons | ten seconds back, play, ten seconds forward, and the next episode where there is room; channels instead of seconds on live TV | the ones of Apple |
| After the button in the player | Akaru is the small window | Akaru stays on show and says where the film is, with "Watch here" |

What both share stands in `small_window.rs` and is tested without a device: which buttons there are,
which shape the window gets, where the picture lies in the player, and what the player hears
(`News`). `pages/player/small_window.rs` is the player's side.

- While the window is open nobody has left Akaru (`Condition::small_window`), so nothing pauses the
  film or lets it go. The interface behind it rests.
- Closing the window pauses the film and keeps the place. So does a dark screen, and the film stays
  paused then.
- When a film is over and nothing follows by itself, or it can't be played, the window closes.
- A film that breaks off is opened again at its place (`pages/player/recovery.rs`). In the small window
  it plays on, and the window stays open meanwhile (`has_run_out`). If nobody sees Akaru, it comes back
  paused, and so does a paused film.
- Android does not say why a small window ended, and makers tell the two signs, "stopped" and "large
  again", in different orders. `Switch` in `small_window/signs.rs` waits for both before it
  decides whether somebody returned or closed the window.
- Android lets a window be at most 2.39 times as wide as high, or as high as wide. A film beyond that
  keeps black edges.
- The interface is drawn twice whenever the small window changes its size, although nobody sees it.
  Android scales everything in a window by the last picture of the window itself, and would show the
  film too small otherwise.
- The surface of the window may be gone when Android says that the small window ended. Handing it on
  then ends the app, so `AkaruActivity.catchUp` asks first.
- Android 9 takes the surface of a small window when the screen goes dark and never gives it another
  one: after the light the window was empty, and a film that went on could only be heard. The half of a
  split screen that nobody touched last fares the same. `PictureInPicture.askForASurface` sets the
  attributes of the window again, and Android makes one.
- Android 9 and 10 give a small window a shadow, make its surface larger by 27 pixels on every side for
  it, and never take that back. Slint fills the whole surface, so everything stayed 5 percent too large
  afterwards. `AkaruActivity` lays its root view far below its place (`setTranslationZ`): then there is
  no shadow and no edge.
- Somebody can forbid small windows for one app, and some makers do it for every new app. The button
  then opens the page of the system where it is allowed, or the page of the app if a maker left the
  first one out.
- On Apple's systems `Flight` in `small_window/flight.rs` holds the steps, because "bring the film
  back" is also said when Akaru closes the window itself. The film is told to go on without the
  window (`DesktopPresenter::stay_on`) before Akaru is left, and mpv writes the subtitles into the
  picture while it is small.
- Apple's bar shows the place from the clock of the layer. Akaru tells it again after a pause, a jump,
  and when both are more than a quarter of a second apart. It does so while the film is large too:
  the window opens by itself only when Apple has heard that the film plays. A film that fills the
  screen opens it even without `canStartPictureInPictureAutomaticallyFromInline`, so with the
  setting off Akaru says that the film rests until the button is pressed.
- Apple ignores `stopPictureInPicture` while Akaru is in the background. A film that ends there is
  closed by letting its controller go and making a new one. Taking the source away from the
  controller closes the window as well, but then Apple's sign stays over the film.
- An iPhone in the Simulator has no small windows, an iPad there has.

### After Akaru is left on Android

Android stops an app that is not on show unless one of its services stands in a notification. Akaru
has two. The Java classes only hold what Android wants from a class; Rust decides, and
`mobile/android/java.rs` names every method that either side calls.

| | Music and Read Aloud | Downloads |
|---|---|---|
| Service | `PlaybackService`, type `mediaPlayback` | `DownloadService`, type `dataSync` |
| Decided in | `native_media/android.rs` | `mobile/android/downloads.rs`, `transfers.rs` |
| Begins | when the sound begins | when a download really runs, not while it waits for Wi-Fi |
| Ends | when the queue ends, and ten minutes after a pause | when no download is left that can go on |
| Holds | the processor, while something plays | the processor and the Wi-Fi |

- The buttons belong to a `MediaSession` (`MediaControls`), which the lock screen, headphones and a
  car use too. `SoundWatch` hears of calls, other players and headphones that were pulled out.
- Between two chapters of Read Aloud nothing plays. The service then waits twenty seconds for more,
  because Android does not let an app that is not on show start one.
- The notification of the downloads says the title, how far it is and how many more wait. "Pause" and
  "Stop" both pause all of them and delete nothing; after "Pause" a notification with "Resume" stays.
  It changes at most once a second, and with the screen off only for another title.
- A phone that loses its line for a moment keeps the service for a minute. After that the service
  ends, a notification says "Waiting for Wi-Fi", or "Waiting for a connection" without any network,
  and has "Stop", and Android is asked for one job (`WifiJob`) that begins once there is an unmetered
  network. Any network will do if there was none and downloads may use mobile data. Android 12 and
  later let no service begin while Akaru is not on show, but a job may.
- A download that waits without having begun, for example after "Wait for Wi-Fi", gets the same job
  when Akaru is left. Nothing says so before it moves.
- There is one job, even if several downloads wait for different things. No network at all comes
  first. A try that is due within the hour comes before the Wi-Fi if downloads may use mobile data,
  and after it if they may not.
- A server can ask Akaru to come back in an hour. When nothing else is left and the next try is more
  than a minute away, the service ends at once, so that it doesn't hold the processor for nothing.
  The notification says "Waiting to try again", and the job begins at that time, on any network if
  downloads may use mobile data. When a job begins, the downloads look at the clock again: the timer
  of the next try stands still while the phone sleeps. With the screen off Android bundles such jobs,
  so it may begin minutes late.
- The job is held open while downloads move, and the notification then says how far they are. Akaru
  takes no lock of its own for it. Android ends a job after about ten minutes and begins it again by
  itself. A job in which nothing moves for half a minute is given back and tried again later. It is
  cancelled when nothing waits any more, after "Pause" and "Stop", and when Akaru is open and the
  service takes over. `transfers/wifi_job.rs` decides all this.
- If Akaru was ended meanwhile, the job doesn't start it. The notification then says what is back,
  for example "Wi-Fi is back. Open Akaru to go on", and opens the queue of the downloads
  (`akaru://downloads`). A phone in deep
  sleep begins jobs only in the short breaks Android makes in it. After a restart of the phone there
  is no job, and the downloads go on when Akaru is opened.
- What is said while no service runs has a number of its own (`RESTING`), because Android removes the
  notification of an ended service a moment later.
- Android 15 gives `dataSync` six hours a day. Then the downloads wait, a notification says so, and
  they go on when Akaru is opened. Android 14 also knows data transfer jobs without that limit, but
  a job may only begin while Akaru is on show, starts the app without its window, which Akaru can't
  do, and would leave Android 9 to 13 on the service anyway.
- Akaru asks to show notifications when the first download begins, and shows the one of that download
  as soon as they are allowed (`DownloadService.showAgain`). After a "no" it doesn't ask again;
  a question that was only closed comes back with the next download. Turning on "New episodes" asks
  for the same permission. Everything else works without them. The buttons of music are shown either
  way.
- Back at Home puts Akaru into the background (`AkaruActivity.finish`). Android 9 to 11 would end it
  otherwise, and the music with it.
- Swiping Akaru out of the list of open apps ends it, with its music and downloads. The downloads go
  on at the next start. Both services carry `stopWithTask`; without it Android starts them again on
  their own, with no window and nothing to do.
- Android 12 and later change the system colours with the wallpaper and begin every open page anew
  unless it says that it looks after that itself (`assetsPaths` in `configChanges`). Akaru's process
  ends with its page, so the manifest says it. Only the platform of Android 16 knows the word, which
  is why the manifest is linked against it. The app still aims at Android 15.
- The page has no task affinity, so no other app can put a page of its own into Akaru's place in the
  list of open apps.
- `res/xml/moving.xml` keeps all files of Akaru out of the backup and out of the move to a new phone:
  the key that opens the saved sign-ins stays in the old one.
- While music plays and Akaru is not on show, the player is looked at three times a second and not
  ten times (`UNSEEN_LOOK` in `pages/music/transport.rs`).

### After Akaru is left on an iPhone or iPad

From iOS 26 on a download goes on after Akaru is left or the iPhone is locked, as a
`BGContinuedProcessingTask` (`mobile/ios/downloads.rs`). The system shows it with the title, how far
it is and a button to stop it.

- Akaru asks for it when a download begins, because iOS grants it only to an app that is on show.
  One task carries the whole queue. Its bar counts everything since the queue began, so it never
  goes back when one download ends and the next begins (`transfers/batch.rs`).
- Its name is the identifier of the app with `.downloads` behind it, and is in
  `apple/Phone/project.yml` under `BGTaskSchedulerPermittedIdentifiers`. Without that entry iOS
  refuses it.
- iOS may end the task, and so may its owner. The downloads then stop with Akaru, keep what they
  have, and go on when Akaru is opened, which asks for a new task.
- Where there is no such task, on an older system, in the Simulator, or because iOS refused it,
  Akaru takes the half minute every app may have after it is left.

### New episodes

"New episodes" in Settings, or the question the schedule asks once, lets a phone or tablet tell when
an episode is out. Nothing runs for it: whenever Akaru has fresh data it hands the system the next
60 notifications with their times, and the system shows them, also with Akaru closed. An iPhone keeps
at most 64. The plan reaches 30 days ahead, as far as Home looks for "Airing next", so it asks
AniList nothing that Home doesn't ask already.

| | Where |
|---|---|
| Which episodes, their words, times and names | `crates/akaru-app/src/reminders.rs` |
| When a new plan is made, the permission, a tap | `crates/akaru-slint/src/reminders.rs` |
| iPhone and iPad | `mobile/ios/reminders.rs`: one `UNNotificationRequest` for each |
| Android | `mobile/android/reminders.rs` and `EpisodeReminders.java`: the plan is stored, and an alarm waits for the next of them |

- It tells about the titles the schedule marks as "Following": Watching and Planning on AniList and
  what is in the library, in the languages chosen there. Watched episodes are left out. Episodes of
  one title at the same time become one notification.
- The name of an episode is in it only when Akaru hides no spoilers.
- A new plan is made 15 seconds after the last change to a list, the library, a setting or the
  profile, and when Akaru comes back on show. A plan that did not change is not handed over again.
  Another profile brings its own switch and its own plan. A schedule is kept for three hours, so an
  episode that was moved gets its new time when Akaru is on show after that.
- The switch is off until somebody turns it on, and only then the system asks for the permission.
  After a "no" the switch stays on, and a row below it says where to allow them and opens that page
  of the device.
- A tap opens the title, also when Akaru was closed. The notification carries the `TitleKey`.
- Android wakes for it without the permission for exact alarms, so it may be late: up to ten
  minutes, and up to an hour on a phone that has lain untouched for long. Two alarms wait for the
  next episode, because `setWindow` keeps to the ten minutes and only `setAndAllowWhileIdle` wakes a
  phone in its deep sleep. Whichever comes first shows it and sets both again. They are also set
  again after a restart and after an update of Akaru.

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
| `touch_watch` | signs in to Jellyfin or Emby, plays an episode, skips the opening, changes the subtitles, finds them kept in the next one, plays it faster; every look of the player on its side, and its controls come, stay and go as they should; loses the server in the middle of an episode, reads why, and goes on at the same place with "Try again" |
| `touch_own` | finds a film somebody put into Akaru's folder, gives it its AniList number, and plays it from the library |
| `touch_plex` | signs in to Plex, plays an episode, and the server hears how far it came |
| `touch_mark` | holds an episode and marks it as watched and back, once each on Jellyfin, Emby and Plex, on a phone only; no other episode changes |
| `touch_online` | turns offline mode on, opens Music and Home, and is back online with one tap, in every style of a phone and on a tablet on its side |
| `touch_stream` | connects Real-Debrid and plays an episode from a stream site, a torrent and the debrid service |
| `touch_save` | saves an episode and plays it with the server gone |
| `touch_manga` | opens a manga from the list, saves a chapter, reads it with the source gone, turns its pages with a swipe and a tap, makes it one long strip, and stays on its page when the device turns |
| `touch_extend` | adds a repository, installs an extension, goes through the arcs and side stories of a web novel, and reads it |
| `touch_listen` | starts Read Aloud from a tapped line of a book, scrolls the book instead of turning its pages, and stays at its paragraph when the device turns |
| `touch_speak` | lets a made-up voice of the device read a book at once, from a tapped line, with another voice and another speed, and reads what a phone without a speech engine says |
| `touch_hear`, `touch_tune` | plays an album with its words, and a channel of Live TV |
| `touch_track` | connects AniList through the browser and with a token, edits a list entry, and watching reaches AniList, Trakt, Simkl and MDBList |
| `touch_browse` | turns the seasons of a series of Jellyfin and of Plex, follows the schedule to a title with its related titles and characters, opens a title of Discover, and pastes a web link into Spotlight |
| `touch_find` | finds a film as the best match and among everything in the library, opens the filters, and hides spoilers |
| `touch_ask` | asks Seerr for a season |
| `touch_pair` | pairs with a computer over Akaru Link, plays from its library, joins its watch party and answers in the chat, and sends it Pause and Play |
| `touch_host` | chooses the voice of a paired computer, reads a book with it, and reads on with a voice of the device when the computer is gone |
| `touch_guard` | opens a profile with its PIN |
| `touch_rest` | leaves a paused film until it is let go and finds it again at its place, also when it is left twice or the server is away on return, comes back sooner and finds it untouched, leaves at the end of an episode and finds the next one only after coming back, answers once whether mobile data may be used, and saves power. The state of the phone in it is made up |
| `touch_float` | puts a film into the small window and reads on the page behind it where the film is, upright and turned. The window in it is made up |
| `touch_links` | opens `akaru://` links over whatever is open, meets a profile with a PIN, and gets an invite filled in and nothing more |
| `touch_remind` | turns on "New episodes" from the schedule and in Settings, is refused and finds the way to the settings of the device, gets the plan, taps a notification, and feels a held card. The system in it is made up |

They take memory, so run a few at a time. Each starts a process of its own with no network but the
computer itself: `unshare` closes it off on Linux, `sandbox-exec` on a Mac. Elsewhere they are skipped.

Video is played by libmpv without a window, and pictures are drawn in software, so blur and the
video itself are missing in them. The Simulator shows both.

### The made-up services

`crates/akaru-stage` answers for Jellyfin, Emby, Plex, AniList, the numbers that link a series of a
library to AniList, the list of dubbed episodes, the popular films and series of the schedule,
MyAnimeList, Trakt, Simkl, MDBList, the web novels of MangaBaka, Real-Debrid, Seerr, a shop with four
extensions, a torrent with one seeder, the voices of Read Aloud and a computer on Akaru Link. All of
them share one address, and the first part of the path names the service:
`http://127.0.0.1:4700/graphql.anilist.co/`.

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
`open/SERVICE`, `slow/on`, `slow/off`, `season` and `invite` change what happens. `dead/on` lets
every service hang up without an answer, until `dead/off`. After
`busy/SECONDS` a film's file is refused with that `Retry-After`, until `busy/0`. With the feature
`link`, `party/begin` lets the made-up computer host a watch party for every device paired with it,
`party/hold` pauses its film, `party/go-on` plays it again, and `GET /stage/party` tells who is
there, where the film stands and what was written.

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
| `WritingTests` | writes with the keys of the device, above the keyboard, and puts the keyboard away with return, by scrolling and by closing; the letters of a long search written last stay in sight |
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
`AKARU_SIDEWAYS=1` lays an iPad on its side before each test, also the ones without the services;
there Akaru has the layout of the desktop. `AKARU_PICTURES=FOLDER` keeps the pictures of such a run
apart.

| Tests | What the finger does |
|---|---|
| `BeginTests` | goes through the first start with a name, a style and Jellyfin, to Home, once more with Reduce Motion |
| `WatchTests` | plays an episode from Jellyfin or Emby, skips the opening, changes subtitles, sound and speed, and goes on to the next one; puts on every look of the player with the device turned; leaves the app and comes back; gets a call and loses its headphones; loses the server in the middle of an episode and goes on with "Try again" |
| `SubtitleTests` | plays an episode with the device turned, in two looks of the player, and sees in the picture of the screen that the subtitles end above the bar, the large title, "Skip intro", "Up next" and "Unlock the controls", and sink again when they go |
| `FloatTests` | leaves the app on an iPad while a film plays, presses every sign of Apple's small window, comes back, closes it, opens it over Akaru, and lets the last episode end in it |
| `PlexTests` | signs in to Plex on its page inside of Akaru and plays an episode |
| `SaveTests` | saves an episode, plays it with the server gone, and once more after the app's folder has moved |
| `ListenTests` | lets the device read a book from a tapped line, and then a voice that is fetched first |
| `TrackTests` | connects AniList on its page and with a token, edits a list entry, and watching reaches AniList, Trakt, Simkl and MDBList |
| `ReadTests` | installs an extension, goes through the parts of a web novel from it and reads it, saves a chapter of a manga and reads it with the source gone |
| `StreamTests` | connects Real-Debrid and plays an episode from a stream site, a torrent and the debrid service |
| `HearTests` | plays an album with its words and its queue, and a channel of Live TV |
| `BrowseTests` | turns the seasons of a series from Jellyfin and from Plex, looks at the popular films and series of the schedule, follows it to a title, opens a title of Discover, and opens a pasted web link in Safari |
| `FindTests` | finds a film with the filters of the search, and hides spoilers |
| `AskTests` | asks Seerr for a season |
| `PairTests` | pairs with a computer over Akaru Link and plays from its library; joins its watch party, answers in the chat, stands where the computer is, and pauses and goes on with it |
| `GuardTests` | locks a profile with a PIN and opens it again |
| `RemindTests` | takes the offer of the schedule to tell about new episodes, allows it and refuses it when iOS asks, taps the notification of an episode, and goes from Akaru to Apple's settings, which have no page for notifications in a Simulator |
| `LinkTests` | opens `akaru://` links over a title and with Akaru closed, plays a title from its link, meets a profile with a PIN, and gets an invite filled in that asks before it pairs |
| `VisitTests` | opens every place with all services there, pulls a page down to refresh it, and goes back from a title, a library and a manga with the Back sign of an iPad on its side |
| `OwnTests` | names a film in Akaru’s folder and plays it, reads a manga of one's own, and finds both again after the app's folder has moved; starts with a locked profile and finds the folder in a second one |

They inherit `StageTest`, which tells the services to begin again and gives each test an empty home
of its own. That home lies behind a link, as the one of a real iPhone does. `begin()` goes through
the first start, `begin(withServer:)` with a media server. `heard("jellyfin")` lists what a service
was asked, `checkUnderstood(by:)` fails when it did not understand something, and
`tellStage("close/jellyfin")` closes it. `moveHome()` moves the app's folder as an update does.
`announce("call")`, `"hang-up"` and `"unplug"` let `OnlyThisMac` tell the app about a call and about
headphones that were pulled out, and `state()` reads what the lock screen shows, whether the screen
stays on, how many files the app may open, and which notifications wait. `OnlyThisMac` takes the
sound away from every notification, and `announce("hurry")` lets the next one come in ten seconds.
`start(opening:)` starts Akaru with a link.

iOS asks only once after an installation whether Akaru may send notifications. `AKARU_FRESH=1` takes
Akaru off the Simulator before the tests, together with the pictures it has kept. Without it
`RemindTests` goes on with the answer of the last time and skips the refusal.

AniList sends its answer to port 43230 of the Mac, which all Simulators share. Run
`TrackTests/testAniListIsConnectedInItsSheet` on one Simulator at a time, and give each a port of its
own for the services with `AKARU_STAGE_PORT`.

## 8.8 A finger in the Android emulator

```sh
export ANDROID_HOME=FOLDER AKARU_EMULATOR=NAME AKARU_APK=akaru.apk
scripts/mobile/test-android.sh places_test
AKARU_STAGE_PROGRAM=target/debug/akaru-stage scripts/mobile/test-android.sh flows_test.WatchTest
```

`AKARU_APK` is an app built with `AKARU_FEATURES=stand-in` for the processor of the emulator
(`x86_64-linux-android` on most computers, `aarch64-linux-android` on a Mac), and `AKARU_EMULATOR` a
virtual device made with `avdmanager`. The script starts that device without a window and without
sound, installs the app and a small helper, runs all tests or the named ones, and shuts the device
down. It removes an Akaru that is already on the virtual device, with its data.

The device never reaches the internet. On Linux it lives in a network of its own that has no way out
(`unshare`). A Mac has no such networks, so there `sandbox-exec` forbids the emulator, `adb` and the
services every connection beyond the Mac and every question for a name.

`background_test` leaves a lock screen behind. When there is one, the script turns it off and starts the
device a second time. Dismissing it instead works only sometimes: while Android is still starting, the
lock screen can get stuck half open, with every app hidden behind the wallpaper until the next start.

The script also clears the data of Google's keyboard and speech engine, so that both unpack their files
again. These can be damaged on a virtual device, most likely when it is shut down while they are being
written: the engine then refuses every sentence, and the keyboard loses its dictionary, offers no words
and corrects none.

The app for a real phone, built with `AKARU_TARGET=aarch64-linux-android`, can be tried there too,
installed by hand with `adb install`: the image of Android 16 for this emulator translates it, more
slowly than a phone runs it. It takes no arguments, so a finger goes through the first start and
signs in to the made-up Jellyfin by its address. It draws with the graphics the emulator has by
itself. With ANGLE switched on for it, the app ends after some seconds.

There Akaru Link may stay at "Akaru Link is starting…" for good, most of all when it is switched on
after a film. iroh starts `/system/bin/ip` to find the way out, and the split-off process can wait
forever for a lock of the translator (`libndk_translation.so`) before that program begins. A phone
runs the app without a translator. The app for the emulator, started without arguments, begins Akaru
Link just as the app for a phone does, with the public relays, and shows whether it works.

| Variable | What it does |
|---|---|
| `AKARU_STAGE_PROGRAM=FILE` | the program of the made-up services of 8.6, which all tests need but `places_test`, `typing_test`, `pages_test.TitleTest` and `pages_test.PageTest`; without it those are skipped |
| `AKARU_PROPS=FOLDER`, `AKARU_VOICES=FOLDER`, `AKARU_STAGE_PORT=4710` | as in 8.6; without the films in the first, `small_window_test.FilmTest` is skipped |
| `AKARU_EMULATOR_PORT=5610` | another port than 5600, for a second device at the same time |
| `AKARU_GPU=host` | draws with the graphics chip of the computer; the default needs none |
| `AKARU_PICTURES=FOLDER` | where the pictures go, instead of `target/android-tests/pictures` |

The helper in `scripts/mobile/android/finger` is an instrumentation of its own. It reads the elements
Akaru tells screen readers about, moves up to two fingers, and turns the device. The tests are Python
and use nothing but its standard library: `FingerTest` in `finger_test.py` finds things by their
names and waits until they stand still, as its namesake in 8.7 does, and `StageTest` in
`stage_test.py` starts with an empty Akaru and the services. Android keeps the elements an app told
it, and on a busy computer it may keep old ones, so the helper makes it forget them before each look.

They run on every Android from 9 on. A test leaves itself out where the system lacks what it is about:
Android 9 has no swipe from the edge, no question about notifications and no folding screens, and it
doesn't say what its motor did. From Android 12 on the system opens the small window itself.

| Tests | What the finger does |
|---|---|
| `places_test` | opens every place, every section of Settings and every style, writes with the keys of the keyboard on the screen, goes back with the key and with a swipe from the edge, turns the device, leaves and returns, also after Android ended Akaru, and looks at Home and the keyboard with a light and a dark system |
| `pages_test.TitleTest` | looks at the episodes and details of a title, keeps it in My lists, marks it as watched, and holds a card until its menu shows |
| `pages_test.PageTest` | searches a library, opens every tab of Downloads, every panel of Home and the notifications, and chooses a light theme |
| `pages_test.SearchTest` | finds a film with a filter of the search, and opens a pasted web link in the browser |
| `pages_test.VisitTest` | opens every place with a server, AniList and three extensions connected, looks at the schedule and Discover and opens a title from there, and pulls Home down to refresh it |
| `pages_test.EpisodesTest` | pauses until the pause screen shows, and goes on to another episode from the list in the player |
| `typing_test` | writes twenty words with the keys of the keyboard and a pause inside each, deletes a letter in the middle of a word, takes a suggestion of the keyboard, clears Search while a word is being written, and writes a password and a number |
| `flows_test.BeginTest` | goes through the first start with Jellyfin, ends the app and finds the profile again; goes through it once more on a device without animations |
| `flows_test.GuardTest` | locks a profile with a PIN, is refused with a wrong one and opens it with the right one, also after Akaru was ended |
| `flows_test.WatchTest` | plays an episode from Jellyfin and sees that its picture moves, pauses, seeks, turns the device, leaves and returns; switches subtitles and sound and looks whether Jellyfin hears of both; signs in to Emby, plays an episode from there and looks whether Emby hears which one it was |
| `flows_test.SpoilerTest` | switches "Hide spoilers" on, finds neither names nor pictures of the episodes on the page of a series, and reveals a single one |
| `player_test` | jumps with two taps, seeks with a drag, hurries with a held finger, pulls the picture down, fills the screen and locks the controls, and plays with each look of the controls |
| `film_test` | pauses a film, leaves for a moment and for a long time, and finds its picture and place again; turns a paused film and compares the picture; goes on to the next film and to another one; loses the server, which refuses the film or gives no answer at all, and goes on with "Try again" |
| `flows_test.HearTest` | plays an album with its words and its queue, and a channel of Live TV |
| `flows_test.SaveTest` | saves an episode and plays it with the server gone |
| `flows_test.ReadTest` | connects AniList with a token, installs an extension and reads a chapter of a manga; saves a chapter, watches its ring and reads it with the source gone |
| `flows_test.ListenTest` | puts a book into Akaru's folder and lets the device read it from a tapped line, and then a voice that is fetched first |
| `small_window_test.FilmTest` | leaves a film with Home, the app switcher, another app and the button, upright and on its side; presses the buttons of the small window and its cross, darkens the screen, takes a call, turns the device and unfolds it under the small window, leaves a paused film, lets one end there, and forbids small windows |
| `small_window_test.EpisodeTest` | lets the next episode play in the small window while the server hears of it, and turns the setting off |
| `small_window_test.ChannelTest` | leaves a channel and changes to the next one with a button of the small window |
| `small_window_test.MusicTest` | leaves an album, which opens no small window |
| `services_test.BrowseTest` | turns the seasons of a series from Jellyfin and from Plex, looks at the popular films and series of the schedule, and goes from a followed title there to its related titles and characters |
| `services_test.StreamTest` | installs a stream site and a torrent site, connects a debrid service and plays an episode from each |
| `services_test.PlexTest` | signs in to Plex through the browser, plays an episode and skips its opening |
| `services_test.TrackTest` | changes an entry of AniList in the editor, and lets a watched episode reach AniList, Trakt, Simkl and MDBList |
| `services_test.NovelTest` | installs an extension for web novels, opens the parts of a novel and reads a chapter |
| `services_test.AskTest` | connects Seerr and requests a season |
| `services_test.PairTest` | opens the invite of a computer as a link, writes its code, confirms the device, and plays a film of its library; joins its watch party, answers in the chat, stands where the computer is, and pauses and goes on with it |
| `services_test.OwnTest` | puts a film and a manga into Akaru's folder, names the film, plays it, and finds the manga at its page after a new start |
| `background_test.MusicTest` | plays an album behind the lock screen with the buttons of headphones, through a call and with headphones pulled out; leaves a video while the small window is forbidden, and swipes Akaru away |
| `background_test.ReadAloudTest` | lets a book and the next chapter of a novel be read behind the lock screen |
| `background_test.DownloadTest` | leaves downloads to a sleeping phone, without permission for notifications, pauses them there, and ends Akaru in between |
| `background_test.WifiTest` | takes the Wi-Fi away for a minute and a half from a locked phone and gives it back: to a resting Akaru, to one that was ended, and after "Stop"; leaves a download that never began, and one in flight mode; refuses a download for a hundred seconds and looks that the phone may sleep until then |
| `background_test.RestTest` | leaves Akaru and measures that it does nearly nothing; leaves it twelve times while it downloads and looks that it never draws for nobody |
| `reminders_test` | turns on the notifications about new episodes, answers Android with yes and with no, and lets the clock pass the time of an episode while Akaru is away, closed, or the device was restarted; opens the title from the notification, and moves the reminder with a changed schedule |
| `links_test` | opens `akaru://` links while Akaru runs and while it is closed, turns the device and comes back from the list of apps without a second opening, and looks whether an invite, as a link or as the text of a computer's QR code, is only filled in |
| `motor_test` | holds a card, pulls a page, turns a switch and seeks past chapters, and reads in Android's own list what the motor did; a film that plays and a device with touch feedback off leave it still |

None of this replaces a device: sound, speed, heat, the edges around the camera and the keyboard of
a real iPhone, iPad or Android device are untested.
