use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use akaru_downloads::{
    Attachment, AttachmentKind, AttachmentSource, DownloadItemMetadata, DownloadMediaKind,
    EnqueueOutcome, EnqueueRequest, HttpSource, Payload, SourceAuth, SourceKind, WebVideoPayload,
    extension_from_url, normalize_extension, sanitize_component, sidecar_relative_path,
};
use akaru_player::{ExternalSubtitle, MediaSource};
use akaru_web_video::{Helper, WebChoice, WebLink, WebVideo, WebVideoError, WebVideoFound};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};

use crate::{App, DownloadError};

const MAX_AGE: Duration = Duration::from_secs(20 * 60);
const CAPACITY: usize = 6;

#[derive(Default)]
pub(crate) struct Cache(Mutex<VecDeque<(WebLink, Instant, WebVideoFound)>>);

impl Cache {
    fn get(&self, link: &WebLink) -> Option<WebVideoFound> {
        let mut entries = self.0.lock();

        entries.retain(|(_, at, _)| at.elapsed() < MAX_AGE);
        entries
            .iter()
            .find(|(url, _, _)| url == link)
            .map(|(_, _, item)| item.clone())
    }

    fn remember(&self, link: &WebLink, found: &WebVideoFound) {
        let mut entries = self.0.lock();

        entries.retain(|(url, _, _)| url != link);
        entries.push_front((link.clone(), Instant::now(), found.clone()));
        entries.truncate(CAPACITY);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebPlayback {
    pub video: WebVideo,
    pub choice: WebChoice,
}

impl WebPlayback {
    pub fn source(&self) -> Result<MediaSource, WebVideoError> {
        let quality = self.video.quality(&self.choice)?;
        let mut source =
            MediaSource::new(quality.video.as_str()).with_title(self.video.title.clone());

        if let Some(audio) = &quality.audio {
            source = source.with_separate_audio(audio.as_str());
        }
        for (name, value) in &quality.headers {
            source = source.with_header(name, value);
        }
        if !quality.audio_only {
            for sub in &self.video.subtitles {
                source = source.with_subtitle(ExternalSubtitle {
                    uri: sub.url.as_str().into(),
                    language: Some(sub.language.clone()),
                    title: Some(sub.language.clone()),
                });
            }
        }
        Ok(source)
    }
}

pub fn web_video_download_key(video: &WebVideo) -> String {
    let mut digest = Sha256::new();

    digest.update(video.link.as_str().as_bytes());
    digest.update([0]);
    digest.update(video.id.as_bytes());

    format!("web:{}", URL_SAFE_NO_PAD.encode(digest.finalize()))
}

fn component(value: &str, bytes: usize) -> String {
    let mut clean = sanitize_component(value, bytes);

    clean.truncate(clean.floor_char_boundary(bytes));
    sanitize_component(&clean, bytes)
}

fn request(
    video: &WebVideo,
    choice: &WebChoice,
    profile_id: crate::ProfileId,
) -> Result<EnqueueRequest, WebVideoError> {
    if video.live {
        return Err(WebVideoError::LiveOnly);
    }

    let quality = video.quality(choice)?;
    let uploader = if video.uploader.is_empty() {
        &video.site
    } else {
        &video.uploader
    };
    let folder = component(uploader, 120);
    let title = component(&video.title, 130);
    let id = component(&video.id, 56);
    let ext = normalize_extension(&quality.container);
    let relative_path = format!("Web/{folder}/{title} [{id}].{ext}");
    let mut attachments = Vec::new();

    if let Some(picture) = &video.picture {
        let extension = extension_from_url(picture.as_str(), "jpg");
        let extension = match extension.as_str() {
            "jpg" | "png" | "webp" | "avif" | "jpeg" => &extension,
            _ => "jpg",
        };

        attachments.push(Attachment {
            kind: AttachmentKind::Poster,
            relative_path: sidecar_relative_path(&relative_path, "poster", extension),
            source: AttachmentSource::Http(HttpSource {
                auth: SourceAuth::Anonymous,
                url: picture.as_str().into(),
                headers: Vec::new(),
                expected_bytes: None,
                checksum: None,
            }),
        });
    }
    if !quality.audio_only {
        for (index, subtitle) in video.subtitles.iter().enumerate() {
            attachments.push(Attachment {
                kind: AttachmentKind::Subtitle {
                    index: index as i32,
                    language: Some(subtitle.language.clone()),
                    codec: subtitle.extension.clone(),
                    forced: false,
                },
                relative_path: sidecar_relative_path(
                    &relative_path,
                    &subtitle.language,
                    &subtitle.extension,
                ),
                source: AttachmentSource::WebSubtitle,
            });
        }
    }

    Ok(EnqueueRequest {
        profile_id,
        global_key: web_video_download_key(video),
        canonical_title: None,
        canonical_episode: None,
        source: SourceKind::WebVideo {
            site: video.site.clone(),
        },
        metadata: DownloadItemMetadata {
            title: video.title.clone(),
            series_title: Some(uploader.clone()),
            media_kind: DownloadMediaKind::Movie,
            season: None,
            episode: None,
            chapter: None,
            year: None,
            duration_ms: video.length.map(|t| t.as_millis() as u64),
            server_id: None,
            server_item_id: None,
            library_id: None,
            library_title: Some("Web".into()),
            media_source_id: None,
            quality_label: Some(quality.label.clone()),
        },
        payload: Payload::WebVideo(WebVideoPayload {
            url: video.link.clone(),
            choice: choice.clone(),
            relative_path,
            bytes: quality.bytes,
            joining: false,
        }),
        attachments,
    })
}

impl App {
    pub async fn look_up_web_video(&self, link: &WebLink) -> Result<WebVideoFound, WebVideoError> {
        self.web_video_online()?;
        if let Some(found) = self.web_videos.get(link) {
            return Ok(found);
        }
        self.fetch_web_video(link).await
    }

    fn web_video_online(&self) -> Result<(), WebVideoError> {
        if cfg!(target_os = "ios") {
            Err(WebVideoError::HelperMissing)
        } else if self.is_offline_mode() {
            Err(WebVideoError::Offline)
        } else {
            Ok(())
        }
    }

    async fn fetch_web_video(&self, link: &WebLink) -> Result<WebVideoFound, WebVideoError> {
        self.web_video_online()?;

        let found = Helper::default().look_up(link).await?;

        self.web_video_online()?;
        self.web_videos.remember(link, &found);
        Ok(found)
    }

    pub async fn refresh_web_video(
        &self,
        playback: &WebPlayback,
    ) -> Result<WebPlayback, WebVideoError> {
        let found = self.fetch_web_video(&playback.video.link).await?;
        let video = match found {
            WebVideoFound::Video(video) if video.id == playback.video.id => video,
            WebVideoFound::List(list) => list
                .entries
                .into_iter()
                .find(|v| v.id == playback.video.id)
                .ok_or(WebVideoError::Removed)?,
            _ => return Err(WebVideoError::Removed),
        };
        let old = playback.video.quality(&playback.choice)?;

        let choice = video
            .quality(&playback.choice)
            .ok()
            .or_else(|| {
                video
                    .qualities
                    .iter()
                    .find(|q| q.audio_only == old.audio_only && q.height == old.height)
            })
            .ok_or(WebVideoError::QualityMissing)?
            .choice
            .clone();

        Ok(WebPlayback { video, choice })
    }

    pub fn web_video_poster(&self, job: &crate::DownloadJob) -> Option<String> {
        let poster = job.attachments.iter().find(|att| {
            att.kind == AttachmentKind::Poster
                && job.resolved_attachment_paths.contains(&att.relative_path)
        })?;
        let path = akaru_downloads::resolve_relative(&self.downloads.root(), &poster.relative_path)
            .ok()?;

        url::Url::from_file_path(path).ok().map(Into::into)
    }

    pub fn download_web_video(
        &self,
        video: &WebVideo,
        choice: &WebChoice,
    ) -> Result<EnqueueOutcome, DownloadError> {
        self.web_video_online()?;

        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;
        let request = request(video, choice, profile.id)?;

        self.enqueue_download(request)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use akaru_web_video::{WebQuality, WebSubtitle};

    use super::*;

    fn video() -> WebVideo {
        WebVideo {
            link: WebLink::parse("https://example.org/watch").unwrap(),
            id: "1".into(),
            site: "Web".into(),
            title: "Short / film".into(),
            uploader: "Clips".into(),
            picture: WebLink::parse("https://example.org/poster.jpg"),
            length: Some(Duration::from_secs(60)),
            live: false,
            qualities: vec![WebQuality {
                choice: WebChoice {
                    id: "1".into(),
                    format: "2".into(),
                    audio: Some("3".into()),
                },
                label: "720p".into(),
                height: Some(720),
                bytes: Some(9000),
                video: WebLink::parse("https://example.org/video?token=temporary").unwrap(),
                audio: WebLink::parse("https://example.org/audio?token=temporary"),
                audio_only: false,
                headers: vec![("Origin".into(), "https://example.org".into())],
                container: "mp4".into(),
            }],
            subtitles: vec![WebSubtitle {
                language: "en".into(),
                url: WebLink::parse("https://example.org/sub?token=temporary").unwrap(),
                extension: "vtt".into(),
            }],
        }
    }

    #[test]
    fn only_playback_keeps_stream_addresses() {
        let video = video();
        let choice = video.qualities[0].choice.clone();

        let job = request(&video, &choice, crate::ProfileId::new("one")).unwrap();
        let stored = serde_json::to_string(&(&job.payload, &job.attachments)).unwrap();
        let playback = WebPlayback { video, choice };
        let source = playback.source().unwrap();

        assert!(!stored.contains("temporary"));
        assert_eq!(job.attachments.len(), 2);
        assert!(
            matches!(job.payload, Payload::WebVideo(ref web) if web.relative_path == "Web/Clips/Short _ film [1].mp4")
        );
        assert!(source.uri.contains("!new_stream"));
        assert_eq!(source.external_subtitles.len(), 1);
        assert_eq!(source.http_headers, playback.video.qualities[0].headers);
    }

    #[test]
    fn live_is_playback_only() {
        let mut video = video();

        video.live = true;

        assert_eq!(
            request(
                &video,
                &video.qualities[0].choice,
                crate::ProfileId::new("one")
            ),
            Err(WebVideoError::LiveOnly)
        );
    }

    #[tokio::test]
    async fn offline_mode_takes_precedence_over_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::start(
            crate::StartConfig {
                database_path: dir.path().join("db"),
                synthetic_catalog: false,
            },
            Arc::new(crate::MemorySecretStore::default()),
        )
        .await
        .unwrap();
        let video = video();
        let answer = WebVideoFound::Video(video.clone());

        app.web_videos.remember(&video.link, &answer);

        assert_eq!(app.look_up_web_video(&video.link).await.unwrap(), answer);

        app.set_offline_mode(true).unwrap();

        assert_eq!(
            app.look_up_web_video(&video.link).await,
            Err(WebVideoError::Offline)
        );
        assert!(matches!(
            app.download_web_video(&video, &video.qualities[0].choice),
            Err(DownloadError::WebVideo(WebVideoError::Offline))
        ));
    }

    #[test]
    fn cache_drops_expired_and_older_entries() {
        let cache = Cache::default();
        let first = video();
        let mut next = first.clone();

        for i in 0..=CAPACITY {
            next.link = WebLink::parse(&format!("https://example.org/{i}")).unwrap();
            cache.remember(&next.link, &WebVideoFound::Video(next.clone()));
        }

        assert_eq!(cache.0.lock().len(), CAPACITY);
        assert!(
            cache
                .get(&WebLink::parse("https://example.org/0").unwrap())
                .is_none()
        );

        cache.0.lock().front_mut().unwrap().1 = Instant::now() - MAX_AGE;

        assert!(cache.get(&next.link).is_none());
    }
}
