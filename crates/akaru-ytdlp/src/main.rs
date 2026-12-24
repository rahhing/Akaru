mod formats;

use std::{
    env,
    fs::File,
    io::{self, BufRead, Read, Write},
    ops::ControlFlow,
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use akaru_web_video::{
    Done, Event, MAX_LINE, Progress, Request, Step, WebLink, WebList, WebVideoError as Error,
};
use yt_dlp_rs::{
    DownloadOptions, DownloadPhase, DownloadProgress, Error as PortError, ExtractResult,
    HttpOptions, MergeFiles, PartFiles, PlaylistInfo, VideoInfo, YoutubeDl, YoutubeOptions,
};

use self::formats::Support;

const LISTED: usize = 100;
const FAREWELL: Duration = Duration::from_secs(2);

static WRITING: AtomicBool = AtomicBool::new(false);
static ABANDONED: AtomicBool = AtomicBool::new(false);

fn main() {
    let mut line = Vec::new();

    if io::stdin()
        .lock()
        .take(MAX_LINE + 1)
        .read_until(b'\n', &mut line)
        .is_err()
        || !line.ends_with(b"\n")
        || line.len() as u64 > MAX_LINE
    {
        emit(Event::Failed {
            reason: Error::InvalidReply,
        });
        return;
    }
    thread::spawn(|| {
        let _ = io::stdin().read(&mut [0]);

        ABANDONED.store(true, Ordering::SeqCst);
        if WRITING.load(Ordering::SeqCst) {
            thread::sleep(FAREWELL);
        }
        process::exit(0);
    });

    let event = serde_json::from_slice(&line)
        .map_err(|_| Error::InvalidReply)
        .and_then(handle)
        .unwrap_or_else(|reason| Event::Failed { reason });

    emit(event);
}

fn emit(event: Event) {
    let Ok(mut line) = serde_json::to_vec(&event) else {
        process::exit(1)
    };

    if line.len() as u64 >= MAX_LINE {
        emit(Event::Failed {
            reason: Error::TooLarge,
        });
        return;
    }
    line.push(b'\n');
    if io::stdout().lock().write_all(&line).is_err() {
        process::exit(0);
    }
}

fn executable(name: &str) -> Option<PathBuf> {
    let filename = format!("{name}{}", env::consts::EXE_SUFFIX);

    env::split_paths(&env::var_os("PATH")?)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(&filename))
        .find(|path| path.is_file())
}

fn runtime() -> Option<PathBuf> {
    [("deno", (2, 3)), ("node", (22, 0))]
        .into_iter()
        .find_map(|(name, minimum)| {
            let program = executable(name)?;
            let result = Command::new(&program)
                .env_clear()
                .arg("--version")
                .stdin(Stdio::null())
                .output()
                .ok()?;
            let text = std::str::from_utf8(&result.stdout).ok()?;
            let mut parts = text
                .trim_start_matches("deno ")
                .trim_start_matches('v')
                .split('.');

            let version: (u32, u32) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);

            (result.status.success() && version >= minimum).then_some(program)
        })
}

