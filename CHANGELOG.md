# Changelog

## Unreleased

- Added a version of the whole interface for phones and tablets, made for a finger. Seven of
  the nine styles have their own Home and bar on a phone, Full picture is the one it starts with,
  and a tablet on its side keeps all nine. Pages, readers and the player follow the finger, a held
  title opens its menu, and nothing hides under the keyboard. It runs in the simulators of an
  iPhone and an iPad, in the emulator of Android phones and tablets, in tests that use every
  large part of it with a simulated finger against made-up services, and in a window on the
  desktop with `--touch`. It has been tried on one iPhone so far, and on no Android phone.
- Removed the older iPhone app that was written in SwiftUI. The version for phones and tablets
  takes its place.
- Gave the phone a new Home: one picture up to the edges, rows below it, and a bar with Home,
  Discover, Schedule, Libraries and the search. Everything else is behind the picture of the
  profile, also Akaru Link, which pauses and plays a film on a computer.
- Let the large pictures of Home follow the finger, sideways and up and down.
- Filled the page below an upright film with its story, the next episodes, its scenes and what goes
  with it, and put the buttons of the player on the film.
- Drew the buttons of the player in the Liquid Glass of iOS 26 and later.
- Added Akaru for Android 9 and later. The graphics chip shows the films, sound and downloads
  go on when Akaru is left, with their buttons on the lock screen, and the Files app shows
  Akaru's own folder.
- Went one step back with the Back key or gesture of Android, which leaves Akaru only from Home,
  and came back to Akaru by itself after a sign-in in the browser.
- Showed films on iPhone and iPad through the video layer of the system, which takes about a
  third less work of the processor than before.
- Let a film go on in the small window of the system when Akaru is left, on Android, iPhone and
  iPad, with buttons to pause and to jump back and forth. The player has a button for it too, and
  Settings has a switch.
- Let a phone load films in bursts and rest its radio in between, so it is awake for 90 to 115
  of 300 seconds instead of all the time.
- Let Akaru rest when a phone leaves it: connections close, a film that was paused lets go of
  its stream after a minute, and everything is back on return.
- Kept downloads on a phone for Wi-Fi. Akaru asks once before it uses mobile data, and Settings
  has a switch for it. On mobile data it plays a smaller version of a film when the server has
  one.
- Let a download on a phone wait out a tunnel, a lift or flight mode, and go on as soon as there
  is a network again.
- Let downloads on Android go on by themselves when the Wi-Fi is back, also after a longer time and
  without opening Akaru.
- Stopped decorative motion and blur, and loaded less ahead, while a phone saves power.
- Told on a phone when an episode of a followed title is out, also while Akaru is closed, for
  those who turn on "New episodes" in Settings.
- Let Read Aloud speak with the voices of the phone, which are ready at once and easy on the
  battery.
- Added Akaru Host: a computer reads novels aloud for the devices paired with it, with the voices
  installed there, while Akaru is open on it. It is off until it is turned on in Settings under
  Akaru Link. When the computer can't be reached, the device reads on with its own voice. This was
  tested between two copies of Akaru on one computer, not yet with a real phone.
- Moved the pop-ups and small menus of a phone to the thumb, where a pull downwards closes them.
- Began the libraries and albums of a phone with their titles, and kept the choices of a search in
  one row.
- Made small buttons, tabs and the rows of menus easier to hit with a finger.
- Ended offline mode with one tap on "Go online" on a phone or tablet, on the page that asks for it.
- Let a phone open `akaru://` links, and the QR code of Akaru Link when its camera reads it.
- Put a notification that pops up away with a flick.
- Took a page back to its top with a tap at the clock of an iPhone.
- Added a lock against stray touches to the player on a phone, a drag on the left for the
  brightness, and finer seeking through a long film.
- Let a held episode be marked as watched or unwatched on Plex, Jellyfin and Emby.
- Kept the keyboard of Android from correcting addresses, names, codes and searches, and opened it
  with digits where only a number fits.
- Answered a held card, a turned switch and a passed chapter with a light tap of the phone.
- Sent the pictures and the text of a list to the graphics chip once instead of at every step
  while it scrolls, on every system.
- Fixed Akaru Link stopping the app when its window opened while Link was running, and when an
  invite was made or used.
- Fixed offline mode refusing to play a saved episode of a show matched to TMDB.
- Kept the place in a book when the window gets wider or narrower. It used to jump some
  paragraphs ahead and remember that place.
- Kept the end of a long search in sight while it is typed. It used to run out of its field.
- Wrapped a long message in the readers, which a narrow window cut off at both ends.
- Kept a sign-in with Plex or Quick Connect waiting when the server misses a question or two.
- Stopped an empty Home from offering to connect AniList when it is already connected.
- Fixed the play button of Home naming another title than the one on show.
- Told screen readers whether a switch, a box or a choice is on.
- Let a screen reader reach the buttons inside of rows, tiles and chips, such as the ones to
  save a chapter or to add a track to the queue.
- Showed the first letter of the name in the setup while it is typed.
- Fixed films that stood still right after they opened when the server needed a moment to
  send them. The audio and the subtitles are now chosen before a film starts, not after.
