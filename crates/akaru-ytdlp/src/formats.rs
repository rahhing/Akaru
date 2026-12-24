use std::{collections::BTreeMap, iter, time::Duration};

use akaru_web_video::{
    WebChoice, WebLink, WebQuality, WebSubtitle, WebVideo, WebVideoError as Error,
};
use serde_json::{Map, Value};
use yt_dlp_rs::{StreamKind, SubtitleFormat, VideoFormat, VideoInfo};

const REFERENCE: &str = "__yt_dlp_rs_url_transparent";

pub struct Support {
    pub javascript: bool,
    pub ffmpeg: bool,
}

pub fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn extension(ext: &str) -> bool {
    matches!(
        ext,
        "webm"
            | "mp4"
            | "m4v"
            | "mkv"
            | "mov"
            | "flv"
            | "avi"
            | "ts"
            | "mpg"
            | "m4a"
            | "mp3"
            | "opus"
            | "ogg"
            | "oga"
            | "wav"
            | "flac"
            | "aac"
            | "m4s"
    )
}

pub fn subtitles(info: &VideoInfo) -> impl Iterator<Item = (&str, &SubtitleFormat)> {
    info.subtitles
        .entries
        .iter()
        .filter_map(|(lang, formats)| {
            let lang = lang.as_deref().unwrap_or("und");
            let subtitle = formats
                .iter()
                .filter(|s| {
                    matches!(s.ext.as_str(), "srt" | "vtt" | "ass" | "ssa")
                        && WebLink::parse(s.url.as_str()).is_some()
                })
                .max_by_key(|s| s.ext == "vtt")?;

            (safe_id(lang) && lang.len() <= 24).then_some((lang, subtitle))
        })
        .take(32)
}

fn headers(map: Option<&Map<String, Value>>) -> Vec<(String, String)> {
    map.into_iter()
        .flatten()
        .filter_map(|(name, value)| {
            let value = value.as_str()?;

            (matches!(
                name.to_ascii_lowercase().as_str(),
                "user-agent" | "referer" | "origin" | "accept" | "accept-language"
            ) && !value.chars().any(char::is_control))
            .then(|| (name.clone(), value.to_owned()))
        })
        .collect()
}

fn fps(format: &VideoFormat) -> u32 {
    format.fps.map_or(0, |f| f.as_f64().round() as u32)
}

fn hdr(format: &VideoFormat) -> bool {
    format
        .dynamic_range
        .as_deref()
        .is_some_and(|s| s.starts_with("HDR") || matches!(s, "HLG" | "DV"))
}

fn size(format: &VideoFormat) -> Option<u64> {
    format
        .filesize
        .or_else(|| format.extra.get("filesize_approx")?.as_u64())
        .filter(|s| *s > 0)
}

fn better(new: &VideoFormat, old: &VideoFormat) -> bool {
    let presentation = |f: &VideoFormat| (fps(f) > 30, hdr(f));
    let codec = |f: &VideoFormat| match f.vcodec.as_deref().unwrap_or("").split('.').next() {
        Some("av01" | "av1") => 3,
        Some("vp9" | "vp09") => 2,
        Some("avc1" | "h264") => 1,
        _ => 0,
    };

    if presentation(new) != presentation(old) {
        return presentation(new) > presentation(old);
    }
    match (size(new), size(old)) {
        (Some(a), Some(b)) if codec(new) != codec(old) => a < b,
        (Some(a), Some(b)) => a > b,
        (None, Some(_)) => false,
        (Some(_), None) => true,
        _ => new.tbr > old.tbr,
    }
}

fn noted_lines(format: &VideoFormat) -> Option<u32> {
    let (lines, _) = format.format_note.as_deref()?.split_once('p')?;

    lines.parse().ok()
}

fn lines(format: &VideoFormat) -> Option<u32> {
    let height = format.height?;
    let width = format.width.unwrap_or_default();

    let (long, short) = (width.max(height), width.min(height));

    noted_lines(format).or(match width {
        0 => Some(height),
        _ => Some(short.max(long.saturating_mul(9).saturating_add(8) / 16)),
    })
}

fn label(format: &VideoFormat) -> String {
    let Some(lines) = lines(format) else {
        return "Video".into();
    };
    let mut label = format!("{lines}p");

    if fps(format) > 30 {
        label.push_str(&fps(format).to_string());
    }
    if hdr(format) {
        label.push_str(" HDR");
    }
    label
}

fn audio_only(format: &VideoFormat) -> bool {
    format.stream_kind == StreamKind::AudioOnly
        || matches!(
            format.ext.as_str(),
            "m4a" | "mp3" | "opus" | "oga" | "wav" | "flac" | "aac"
        )
}