fn handle(request: Request) -> Result<Event, Error> {
    let url = match &request {
        Request::LookUp { url } | Request::Download { url, .. } => url,
    };
    let mut youtube = YoutubeOptions::default();
    let mut http = HttpOptions::default();
    let ffmpeg = executable("ffmpeg");

    youtube.js_runtime = runtime();
    youtube.no_playlist = true;
    youtube.subtitles_wanted = true;
    http.user_agent = Some(concat!("Akaru/", env!("CARGO_PKG_VERSION")).into());

    let support = Support {
        javascript: youtube.js_runtime.is_some(),
        ffmpeg: ffmpeg.is_some(),
    };
    let mut client = YoutubeDl::with_options(youtube, http).map_err(classify)?;

    if let Some(ffmpeg) = ffmpeg {
        client = client.with_ffmpeg(ffmpeg);
    }

    let result = client
        .extract_result_unselected(url.as_str())
        .map_err(classify)?;

    match request {
        Request::LookUp { url } => lookup(&support, result, url),
        Request::Download {
            url,
            choice,
            file,
            subtitles,
        } => {
            if choice.audio.is_some() && !support.ffmpeg {
                return Err(Error::NoFfmpeg);
            }

            let mut info = result
                .into_entries()
                .into_iter()
                .find(|info| info.id == choice.id)
                .ok_or(Error::Removed)?;

            let video = support.video(&info, url)?;
            let quality = video.quality(&choice)?;

            if video.live {
                return Err(Error::LiveOnly);
            }

            formats::mark_streams(&mut info);

            let mut picked = ExtractResult::Video(info);

            client
                .select_result(&mut picked, formats::selector(&choice).as_deref())
                .map_err(classify)?;

            let ExtractResult::Video(info) = picked else {
                return Err(Error::QualityMissing);
            };

            if !formats::selected(&info, &choice) {
                return Err(Error::QualityMissing);
            }

            let _turn = turn(&file)?;
            let mut options = DownloadOptions::default();

            options.part_files = PartFiles::Part { resume: true };
            options.merge_files = MergeFiles::Upstream { keep: false };
            options.retries = 1;
            options.fragment_retries = 1;

            WRITING.store(true, Ordering::SeqCst);

            let mut saved = Vec::new();

            for (language, sub) in formats::subtitles(&info) {
                if !subtitles.iter().any(|s| s == language) {
                    continue;
                }

                let path = file.with_extension(format!("{language}.{}", sub.ext));

                if path.is_file()
                    || client
                        .download_subtitle_with_progress(&info, sub, &path, options, |_| wanted())
                        .is_ok()
                {
                    saved.push(path);
                }
            }

            let mut meter = Meter::new(quality.bytes);

            let bytes = client
                .download_with_progress(&info, &file, options, |progress| {
                    meter.update(progress);
                    wanted()
                })
                .map_err(classify)?;

            Ok(Event::Done(Done {
                file,
                bytes,
                subtitles: saved,
            }))
        }
    }
}

fn wanted() -> ControlFlow<()> {
    if ABANDONED.load(Ordering::SeqCst) {
        ControlFlow::Break(())
    } else {
        ControlFlow::Continue(())
    }
}

fn turn(file: &Path) -> Result<File, Error> {
    let turn = File::create(file.with_extension("lock")).map_err(|_| Error::Disk)?;

    let _ = turn.lock();

    Ok(turn)
}

fn lookup(support: &Support, result: ExtractResult, url: WebLink) -> Result<Event, Error> {
    match result {
        ExtractResult::Video(info) => support.video(&info, url).map(Event::Video),
        ExtractResult::Playlist(list) => {
            let found = entries(&list);
            let count = found.len();
            let mut videos = Vec::new();
            let mut refused = Error::NoVideos;
            let mut size = 0;

            for info in found {
                if videos.len() == LISTED {
                    break;
                }

                let video = match support.entry(info, &url) {
                    Ok(video) => video,
                    Err(error) => {
                        refused = error;
                        continue;
                    }
                };

                size += serde_json::to_vec(&video)
                    .map_err(|_| Error::InvalidReply)?
                    .len();
                if size > MAX_LINE as usize - 16384 {
                    break;
                }
                videos.push(video);
            }
            if videos.is_empty() {
                return Err(refused);
            }
            Ok(Event::List(WebList {
                title: list.title,
                site: list.extractor_key,
                entries: videos,
                count,
            }))
        }
    }
}

fn entries(list: &PlaylistInfo) -> Vec<&VideoInfo> {
    list.entries
        .iter()
        .chain(list.nested.iter().flat_map(entries))
        .collect()
}

struct Meter {
    total: Option<u64>,
    stream: Option<u8>,
    base: u64,
    current: u64,
    previous: u64,
    last: Instant,
    joining: bool,
}

impl Meter {
    fn new(total: Option<u64>) -> Self {
        Self {
            total,
            stream: None,
            base: 0,
            current: 0,
            previous: 0,
            last: Instant::now(),
            joining: false,
        }
    }