- Showed the next episode of a show in Continue watching when the show was watched in the
  last two weeks. It used to stay in Next up until the episode was started.
- Brought Continue watching up to date after every film: Home used to load before the
  server knew the new position. An open Home and the covers in Spotlight now keep up too.
- Fixed "this title is no longer available" for shows that are on the server. A search, or an
  update of Home, could make Akaru forget which show on the server a result belongs to.
- Fixed missing covers in the search for shows that had never been opened.
- Kept the place in an episode that is closed right after it opens. For a moment the
  player used to stand at 0:00 and could tell the server so.
- Stopped marking an episode as watched, and moving on to the next one, when the server
  broke off in the middle of it, gave no answer at all, or was gone when you jumped ahead.
- Let a film go on when it is opened again while it plays, instead of loading it anew.
- Made the player ask again when the server is busy or the connection breaks, from the
  same place. Only when that fails does it say why, and it offers "Try again".
- Brought the sound back together with the picture after a pause. The sound output fell
  asleep after a few seconds and the first moment was lost while it woke up.
- Made the player move smoothly when the episode list opens or closes. The film is no
  longer drawn again for every step, and film and controls move in the same step.
- Fixed picture in picture staying large after full screen or a maximized window.
  The small player keeps the shape of the video and stays above other windows on
  Windows, X11 and KDE Plasma Wayland when the desktop allows it.
- Made the manga reader show two pages side by side when the window is wide enough,
  one page when it is not, and one long strip for webtoons. "Automatic" is the new
  default, and the other modes can still be chosen.
- Read Japanese manga from right to left by default. The direction can be set in the
  reader, in Settings or with the `d` key.
- Showed a page that is already a double picture on its own instead of squeezing it
  beside another one.
- Let a click on the left or right side move through a long strip too, and said so
  when there is no earlier page.
- Brought back the picture above the seek bar for videos from a server, a debrid service
  or an online source. One slow answer used to end the pictures for the rest of the
  video, and some showed another moment.
- Showed those pictures for transcoded videos too, when the server has none of its own,
  and for web videos. The place under the pointer now comes first, and the pictures of a
  whole episode take far less data.
- Kept the audio and subtitles somebody picks for a title and used them the next
  time, for a show across its episodes. The settings menu of the player leads
  back to the defaults.
- Added "Audio and subtitles" to the Playback settings: the audio language and the
  subtitle language, both English at first, when subtitles show, and their size.
- Closed the volume slider of the player as soon as a menu or the episode list
  opens, so they no longer lie over each other.
- Made the key for the next audio track skip "no sound".
- Added web links to Spotlight. Paste one to play the video in Akaru or to save it to
  Downloads, in the quality you choose or as sound only. A playlist or a channel shows
  its videos, to play or save one of them or all at once.
- Added nine styles for the whole app: Floating (the default), Poster, Cinema,
  Stage, Mosaic, Magazine, Big type, Compact and Today. Each has its own Home
  and its own navigation. A style is one folder of Slint files and one Rust
  file, and a stored style that no longer exists falls back to Floating.
- Added "Match the style" for the place of the navigation. Top, left, right and
  bottom can still be chosen.
- Moved pages, menus, sheets, cards and the player to shared motion. Reduced
  motion removes all of it.
- Faded every colour and icon that used to change at once under the pointer, on a
  press or on a choice.
- Redesigned the title page, Search, Spotlight and Settings, and added an
  advanced search with filters. Settings went from about 20 panels to ten
  sections with live previews and a search.
- Marked every chosen thing in every style the way the top bar does: its words and
  signs glow, and no plate, tile or moving line stands behind them any more.
- Cleared Spotlight: five covers, one line of recent searches, and a bar at its foot
  that says what the keys do now. Every page and setting is found by typing its name
  or `/go` instead of standing in a long list.
- Added a "Media sources" section to Settings. It holds the debrid accounts and
  leads to the Marketplace for torrent trackers, streaming sites, manga, novels
  and catalogs, with that kind already chosen.
- Deleting a profile now also removes its debrid keys, torrent app passwords,
  Seerr sign-in and book catalog passwords from the device.
- Gave the video player three looks, a new pause screen, episode list, track
  menu and seek preview, and volume up to 150 %. The part above 100 % is red.
- Added the characters of an episode, a saved picture of the video and the
  playback details to the player, each with its own key and menu row.
- Redesigned the Schedule page around an agenda and a month, with All anime,
  Following and Popular, and removed the second schedule inside Discover. A
  right-click on a release opens the same menu as a poster.
- Gave every action in the right-click menus its own icon.
- Drew one thin scroll bar for the whole app, which stands still with reduced
  motion.
- Gave every page one shared state for loading, empty, offline and failed, with
  its own button to try again.
- Made a page with nothing on it fit the window exactly, so it no longer scrolls
  a few pixels, and put the message in its middle in every style.
- Hid the keyboard outline again as soon as the mouse is used, and show the
  button that clears the filters of My lists only while something is filtered.
