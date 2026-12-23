use akaru_downloads::{
    Attachment, AttachmentKind, AttachmentSource, DownloadItemMetadata, DownloadMediaKind,
    EnqueueOutcome, EnqueueRequest, FileSetEntry, FileSetPayload, HttpSource, Payload, SourceAuth,
    SourceKind, download_tag, extension_from_url, file_set_relative_dir,
};

use super::model::{DownloadError, FileSetDownloadRequest};
use crate::App;

impl App {
    pub fn enqueue_file_set(
        &self,
        input: FileSetDownloadRequest,
    ) -> Result<EnqueueOutcome, DownloadError> {
        let profile = self
            .active_profile()
            .ok_or(DownloadError::ProfileRequired)?;
        let tag = download_tag(&input.global_key);
        let dir = file_set_relative_dir(
            &input.category,
            &input.series_title,
            &input.unit_title,
            &tag,
        );
        let files = input
            .files
            .into_iter()
            .enumerate()
            .map(|(idx, entry)| FileSetEntry {
                index: u32::try_from(idx).unwrap_or(u32::MAX),
                source: HttpSource {
                    auth: entry.auth,
                    url: entry.url,
                    headers: entry.headers,
                    expected_bytes: entry.expected_bytes,
                    checksum: None,
                },
                relative_path: entry.filename,
            })
            .collect();
        let mut attachments = Vec::new();

        if let Some(cover_url) = input.cover_url {
            let ext = extension_from_url(&cover_url, "jpg");

            attachments.push(Attachment {
                kind: AttachmentKind::Poster,
                relative_path: format!("{dir}/cover.{ext}"),
                source: AttachmentSource::Http(HttpSource {
                    auth: SourceAuth::Anonymous,
                    url: cover_url,
                    headers: input.cover_headers,
                    expected_bytes: None,
                    checksum: None,
                }),
            });
        }

        let source = if input.is_book {
            SourceKind::Book {
                source: input.provider_id.to_string(),
            }
        } else {
            SourceKind::Manga {
                provider: input.provider_id,
            }
        };
        let media_kind = if input.is_book {
            DownloadMediaKind::Book
        } else {
            DownloadMediaKind::MangaChapter
        };

        let payload = if let Some(bytes) = input.inline_epub {
            Payload::InlineFile {
                bytes,
                relative_path: format!("{dir}/book.epub"),
            }
        } else {
            Payload::FileSet(FileSetPayload {
                directory: dir,
                files,
            })
        };

        Ok(self.downloads.enqueue(EnqueueRequest {
            profile_id: profile.id,
            global_key: input.global_key,
            canonical_title: input.title_key,
            canonical_episode: None,
            source,
            metadata: DownloadItemMetadata {
                title: input.unit_title,
                series_title: Some(input.series_title),
                media_kind,
                season: None,
                episode: None,
                chapter: input.chapter,
                year: None,
                duration_ms: None,
                server_id: None,
                server_item_id: None,
                library_id: None,
                library_title: Some(input.category),
                media_source_id: None,
                quality_label: None,
            },
            payload,
            attachments,
        })?)
    }
}