    fn update(&mut self, p: DownloadProgress) {
        let joining = p.phase == DownloadPhase::Merging;
        let elapsed = self.last.elapsed();

        if self.joining || !matches!(p.phase, DownloadPhase::Downloading | DownloadPhase::Merging) {
            return;
        }
        if p.stream_index > self.stream {
            self.base = self.base.saturating_add(self.current);
            self.stream = p.stream_index;
        }
        self.current = p.downloaded_bytes;
        if !joining && elapsed < Duration::from_millis(200) {
            return;
        }

        let bytes = if joining {
            p.downloaded_bytes
        } else {
            self.base.saturating_add(self.current)
        };
        let total = if joining {
            Some(bytes)
        } else if p.stream_count.is_some() {
            self.total
        } else {
            p.total_bytes.or(self.total)
        };
        let speed = if joining || self.previous == 0 {
            0
        } else {
            (bytes.saturating_sub(self.previous) as f64 / elapsed.as_secs_f64()) as u64
        };

        self.previous = bytes;
        self.last = Instant::now();
        self.joining = joining;
        emit(Event::Progress(Progress {
            bytes,
            total,
            speed,
            step: if joining {
                Step::Joining
            } else {
                Step::Downloading
            },
        }));
    }
}

fn status(code: u16) -> Error {
    match code {
        401 => Error::SignIn,
        403 | 429 => Error::Refused,
        404 | 410 => Error::Removed,
        451 => Error::Country,
        408 | 504 => Error::TimedOut,
        _ => Error::NoAnswer,
    }
}