pub fn mark_streams(info: &mut VideoInfo) {
    for format in &mut info.formats {
        let lacking = if audio_only(format) {
            &mut format.vcodec
        } else if format.stream_kind == StreamKind::VideoOnly {
            &mut format.acodec
        } else {
            continue;
        };

        lacking.get_or_insert_with(|| "none".into());
    }
}

pub fn selector(choice: &WebChoice) -> Option<String> {
    let exactly = |id: &String| format!(r#"b*[format_id="{id}"]"#);

    (!choice.format.is_empty()).then(|| {
        iter::once(&choice.format)
            .chain(&choice.audio)
            .map(exactly)
            .collect::<Vec<_>>()
            .join("+")
    })
}

pub fn selected(info: &VideoInfo, choice: &WebChoice) -> bool {
    match &choice.audio {
        Some(audio) => info
            .requested_formats
            .iter()
            .map(|format| &format.format_id)
            .eq([&choice.format, audio]),
        None => info.requested_formats.is_empty(),
    }
}

fn quality(
    info: &VideoInfo,
    format: &VideoFormat,
    audio: Option<&VideoFormat>,
) -> Option<WebQuality> {
    let audio_only = audio_only(format);
    let container = match audio {
        Some(a) if format.ext == "webm" && a.ext == "webm" => "webm",
        Some(a) if format.ext == "mp4" && matches!(a.ext.as_str(), "mp4" | "m4a" | "aac") => "mp4",
        Some(_) => "mkv",
        None => &format.ext,
    };

    Some(WebQuality {
        choice: WebChoice {
            id: info.id.clone(),
            format: format.format_id.clone(),
            audio: audio.map(|a| a.format_id.clone()),
        },
        label: if audio_only {
            "Audio only".into()
        } else {
            label(format)
        },
        height: lines(format),
        bytes: match audio {
            Some(audio) => size(format)
                .zip(size(audio))
                .and_then(|(a, b)| a.checked_add(b)),
            None => size(format),
        },
        video: WebLink::parse(format.url.as_str())?,
        audio: audio.and_then(|a| WebLink::parse(a.url.as_str())),
        audio_only,
        headers: headers(
            format
                .http_headers
                .as_ref()
                .or_else(|| info.extra.get("http_headers")?.as_object()),
        ),
        container: container.into(),
    })
}

pub fn live(info: &VideoInfo) -> bool {
    info.metadata.live_status.as_deref() == Some("is_live")
        || info.extra.get("is_live").and_then(Value::as_bool) == Some(true)
}

impl Support {
    fn qualities(&self, info: &VideoInfo) -> Result<Vec<WebQuality>, Error> {
        let hls_only = !self.javascript && info.extractor.eq_ignore_ascii_case("youtube");
        let formats: Vec<_> = info
            .formats
            .iter()
            .filter(|f| {
                let protocol = f.protocol.as_deref().unwrap_or("https");

                (protocol.starts_with("m3u8") || !hls_only && matches!(protocol, "http" | "https"))
                    && safe_id(&f.format_id)
                    && extension(&f.ext)
                    && f.extra.get("has_drm").and_then(Value::as_bool) != Some(true)
                    && WebLink::parse(f.url.as_str()).is_some()
            })
            .collect();

        let best_audio = |video: Option<&VideoFormat>| {
            formats
                .iter()
                .copied()
                .filter(|a| audio_only(a))
                .filter(|a| {
                    video.is_none_or(|v| v.audio_group.is_none() || v.audio_group == a.audio_group)
                })
                .max_by_key(|a| {
                    (
                        a.protocol
                            .as_deref()
                            .is_none_or(|p| matches!(p, "https" | "http")),
                        a.audio_default,
                        a.audio_channels.unwrap_or(2) <= 2,
                        !a.format_id.ends_with("-drc"),
                        a.audio_autoselect,
                        video.is_some_and(|v| (v.ext == "webm") == (a.ext == "webm")),
                        a.abr.or(a.tbr).unwrap_or_default() as u64,
                    )
                })
        };
        let mut heights = BTreeMap::new();

        for format in &formats {
            let audio = match format.stream_kind {
                StreamKind::VideoOnly if self.ffmpeg => {
                    let Some(audio) = best_audio(Some(format)) else {
                        continue;
                    };
                    Some(audio)
                }
                StreamKind::Standalone if !audio_only(format) => None,
                _ => continue,
            };
            let entry = heights.entry(lines(format)).or_insert((*format, audio));

            if better(format, entry.0) {
                *entry = (*format, audio);
            }
        }

        let mut choices: Vec<_> = heights
            .into_values()
            .rev()
            .filter_map(|(f, a)| quality(info, f, a))
            .collect();

        if choices.len() > 8 {
            choices.drain(7..choices.len() - 1);
        }
        if choices.is_empty()
            && !self.ffmpeg
            && formats
                .iter()
                .any(|f| f.stream_kind == StreamKind::VideoOnly)
        {
            return Err(Error::NoFfmpeg);
        }
        if (self.ffmpeg || choices.is_empty())
            && let Some(audio) = best_audio(None).and_then(|f| quality(info, f, None))
        {
            choices.push(audio);
        }
        if choices.is_empty() && info.formats.is_empty() && extension(&info.ext) && !hls_only {
            let audio_only = matches!(
                info.ext.as_str(),
                "mp3" | "m4a" | "opus" | "ogg" | "oga" | "wav" | "flac" | "aac"
            );

            choices.push(WebQuality {
                choice: WebChoice {
                    id: info.id.clone(),
                    format: String::new(),
                    audio: None,
                },
                video: WebLink::parse(info.url.as_str()).ok_or(Error::Unsupported)?,
                audio: None,
                audio_only,
                label: if audio_only { "Audio only" } else { "Video" }.into(),
                height: info.height,
                bytes: info.filesize,
                headers: headers(info.extra.get("http_headers").and_then(Value::as_object)),
                container: info.ext.clone(),
            });
        }
        if choices.is_empty() {
            return Err(Error::Unsupported);
        }
        Ok(choices)
    }

    pub fn video(&self, info: &VideoInfo, link: WebLink) -> Result<WebVideo, Error> {
        Ok(WebVideo {
            qualities: self.qualities(info)?,
            ..described(info, link, &info.extractor_key)
        })
    }

    pub fn entry(&self, info: &VideoInfo, list: &WebLink) -> Result<WebVideo, Error> {
        let own = WebLink::parse(info.webpage_url.as_str()).unwrap_or_else(|| list.clone());

        self.video(info, own).or_else(|error| {
            let Some((link, site)) = reference(info).filter(|(link, _)| link != list) else {
                return Err(error);
            };

            if is_list(site) {
                Err(Error::NoVideos)
            } else {
                Ok(described(info, link, site))
            }
        })
    }
}

fn reference(info: &VideoInfo) -> Option<(WebLink, &str)> {
    let target = info.extra.get(REFERENCE)?;
    let link = WebLink::parse(target.get("url")?.as_str()?)?;
    let site = target
        .get("ie_key")
        .and_then(Value::as_str)
        .unwrap_or(&info.extractor_key);

    Some((link, site))
}

fn is_list(site: &str) -> bool {
    ["Tab", "Playlist"].iter().any(|kind| site.ends_with(kind))
}

fn preview(site: &str, id: &str) -> Option<WebLink> {
    (site == "Youtube" && safe_id(id))
        .then(|| WebLink::parse(&format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")))
        .flatten()
}

fn is_mail_address(name: &str) -> bool {
    name.split_once('@').is_some_and(|(person, host)| {
        !person.is_empty() && host.contains('.') && !name.contains(char::is_whitespace)
    })
}

fn described(info: &VideoInfo, link: WebLink, site: &str) -> WebVideo {
    let live = live(info);
    let uploader = ["uploader", "channel", "creator"]
        .iter()
        .filter_map(|key| info.extra.get(*key)?.as_str())
        .find(|name| !is_mail_address(name))
        .unwrap_or_default();
    let length = info
        .metadata
        .duration
        .and_then(|d| Duration::try_from_secs_f64(d.as_f64()).ok())
        .filter(|d| !live && !d.is_zero());

    WebVideo {
        id: info.id.clone(),
        site: site.into(),
        title: if info.title.is_empty() {
            link.as_str().into()
        } else {
            info.title.clone()
        },
        uploader: uploader.into(),
        picture: info
            .metadata
            .thumbnail
            .as_deref()
            .and_then(WebLink::parse)
            .or_else(|| preview(site, &info.id)),
        link,
        length,
        live,
        qualities: Vec::new(),
        subtitles: subtitles(info)
            .filter_map(|(language, s)| {
                Some(WebSubtitle {
                    language: language.into(),
                    name: s.name.clone().filter(|name| !name.trim().is_empty()),
                    url: WebLink::parse(s.url.as_str())?,
                    extension: s.ext.clone(),
                })
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use yt_dlp_rs::{ExtractResult, YoutubeDl};

    use super::*;

    fn info() -> VideoInfo {
        serde_json::from_str(include_str!("qualities.json")).unwrap()
    }

    #[test]
    fn a_mail_address_is_no_name() {
        for address in ["someone@example.org", "a.b@mail.example.org"] {
            assert!(is_mail_address(address), "{address}");
        }
        for name in [
            "Small Observatory",
            "@observatory",
            "Rings @ Saturn",
            "me@home",
            "",
        ] {
            assert!(!is_mail_address(name), "{name}");
        }
    }

    #[test]
    fn wide_and_upright_videos_carry_the_usual_name_of_their_quality() {
        for (width, height, note, expected) in [
            (Some(1920), 1080, None, 1080),
            (Some(1920), 818, None, 1080),
            (Some(1080), 1920, None, 1080),
            (Some(854), 364, None, 480),
            (Some(426), 182, None, 240),
            (Some(640), 480, None, 480),
            (Some(2048), 872, Some("1080p"), 1080),
            (Some(1280), 720, Some("Default, high"), 720),
            (None, 720, None, 720),
        ] {
            let format = serde_json::from_value(serde_json::json!({
                "format_id": "1",
                "url": "https://example.org/1",
                "ext": "mp4",
                "width": width,
                "height": height,
                "format_note": note,
            }))
            .unwrap();

            assert_eq!(lines(&format), Some(expected), "{width:?}x{height}");
        }
    }

    #[test]
    fn one_choice_per_height_and_manual_text() {
        let support = Support {
            javascript: true,
            ffmpeg: true,
        };
        let video = support
            .video(
                &info(),
                WebLink::parse("https://example.org/watch").unwrap(),
            )
            .unwrap();
        let labels: Vec<_> = video.qualities.iter().map(|q| q.label.as_str()).collect();
        let quality = &video.qualities[1];

        assert_eq!(
            labels,
            [
                "2160p60 HDR",
                "1080p60",
                "720p",
                "360p",
                "144p",
                "Audio only"
            ]
        );
        assert_eq!(quality.choice.format, "303");
        assert_eq!(quality.choice.audio.as_deref(), Some("251"));
        assert_eq!(quality.bytes, Some(16000));
        assert_eq!(
            quality.headers,
            [("Referer".into(), "https://example.org/".into())]
        );
        assert_eq!(video.subtitles.len(), 1);
        assert_eq!(video.subtitles[0].language, "en");
    }

    fn pick(info: &VideoInfo, choice: &WebChoice) -> VideoInfo {
        let client = YoutubeDl::with_options(Default::default(), Default::default()).unwrap();
        let mut picked = ExtractResult::Video(info.clone());

        client
            .select_result(&mut picked, selector(choice).as_deref())
            .unwrap();

        match picked {
            ExtractResult::Video(info) => info,
            ExtractResult::Playlist(_) => panic!("one video was expected"),
        }
    }

    #[test]
    fn a_choice_selects_exactly_its_picture_and_sound() {
        let mut info = info();

        mark_streams(&mut info);

        for picture in ["137", "303", "399", "394"] {
            for sound in ["251", "234", "140", "773"] {
                let choice = WebChoice {
                    id: info.id.clone(),
                    format: picture.into(),
                    audio: Some(sound.into()),
                };

                assert!(
                    selected(&pick(&info, &choice), &choice),
                    "{picture}+{sound}"
                );
            }
        }
    }

    #[test]
    fn a_format_named_like_a_container_is_selected_by_its_name() {
        let mut info = info();

        info.formats.retain(|format| format.format_id == "251");
        info.formats[0].format_id = "webm".into();
        mark_streams(&mut info);

        let choice = WebChoice {
            id: info.id.clone(),
            format: "webm".into(),
            audio: None,
        };
        let picked = pick(&info, &choice);

        assert!(selected(&picked, &choice));
        assert_eq!(picked.format_id.as_deref(), Some("webm"));
    }

    #[test]
    fn only_playable_formats_without_optional_tools() {
        let mut support = Support {
            javascript: false,
            ffmpeg: true,
        };

        let hls = support.qualities(&info()).unwrap();

        assert_eq!(hls.len(), 2);
        assert_eq!(hls[1].choice.format, "234");
        assert_eq!(hls[0].choice.format, "96");

        support.javascript = true;
        support.ffmpeg = false;

        let choices = support.qualities(&info()).unwrap();

        assert!(choices.iter().all(|q| q.audio.is_none()));
        assert_eq!(choices[0].height, Some(720));
    }
}
