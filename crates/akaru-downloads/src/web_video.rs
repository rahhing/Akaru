use akaru_web_video::{WebQuality, WebVideo};

use crate::{
    Attachment, AttachmentKind, AttachmentSource, DownloadItemMetadata, DownloadMediaKind,
    HttpSource, SourceAuth, WebVideoFile, download_tag, extension_from_url, normalize_extension,
    sanitize_component, sidecar_relative_path,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebVideoDetails {
    pub metadata: DownloadItemMetadata,
    pub file: WebVideoFile,
    pub attachments: Vec<Attachment>,
}

impl WebVideoDetails {
    pub fn of(video: &WebVideo, quality: &WebQuality) -> Self {
        let relative_path = relative_path(video, quality);
        let mut attachments = Vec::from_iter(poster(video, &relative_path));

        if !quality.audio_only {
            attachments.extend(subtitles(video, &relative_path));
        }

        Self {
            metadata: DownloadItemMetadata {
                quality_label: Some(quality.label.clone()),
                ..listed_metadata(video)
            },
            file: WebVideoFile {
                choice: quality.choice.clone(),
                relative_path,
                bytes: quality.bytes,
            },
            attachments,
        }
    }
}

pub fn listed_metadata(video: &WebVideo) -> DownloadItemMetadata {
    DownloadItemMetadata {
        title: video.title.clone(),
        series_title: Some(maker(video).to_owned()),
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
        quality_label: None,
    }
}

fn maker(video: &WebVideo) -> &str {
    if video.uploader.is_empty() {
        video.link.site()
    } else {
        &video.uploader
    }
}

fn component(value: &str, bytes: usize) -> String {
    let mut clean = sanitize_component(value, bytes);

    clean.truncate(clean.floor_char_boundary(bytes));
    sanitize_component(&clean, bytes)
}

fn relative_path(video: &WebVideo, quality: &WebQuality) -> String {
    let folder = component(maker(video), 120);
    let title = component(&video.title, 130);
    let id = if video.has_own_id() {
        component(&video.id, 56)
    } else {
        download_tag(&format!("{} {}", video.link.as_str(), video.id))
    };
    let extension = normalize_extension(&quality.container);

    format!("Web/{folder}/{title} [{id}].{extension}")
}

fn poster(video: &WebVideo, relative_path: &str) -> Option<Attachment> {
    let picture = video.picture.as_ref()?;
    let extension = extension_from_url(picture.as_str(), "jpg");
    let extension = match extension.as_str() {
        "jpg" | "png" | "webp" | "avif" | "jpeg" => &extension,
        _ => "jpg",
    };

    Some(Attachment {
        kind: AttachmentKind::Poster,
        relative_path: sidecar_relative_path(relative_path, "poster", extension),
        source: AttachmentSource::Http(HttpSource {
            auth: SourceAuth::Anonymous,
            url: picture.as_str().into(),
            headers: Vec::new(),
            expected_bytes: None,
            checksum: None,
        }),
    })
}

fn subtitles(video: &WebVideo, relative_path: &str) -> impl Iterator<Item = Attachment> {
    video
        .subtitles
        .iter()
        .enumerate()
        .map(move |(index, subtitle)| Attachment {
            kind: AttachmentKind::Subtitle {
                index: index as i32,
                language: Some(subtitle.language.clone()),
                codec: subtitle.extension.clone(),
                forced: false,
            },
            relative_path: sidecar_relative_path(
                relative_path,
                &subtitle.language,
                &subtitle.extension,
            ),
            source: AttachmentSource::WebSubtitle,
        })
}