fn classify(error: PortError) -> Error {
    use yt_dlp_rs::Error::*;

    match error {
        RetriesExhausted { source, .. }
        | FragmentUnavailable { source, .. }
        | Webpage { source, .. }
        | ExtractorRequest { source, .. } => classify(*source),
        HttpStatus { status: code, .. } => status(code),
        Http(e) | HttpRetryAfter { source: e, .. } => {
            if e.is_timeout() {
                Error::TimedOut
            } else {
                e.status().map_or(Error::NoAnswer, status)
            }
        }
        ExtractionRead(_) | MediaTransport(_) | IncompleteDownload { .. } => Error::NoAnswer,
        DownloadCancelled | DownloadStopped { .. } | ExtractionCancelled => Error::Cancelled,
        FormatSelection(_) => Error::QualityMissing,
        Postprocess(_) => Error::Merge,
        Io(e) if e.kind() == io::ErrorKind::StorageFull => Error::DiskFull,
        Io(_) | OutputExists(_) => Error::Disk,
        HtmlTooLarge(_) => Error::TooLarge,
        _ => {
            let message = error.to_string().to_ascii_lowercase();
            let contains = |keywords: &[&str]| keywords.iter().any(|word| message.contains(word));

            if contains(&["country", "geo-restricted", "geographic", "your region"]) {
                Error::Country
            } else if contains(&["private", "removed", "deleted", "no longer available"]) {
                Error::Removed
            } else if contains(&[
                "sign in",
                "sign-in",
                "log in",
                "login",
                "cookies",
                "members only",
                "password",
            ]) {
                Error::SignIn
            } else if contains(&["403", "forbidden", "impersonat", "blocked", "captcha"]) {
                Error::Refused
            } else if contains(&["no space left", "disk full"]) {
                Error::DiskFull
            } else if contains(&[
                "permission denied",
                "unable to open",
                "unable to create directory",
            ]) {
                Error::Disk
            } else {
                Error::Unsupported
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn support() -> Support {
        Support {
            javascript: true,
            ffmpeg: true,
        }
    }

    fn list(entries: &serde_json::Value) -> PlaylistInfo {
        serde_json::from_value(serde_json::json!({
            "id": "list",
            "title": "Short films",
            "webpage_url": "https://example.org/list",
            "extractor": "generic",
            "extractor_key": "Generic",
            "entries": entries
        }))
        .unwrap()
    }

    fn clip() -> serde_json::Value {
        serde_json::from_str(include_str!("qualities.json")).unwrap()
    }

    fn listed(id: &str, link: &str, site: &str) -> serde_json::Value {
        let mut entry = clip();

        entry["id"] = id.into();
        entry["title"] = format!("Film {id}").into();
        entry["ext"] = "".into();
        entry["url"] = link.into();
        entry["webpage_url"] = link.into();
        entry["formats"] = serde_json::json!([]);
        entry["__yt_dlp_rs_url_transparent"] = serde_json::json!({ "url": link, "ie_key": site });
        entry
    }

    fn found(list: PlaylistInfo) -> Result<WebList, Error> {
        let link = WebLink::parse("https://example.org/list").unwrap();

        match lookup(&support(), ExtractResult::Playlist(list), link)? {
            Event::List(list) => Ok(list),
            _ => panic!("a list was expected"),
        }
    }

    #[test]
    fn playlists_keep_the_full_count_and_only_return_playable_entries() {
        let mut missing = clip();

        missing["formats"] = serde_json::json!([]);
        missing["ext"] = "html".into();

        let list = found(list(&serde_json::json!([clip(), missing]))).unwrap();

        assert_eq!(list.title, "Short films");
        assert_eq!(list.site, "Generic");
        assert_eq!(list.count, 2);
        assert_eq!(list.entries.len(), 1);
        assert_eq!(list.entries[0].link.as_str(), "https://example.org/watch");
        assert_eq!(list.entries[0].qualities[0].choice.id, "clip");
    }

    #[test]
    fn a_list_that_only_names_its_videos_keeps_the_link_of_each() {
        let watch = "https://www.youtube.com/watch?v=orbit";
        let more = "https://www.youtube.com/playlist?list=more";

        let mut channel = list(&serde_json::json!([]));

        channel.nested = vec![
            list(&serde_json::json!([listed("orbit", watch, "Youtube")])),
            list(&serde_json::json!([
                listed("more", more, "YoutubeTab"),
                listed("list", "https://example.org/list", "Example"),
            ])),
        ];

        let list = found(channel).unwrap();
        let video = &list.entries[0];

        assert_eq!(list.count, 3);
        assert_eq!(list.entries.len(), 1);
        assert!(video.only_listed());
        assert_eq!(video.link.as_str(), watch);
        assert_eq!(
            (video.site.as_str(), video.id.as_str()),
            ("Youtube", "orbit")
        );
        assert_eq!(
            video.picture.as_ref().map(WebLink::as_str),
            Some("https://i.ytimg.com/vi/orbit/mqdefault.jpg")
        );
    }

    #[test]
    fn entries_that_cannot_play_take_no_place_in_a_long_list() {
        let site = "https://example.org";

        let entries: Vec<_> = (0..LISTED + 30)
            .map(|n| match n % 2 {
                0 if n < 40 => listed(
                    &format!("list{n}"),
                    &format!("{site}/l/{n}"),
                    "SamplePlaylist",
                ),
                _ => listed(&format!("film{n}"), &format!("{site}/v/{n}"), "Sample"),
            })
            .collect();
        let list = found(list(&entries.into())).unwrap();

        assert_eq!(list.count, LISTED + 30);
        assert_eq!(list.entries.len(), LISTED);
        assert_eq!(list.entries[0].id, "film1");
        assert_eq!(list.entries[LISTED - 1].id, "film119");
    }

    #[test]
    fn a_list_without_a_video_says_so() {
        let more = listed(
            "more",
            "https://www.youtube.com/playlist?list=more",
            "YoutubeTab",
        );

        assert_eq!(found(list(&serde_json::json!([]))), Err(Error::NoVideos));
        assert_eq!(
            found(list(&serde_json::json!([more]))),
            Err(Error::NoVideos)
        );
    }

    #[test]
    fn reports_short_errors_without_site_messages() {
        let cases = [
            (PortError::UnsupportedUrl("x".into()), Error::Unsupported),
            (
                PortError::Reported("Sign in required".into()),
                Error::SignIn,
            ),
            (
                PortError::Raised("Not in your country".into()),
                Error::Country,
            ),
            (PortError::Raised("Private video".into()), Error::Removed),
            (PortError::MediaTransport("x".into()), Error::NoAnswer),
            (PortError::Impersonate("403".into()), Error::Refused),
            (
                PortError::Io(io::ErrorKind::StorageFull.into()),
                Error::DiskFull,
            ),
            (
                PortError::Io(io::ErrorKind::PermissionDenied.into()),
                Error::Disk,
            ),
            (PortError::DownloadCancelled, Error::Cancelled),
            (PortError::Postprocess("x".into()), Error::Merge),
            (
                PortError::FormatSelection("x".into()),
                Error::QualityMissing,
            ),
        ];

        for (error, expected) in cases {
            assert_eq!(classify(error), expected);
        }

        assert_eq!(status(408), Error::TimedOut);
        assert_eq!(status(404), Error::Removed);
        assert_eq!(status(401), Error::SignIn);
        assert_eq!(status(403), Error::Refused);
    }
}