- Gave Music the covers and columns of every other page, so its size follows
  the card size in Settings, and showed the year and length of a manga or novel
  under its cover.
- Placed every cropped picture by what it shows, in every style: a small network finds
  the heads and figures in it, so a card, banner, tile or backdrop keeps heads whole,
  clear of the text and above the shelves. It runs on the device in a few milliseconds.
- Cut the black bars off film stills, so a card never shows a letterbox.
- Drew an upright cover behind a wide area as a soft, blurred picture instead of
  enlarging it until only a chin was left.
- Turned both Novels tabs into Discover pages: an opening, genres, and shelves such as
  Trending, Popular, Top rated, New and "Became an anime". Every heading opens its
  whole list. Web novels get their covers, scores and descriptions from MangaBaka,
  light novels from AniList, and both are found in Search without any provider.
- Gave web novels the wide pictures of their adaptations, and let the opening of both
  Novels tabs begin with novels that have one.
- Kept every cover in place while the lists of a Novels page arrive one after another,
  and fetched the top of the page before the rows below it.
- Loaded the pictures beside the opening of Novels and Manga ahead, so a turn no longer
  shows the cover before the wide picture, and let a title without a wide picture slide
  out instead of vanishing.
- Gave titles without a banner a soft backdrop cut from their cover.
- Stopped Search from offering pages that do not match the words, and a busy day
  in the Schedule from hiding fewer than four releases.
- Gave the only shelf of a Mosaic page a row of its own instead of two covers
  beside the large picture, and let that picture grow until the page fills the
  window.
- Gave manga and novel pages the same opening as a title page, with the same
  sizes, backdrop and places in every style, and a "More" button that opens the
  whole description. Its button no longer stands alone when a description has
  several paragraphs.
- Showed the whole line in the playback details instead of cutting it off.
- Stopped the shade under the navigation of Poster and Big type from greying the
  name and cover of a title.
- Drew plain counts, such as the number of titles in a list, in grey. Only counts
  that ask for something stay red.
- Moved the "Light novels" and "Web novels" switch, the Books button and the
  menu of Home to the top right in Today and Big type, above what they change.
- Stopped the progress and score of a title from printing over each other on
  small covers.
- Ended long manga and novel titles in Big type before the cover beside them.
- Ran the lines of the top bar and between the sections of a page in Magazine to
  both edges of the window. They used to stop short of them.
- Gave the profile button of Mosaic the colour of its profile, like every other
  navigation.
- Fixed subtitles that come as a file of their own, from Plex, Jellyfin, online sources
  or saved videos. They never appeared, because they reached the player before the
  video had opened.
- Fixed the empty episode list of an anime opened from Discover or the Schedule.
  It was always empty for a show in your library with a single season, and
  sometimes for a show that is not in it.
- Moved Backup above the long list of shortcuts in Settings, folded the ten
  "Jump to %" shortcuts away, and show Bar style only for a bar on the left or
  right.
- Made Read Aloud start sooner and speak on the graphics card, catch lines that
  were spoken wrongly and speak them again, and let readers correct how a name
  is pronounced.
- Reworded labels, messages and errors in plain sentences.
- Raised the settings record of a profile to version 12. Older versions of
  Akaru cannot read it, so keep a copy of the profile folder before updating.
- Removed the text top menu, the blur switch of the navigation, the unused
  Collections, Playlists and Folders tabs of Libraries, and volume above 150 %.
- Added a native Arch package for Pacman. Kept a separate AppImage build path
  with a compatibility check for its declared Linux baseline.
- Bounded the desktop artwork cache and image decoding. The app can still
  show valid artwork if the cache cannot save it.
- Reduced detail in HTTP and extension diagnostics to avoid including
  authenticated URLs or request contents. Added limits to extension HTTP work
  and shared storage.
- Split settings navigation, Home layout, and appearance row definitions away
  from the controller. Moved reading and live TV review fixtures into their
  own modules.
- Added contributor guidance and an isolated headless Linux test runner.
- Fixed the Downloads free-space selector so it shows the actual reserve,
  including the default 64 MiB value, without rounding it to zero.
- Keep headings, cards, and controls below the spotlight content on Home and
  Libraries when the window is short.
- Use Plex episode completion for watched badges, preserve server seasons on
  matched title pages, and give watched episodes a gray treatment and a text
  label without disabling playback.
- Replace the full-height playback source drawer with a compact dialog.
- Size the title-page Download button to its label and padding.
- Update seek previews at the hovered timestamp, even while playback is paused,
  instead of reusing far-away frames.
- Keep episode stills in Continue Watching and use series art and metadata in the spotlight.
- Support dragging horizontal poster shelves when a hover card is open.
- Use one full-height hover panel for every poster and caption across the
  client. Clip it at the navigation and shelf edges without resizing it.
  Editable cards keep the separate Edit action in the lower-left footer.
  Do not render the original poster, badges, or caption under the hover card.
  Give the hover panel a small overhang without shifting neighboring tiles.


The [release checklist](docs/akaru-next/release-checklist.md) lists the checks
required before a build is published.
