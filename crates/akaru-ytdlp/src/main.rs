mod formats;

use std::{
    env,
    io::{self, BufRead, Read, Write},
    ops::ControlFlow,
    path::PathBuf,
    process::{self, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use akaru_web_video::{
    Done, Event, MAX_LINE, Progress, Request, Step, WebLink, WebList, WebVideoError as Error,
};
use yt_dlp_rs::{
    DownloadOptions, DownloadPhase, DownloadProgress, Error as PortError, ExtractResult,
    HttpOptions, MergeFiles, PartFiles, YoutubeDl, YoutubeOptions,
};

use self::formats::Support;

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

            let info = result
                .into_entries()
                .into_iter()
                .find(|info| info.id == choice.id)
                .ok_or(Error::Removed)?;
            let video = support.video(&info, url)?;
            let quality = video.quality(&choice)?;

            if video.live {
                return Err(Error::LiveOnly);
            }

            let selector = match &choice.audio {
                Some(audio) => Some(format!("{}+{audio}", choice.format)),
                None if choice.format.is_empty() => None,
                None => Some(choice.format),
            };
            let mut selected = ExtractResult::Video(info);

            client
                .select_result(&mut selected, selector.as_deref())
                .map_err(classify)?;

            let ExtractResult::Video(info) = selected else {
                return Err(Error::QualityMissing);
            };
            let mut options = DownloadOptions::default();

            options.part_files = PartFiles::Part { resume: true };
            options.merge_files = MergeFiles::Upstream { keep: false };
            options.retries = 1;
            options.fragment_retries = 1;

            let mut meter = Meter::new(quality.bytes);

            let bytes = client
                .download_with_progress(&info, &file, options, |progress| {
                    meter.update(progress);
                    ControlFlow::Continue(())
                })
                .map_err(classify)?;
            let mut saved = Vec::new();

            for (language, sub) in formats::subtitles(&info) {
                if !subtitles.iter().any(|s| s == language) {
                    continue;
                }

                let path = file.with_extension(format!("{language}.{}", sub.ext));

                if client
                    .download_subtitle_with_options(&info, sub, &path, options)
                    .is_ok()
                {
                    saved.push(path);
                }
            }

            Ok(Event::Done(Done {
                file,
                bytes,
                subtitles: saved,
            }))
        }
    }
}

fn lookup(support: &Support, result: ExtractResult, url: WebLink) -> Result<Event, Error> {
    match result {
        ExtractResult::Video(info) => support.video(&info, url).map(Event::Video),
        ExtractResult::Playlist(list) => {
            let count = list.entries.len();
            let mut entries = Vec::new();
            let mut size = 0;

            for info in list.entries.iter().take(100) {
                let link = WebLink::parse(info.webpage_url.as_str()).unwrap_or_else(|| url.clone());
                let Ok(video) = support.video(info, link) else {
                    continue;
                };

                size += serde_json::to_vec(&video)
                    .map_err(|_| Error::InvalidReply)?
                    .len();
                if size > MAX_LINE as usize - 16384 {
                    break;
                }
                entries.push(video);
            }
            if entries.is_empty() {
                return Err(Error::Unsupported);
            }
            Ok(Event::List(WebList {
                title: list.title,
                site: list.extractor_key,
                entries,
                count,
            }))
        }
    }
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

    #[test]
    fn playlists_keep_the_full_count_and_only_return_playable_entries() {
        let support = Support {
            javascript: true,
            ffmpeg: true,
        };
        let link = WebLink::parse("https://example.org/list").unwrap();
        let clip: serde_json::Value = serde_json::from_str(include_str!("qualities.json")).unwrap();
        let mut missing = clip.clone();

        missing["formats"] = serde_json::json!([]);
        missing["ext"] = serde_json::json!("html");

        let list = serde_json::from_value(serde_json::json!({
            "_type": "playlist",
            "id": "list",
            "title": "Short films",
            "webpage_url": link,
            "extractor": "generic",
            "extractor_key": "Generic",
            "entries": [clip, missing]
        }))
        .unwrap();
        let Event::List(list) = lookup(&support, list, link).unwrap() else {
            panic!()
        };

        assert_eq!(list.title, "Short films");
        assert_eq!(list.site, "Generic");
        assert_eq!(list.count, 2);
        assert_eq!(list.entries.len(), 1);
        assert_eq!(list.entries[0].link.as_str(), "https://example.org/watch");
        assert_eq!(list.entries[0].qualities[0].choice.id, "clip");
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
