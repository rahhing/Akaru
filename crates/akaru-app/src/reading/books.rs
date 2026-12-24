use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Write},
    path::{Path, PathBuf},
};

use akaru_anilist::{BrowseFilter, MediaFormat, MediaKind, MediaSort, Page, ReadingUnit};
use akaru_core::remembered_path;
use akaru_downloads::SourceAuth;
use akaru_ext_seanime::{
    ExtensionKind, NovelKind,
    types::{NovelChapter, NovelDetails, NovelSearchOptions, NovelSearchResult},
};
use akaru_images::LoadError;
use akaru_net::{
    AddressPolicy, ClientProfile, FetchRequest, FetchResponse, RedirectMode, ScopedClient,
};
use akaru_secrets::SecretId;
use akaru_store::{Record, TableSpec};
use serde::{Deserialize, Serialize};
use zip::{ZipWriter, write::SimpleFileOptions};

use super::{
    Book, BookBlockKind, BookPosition, MangaTitle, ReadingDownloadRequest, ReadingError,
    ReadingFile, ReadingProfile, ReadingProvider, epub::escape_xml,
};
use crate::{
    AniListId, App, CachedImage, ExtensionId, FileSetDownloadRequest, ImageFit, ImageSize,
    PresenceMedia, ProfileId, ServerId, ServerItemId, TitleKey, context::ProfilePreference,
};

const BOOK_POSITIONS: TableSpec<&str, SavedBookPosition> = TableSpec::new("book_reader_positions");
const BOOK_WORKS: TableSpec<&str, PresenceMedia> = TableSpec::new("book_reader_works");
const NOVEL_CATEGORIES: TableSpec<&str, SelectedCategory> = TableSpec::new("novel_categories");

#[derive(Deserialize, Serialize)]
struct SelectedCategory(String);

impl Record for SelectedCategory {}

const BOOK_MATCHES: TableSpec<&str, BookTarget> = TableSpec::new("book_reader_matches");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum BookMode {
    #[default]
    Paginated,
    Scroll,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum BookTheme {
    #[default]
    Dark,
    Sepia,
    Light,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct BookSettings {
    pub mode: BookMode,
    pub theme: BookTheme,
    pub font_size: u16,
    pub line_height: u16,
    pub margins: u16,
    pub width: u16,
}

impl Default for BookSettings {
    fn default() -> Self {
        Self {
            mode: BookMode::Paginated,
            theme: BookTheme::Dark,
            font_size: 22,
            line_height: 150,
            margins: 40,
            width: 720,
        }
    }
}

impl Record for BookSettings {}

impl ProfilePreference for BookSettings {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("book_reader_settings");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SavedBookPosition {
    pub position: BookPosition,
    pub complete: bool,
}

impl Record for SavedBookPosition {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct BookTarget {
    pub id: AniListId,
    pub unit: ReadingUnit,
    pub number: u32,
    pub total: Option<u32>,
}

impl Record for BookTarget {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookSource {
    Local(PathBuf),
    Saved(String),
    Remote(ReadingFile),
    Server {
        server: ServerId,
        item: ServerItemId,
    },
    Chapter {
        provider: String,
        chapter: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookFormat {
    Epub,
    Comic,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookItem {
    pub format: BookFormat,
    pub key: String,
    pub title: String,
    pub detail: String,
    pub source: BookSource,
    pub target: Option<BookTarget>,
}

impl App {
    pub fn book_settings(&self) -> Result<BookSettings, ReadingError> {
        Ok(self.preference()?)
    }

    pub async fn set_book_settings(
        &self,
        profile: ProfileId,
        mut settings: BookSettings,
    ) -> Result<(), ReadingError> {
        settings.font_size = settings.font_size.clamp(12, 48);
        settings.line_height = settings.line_height.clamp(100, 220);
        settings.margins = settings.margins.clamp(12, 96);
        settings.width = settings.width.clamp(300, 1200);

        Ok(self.set_preference(profile, settings).await?)
    }

    pub async fn local_books(&self) -> Result<Vec<BookItem>, ReadingError> {
        let roots = self
            .library_roots()?
            .into_iter()
            .map(|root| root.directory)
            .collect();

        Ok(tokio::task::spawn_blocking(move || super::local::scan_books(roots)).await?)
    }

    pub fn novel_providers(&self) -> Result<Vec<ReadingProvider>, ReadingError> {
        Ok(self
            .extensions()?
            .streaming_providers(ExtensionKind::NovelProvider)?
            .into_iter()
            .map(|(id, name, _)| ReadingProvider { id, name })
            .collect())
    }

    pub fn novel_sources(&self, kind: NovelKind) -> Result<Vec<ReadingProvider>, ReadingError> {
        Ok(self.extensions()?.novel_sources(kind)?)
    }

    pub async fn list_novels(
        &self,
        provider: &str,
    ) -> Result<Vec<NovelSearchResult>, ReadingError> {
        Ok(self
            .reading_provider(provider, ExtensionKind::NovelProvider)
            .await?
            .list_novels()
            .await?)
    }

    pub async fn search_novels(
        &self,
        provider: &str,
        query: String,
    ) -> Result<Vec<NovelSearchResult>, ReadingError> {
        Ok(self
            .reading_provider(provider, ExtensionKind::NovelProvider)
            .await?
            .search_novels(&NovelSearchOptions { query })
            .await?)
    }

    pub async fn novel(
        &self,
        provider: &str,
        id: &str,
    ) -> Result<(NovelDetails, Vec<NovelChapter>), ReadingError> {
        let provider_id = provider;
        let provider = self
            .reading_provider(provider, ExtensionKind::NovelProvider)
            .await?;

        let (mut novel, chapters) =
            tokio::try_join!(provider.find_novel(id), provider.find_novel_chapters(id))?;

        validate_novel_groups(provider_id, &novel)?;
        novel
            .groups
            .sort_by_key(|group| group.order.unwrap_or(i64::MAX));
        novel
            .categories
            .sort_by_key(|category| category.order.unwrap_or(i64::MAX));
        Ok((novel, chapters))
    }

    pub async fn open_book(&self, item: &BookItem) -> Result<Book, ReadingError> {
        if let Some(copy) = self.saved_book(&item.key)
            && let BookSource::Saved(key) = copy.source
        {
            return self.open_saved_book(&key).await;
        }

        match &item.source {
            BookSource::Local(path) => {
                let path = path.clone();

                tokio::task::spawn_blocking(move || Book::from_path(&path)).await?
            }
            BookSource::Saved(key) => self.open_saved_book(key).await,
            BookSource::Remote(file) => self.open_remote_book(file.clone()).await,
            BookSource::Server { server, item } => {
                let file = self.server_book_file(server, item).await?;

                self.open_remote_book(file).await
            }
            BookSource::Chapter { provider, chapter } => {
                let chapter = self
                    .reading_provider(provider, ExtensionKind::NovelProvider)
                    .await?
                    .find_chapter_content(chapter)
                    .await?;
                let title = item.title.clone();

                let (html, base) = chapter.into_document();

                tokio::task::spawn_blocking(move || {
                    Book::from_web_chapter(title, &html, base.as_deref())
                })
                .await?
            }
        }
    }

    async fn open_saved_book(&self, key: &str) -> Result<Book, ReadingError> {
        let path = self
            .saved_book_path(key)
            .ok_or(ReadingError::MissingSavedBook)?;

        tokio::task::spawn_blocking(move || Book::from_path(&path)).await?
    }

    fn saved_book_path(&self, key: &str) -> Option<PathBuf> {
        let copy = self.local_copy_by_key(key)?;

        if copy.metadata.media_kind != akaru_downloads::DownloadMediaKind::Book {
            return None;
        }

        if copy.primary_path.is_dir() {
            copy.part_paths.into_iter().find(|path| {
                path.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("epub") || ext.eq_ignore_ascii_case("cbz")
                })
            })
        } else {
            Some(copy.primary_path)
        }
    }

    pub(super) async fn comic_pages(
        &self,
        item: BookItem,
    ) -> Result<Vec<super::MangaPage>, ReadingError> {
        if let Some(path) = self.saved_book_path(&item.key) {
            return self.manga_pages_local(path).await;
        }

        match item.source {
            BookSource::Local(path) => self.manga_pages_local(path).await,
            BookSource::Remote(file) => {
                let body = self.fetch_book_file(file).await?.body;
                let key = item.key;

                tokio::task::spawn_blocking(move || {
                    super::local::memory_pages(body.as_ref().into(), key)
                })
                .await?
            }
            _ => Err(ReadingError::MissingSavedBook),
        }
    }

    async fn open_remote_book(&self, file: ReadingFile) -> Result<Book, ReadingError> {
        let response = self.fetch_book_file(file).await?;

        tokio::task::spawn_blocking(move || Book::from_bytes(&response.body)).await?
    }

    async fn fetch_book_file(&self, file: ReadingFile) -> Result<FetchResponse, ReadingError> {
        self.ensure_reading_online()?;

        let mut request = FetchRequest::get(file.url.as_str());
        let client = ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            max_body_bytes: 64 * 1024 * 1024,
            ..ClientProfile::default()
        })?;

        request.headers.extend(file.headers);
        request.redirect = RedirectMode::Error;

        match file.auth {
            SourceAuth::Server(server) => {
                let (_, profile) = self.media_profile()?;

                request
                    .headers
                    .extend(profile.session(&server)?.source.stream_headers(&file.url)?);
            }
            SourceAuth::Opds { secret, origin }
                if file.url.origin().ascii_serialization() == origin =>
            {
                request
                    .headers
                    .extend(self.opds_headers(&SecretId::new(secret)?)?);
            }
            SourceAuth::Anonymous => {
                request.redirect = RedirectMode::Follow;
            }
            _ => return Err(ReadingError::BookDownloadUnavailable),
        }

        let response = client.fetch(request).await?;

        if !response.is_success() {
            return Err(ReadingError::BookHttp {
                status: response.status,
            });
        }

        Ok(response)
    }

    pub async fn book_image(
        &self,
        book: &Book,
        name: &str,
        key: &str,
    ) -> Result<CachedImage, ReadingError> {
        let size = ImageSize {
            width: 1200,
            height: 1600,
            fit: ImageFit::Contain,
            blurred: false,
        };

        self.media
            .as_ref()
            .ok_or(crate::MediaError::Synthetic)?
            .images
            .load(&["epub", key], name, size, || async {
                if let Some(bytes) = book.images.get(name) {
                    return Ok::<_, ReadingError>(FetchResponse {
                        status: 200,
                        status_text: String::new(),
                        url: String::new(),
                        redirected: false,
                        headers: Vec::new(),
                        body: bytes.clone().into(),
                    });
                }

                let url = super::http_url(name).ok_or(ReadingError::MissingBookImage)?;

                Ok(self
                    .reading_client()
                    .await?
                    .fetch(FetchRequest::get(url.as_str()))
                    .await?)
            })
            .await
            .map_err(|error| match error {
                LoadError::Fetch(error) => error,
                LoadError::Image(error) => ReadingError::Image(error),
            })
    }

    pub fn saved_book(&self, key: &str) -> Option<BookItem> {
        let copy = self.local_copy_by_key(key)?;
        let path = self.saved_book_path(key)?;
        let format = if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cbz"))
        {
            BookFormat::Comic
        } else {
            BookFormat::Epub
        };

        Some(BookItem {
            key: key.to_owned(),
            title: copy.metadata.series_title.unwrap_or(copy.metadata.title),
            detail: "Offline".into(),
            target: None,
            source: BookSource::Saved(key.to_owned()),
            format,
        })
    }

    pub async fn book_download_request(
        &self,
        item: BookItem,
    ) -> Result<ReadingDownloadRequest, ReadingError> {
        let profile = self.reading_profile()?.profile_id().clone();
        let target = item
            .target
            .or(self.reading_profile()?.book_target(&item.key)?);
        let mut request = FileSetDownloadRequest {
            global_key: item.key.clone(),
            title_key: target.map(|target| TitleKey::AniList(target.id)),
            category: "Books".into(),
            series_title: item.title.clone(),
            unit_title: item.title.clone(),
            provider_id: ExtensionId::new("books"),
            is_book: true,
            files: Vec::new(),
            cover_url: None,
            cover_headers: Vec::new(),
            chapter: None,
            inline_epub: None,
        };

        let file = match &item.source {
            BookSource::Remote(file) => file.clone(),
            BookSource::Server { server, item } => self.server_book_file(server, item).await?,
            BookSource::Chapter { provider, .. } => {
                let mut book = self.open_book(&item).await?;

                let names: Vec<_> = book
                    .blocks()
                    .filter_map(|block| block.image.clone())
                    .collect();
                let mut remaining = 8 * 1024 * 1024;

                for name in names {
                    if book.images.contains_key(&name) {
                        continue;
                    }

                    if let Some(url) = super::http_url(&name)
                        && let Ok(response) = self
                            .reading_client()
                            .await?
                            .fetch(FetchRequest::get(url.as_str()))
                            .await
                        && response.is_success()
                        && response.body.len() <= remaining
                    {
                        remaining -= response.body.len();
                        book.images.insert(name, response.body.to_vec());
                    }
                }

                let bytes = tokio::task::spawn_blocking(move || chapter_epub(&book)).await??;

                request.provider_id = ExtensionId::new(provider);
                request.inline_epub = Some(bytes);

                return Ok(ReadingDownloadRequest {
                    profile,
                    request,
                    secrets: Vec::new(),
                });
            }
            _ => return Err(ReadingError::LocalDownload),
        };
        let filename = match item.format {
            BookFormat::Epub => "book.epub",
            BookFormat::Comic => "book.cbz",
        }
        .to_owned();
        let mut secrets = Vec::new();

        if file.url.query().is_some() {
            let (entry, secret) = file.private_download(filename, &profile, false)?;

            request.files.push(entry);
            secrets.push(secret);
        } else {
            request.files.push(file.download_file(filename)?);
        }

        Ok(ReadingDownloadRequest {
            profile,
            request,
            secrets,
        })
    }
}

impl ReadingProfile {
    pub async fn light_novel_list(&self) -> Result<Vec<crate::AniListEntry>, ReadingError> {
        Ok(self
            .light_novel_cards()
            .await?
            .into_iter()
            .map(|(entry, _)| entry)
            .collect())
    }

    pub async fn light_novel_cards(
        &self,
    ) -> Result<Vec<(crate::AniListEntry, crate::AniListCardMedia)>, ReadingError> {
        let entries = self.manga_list()?;
        let ids = entries.iter().map(|entry| entry.key.id).collect::<Vec<_>>();
        let mut novels = self
            .profile
            .anilist_card_media(&ids, MediaKind::Manga)
            .await?
            .into_iter()
            .filter(|item| {
                item.format == Some(MediaFormat::Novel)
                    && (item.is_adult != Some(true) || self.profile.allows_adult_content())
            })
            .map(|item| (AniListId::new(item.id as u32), item))
            .collect::<BTreeMap<_, _>>();

        Ok(entries
            .into_iter()
            .filter_map(|entry| novels.remove(&entry.key.id).map(|media| (entry, media)))
            .collect())
    }

    pub async fn trending_light_novels(&self) -> Result<Vec<MangaTitle>, ReadingError> {
        let results = self
            .profile
            .anilist()?
            .browse(
                BrowseFilter {
                    kind: MediaKind::Manga,
                    formats: vec![MediaFormat::Novel],
                    sort: vec![MediaSort::TrendingDesc, MediaSort::PopularityDesc],
                    ..BrowseFilter::default()
                },
                Page::default(),
            )
            .await?;

        Ok(results.media.iter().map(MangaTitle::from_summary).collect())
    }

    pub async fn light_novel_matches(
        &self,
        query: String,
    ) -> Result<Vec<MangaTitle>, ReadingError> {
        let anilist = self.profile.anilist()?;
        let results = anilist
            .browse(
                BrowseFilter {
                    kind: MediaKind::Manga,
                    formats: vec![MediaFormat::Novel],
                    search: Some(query),
                    ..BrowseFilter::default()
                },
                Page::default(),
            )
            .await?;

        Ok(results.media.iter().map(MangaTitle::from_summary).collect())
    }

    pub fn book_position(&self, key: &str) -> Result<Option<SavedBookPosition>, ReadingError> {
        self.read(&BOOK_POSITIONS, &format!("{}:{key}", self.profile_id()))
    }

    pub fn save_book_position(
        &self,
        key: &str,
        position: BookPosition,
        complete: bool,
    ) -> Result<(), ReadingError> {
        let target = complete
            .then(|| self.book_target(key))
            .transpose()?
            .flatten();
        let key = format!("{}:{key}", self.profile_id());
        let transaction = self.store.write()?;

        {
            let mut table = transaction.open(&BOOK_POSITIONS)?;

            let previous = table.get(key.as_str())?;

            table.insert(
                key.as_str(),
                &SavedBookPosition {
                    position,
                    complete: complete || previous.is_some_and(|position| position.complete),
                },
            )?;
        }

        transaction.commit()?;

        if let Some(target) = target {
            self.complete_reading(target.id, target.unit, target.number, target.total)?;
        }

        Ok(())
    }

    pub fn remember_novel_category(
        &self,
        provider: &str,
        work: &str,
        category: &str,
    ) -> Result<(), ReadingError> {
        let key = book_id(&[provider, work]);

        self.write(
            &NOVEL_CATEGORIES,
            &format!("{}:{key}", self.profile_id()),
            &SelectedCategory(category.to_owned()),
        )
    }

    pub fn novel_category(
        &self,
        provider: &str,
        work: &str,
    ) -> Result<Option<String>, ReadingError> {
        let key = book_id(&[provider, work]);

        Ok(self
            .read(&NOVEL_CATEGORIES, &format!("{}:{key}", self.profile_id()))?
            .map(|category| category.0))
    }

    pub fn remember_novel_edition(
        &self,
        provider: &str,
        work: &str,
        id: AniListId,
    ) -> Result<(), ReadingError> {
        self.remember_book_work(
            &book_id(&["edition", provider, work]),
            &PresenceMedia::reading(id.get()),
        )
    }

    pub fn novel_presence(
        &self,
        provider: &str,
        work: &str,
    ) -> Result<PresenceMedia, ReadingError> {
        let key = book_id(&["edition", provider, work]);
        let mut media = PresenceMedia::novel(provider, work, []);

        if let Some(edition) = self.read(&BOOK_WORKS, &format!("{}:{key}", self.profile_id()))? {
            media.include(edition);
        }
        Ok(media)
    }

    pub fn remember_book_work(&self, key: &str, media: &PresenceMedia) -> Result<(), ReadingError> {
        self.write(&BOOK_WORKS, &format!("{}:{key}", self.profile_id()), media)
    }

    pub fn book_presence(&self, item: &BookItem) -> Result<PresenceMedia, ReadingError> {
        let mut media = self
            .read(&BOOK_WORKS, &format!("{}:{}", self.profile_id(), item.key))?
            .unwrap_or_default();
        let target = item.target.or(self.book_target(&item.key)?);

        media.add_book(&item.key, target.map(|target| target.id.get()));
        Ok(media)
    }

    pub fn book_target(&self, key: &str) -> Result<Option<BookTarget>, ReadingError> {
        self.read(&BOOK_MATCHES, &format!("{}:{key}", self.profile_id()))
    }

    pub fn save_book_target(&self, key: &str, target: BookTarget) -> Result<(), ReadingError> {
        self.write(
            &BOOK_MATCHES,
            &format!("{}:{key}", self.profile_id()),
            &target,
        )
    }
}

impl PresenceMedia {
    pub fn add_local_book(&mut self, path: &Path) {
        self.add_book(&local_book_id(path), None);
    }
}

pub(super) fn local_book_id(path: &Path) -> String {
    book_id(&["local", &remembered_path(path).to_string_lossy()])
}

pub(super) fn book_id(parts: &[&str]) -> String {
    format!(
        "book:{}",
        akaru_market::sha256_hex(format!("{parts:?}").as_bytes())
    )
}

pub fn novel_chapter_item(
    provider: &str,
    novel: &NovelDetails,
    chapter: &NovelChapter,
) -> BookItem {
    BookItem {
        format: BookFormat::Epub,
        key: book_id(&["novel", provider, &novel.id, &chapter.id]),
        title: chapter.title.clone(),
        detail: novel.title.clone(),
        target: None,
        source: BookSource::Chapter {
            provider: provider.to_owned(),
            chapter: chapter.id.clone(),
        },
    }
}

fn validate_novel_groups(provider: &str, novel: &NovelDetails) -> Result<(), ReadingError> {
    let mut known = BTreeSet::new();

    for group in &novel.groups {
        if group.id.trim().is_empty() || group.title.trim().is_empty() {
            return Err(ReadingError::InvalidCategoryGroup {
                provider: provider.to_owned(),
                novel: novel.id.clone(),
                group: group.id.clone(),
            });
        }
        if !known.insert(group.id.as_str()) {
            return Err(ReadingError::DuplicateCategoryGroup {
                provider: provider.to_owned(),
                novel: novel.id.clone(),
                group: group.id.clone(),
            });
        }
    }

    for category in &novel.categories {
        if let Some(group) = category.group.as_deref()
            && !known.contains(group)
        {
            return Err(ReadingError::UnknownCategoryGroup {
                provider: provider.to_owned(),
                novel: novel.id.clone(),
                category: category.id.clone(),
                group: group.to_owned(),
            });
        }
    }

    Ok(())
}

fn chapter_epub(book: &Book) -> Result<Vec<u8>, ReadingError> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let mut body = String::new();
    let options = SimpleFileOptions::default();
    let title = escape_xml(&book.title);

    archive.start_file("mimetype", options)?;
    archive
        .write_all(b"application/epub+zip")
        .map_err(ReadingError::EpubWrite)?;

    let mut image_manifest = String::new();
    let mut image_number = 0;

    for block in book.blocks() {
        let tag = match block.kind {
            BookBlockKind::Heading => "h2",
            BookBlockKind::Quote => "blockquote",
            BookBlockKind::ListItem => "li",
            BookBlockKind::Paragraph => "p",
            BookBlockKind::Image => {
                if let Some(bytes) = block.image.as_ref().and_then(|name| book.images.get(name))
                    && let Some((kind, extension)) = image_format(bytes)
                {
                    image_number += 1;

                    let id = format!("image-{image_number}");
                    let name = format!("{id}.{extension}");
                    let alt = escape_xml(&block.text);

                    archive.start_file(&name, options)?;
                    archive.write_all(bytes).map_err(ReadingError::EpubWrite)?;
                    image_manifest.push_str(&format!(
                        r#"<item id="{id}" href="{name}" media-type="{kind}"/>"#
                    ));
                    body.push_str(&format!(r#"<img src="{name}" alt="{alt}"/>"#));
                }

                continue;
            }
        };

        if tag == "li" {
            body.push_str(&format!("<ul><li>{}</li></ul>", block.xhtml));
        } else {
            body.push_str(&format!("<{tag}>{}</{tag}>", block.xhtml));
        }
    }

    for (name, data) in [
        ("META-INF/container.xml", r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="package.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned()),
        ("package.opf", format!(r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:akaru:chapter</dc:identifier><dc:title>{title}</dc:title><dc:language>und</dc:language></metadata><manifest><item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>{image_manifest}</manifest><spine><itemref idref="chapter"/></spine></package>"#)),
        ("chapter.xhtml", format!(r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>{title}</title></head><body>{body}</body></html>"#)),
        ("nav.xhtml", format!(r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>{title}</title></head><body><nav epub:type="toc"><ol><li><a href="chapter.xhtml">{title}</a></li></ol></nav></body></html>"#)),
    ] {
        archive.start_file(name, options)?;
        archive.write_all(data.as_bytes()).map_err(ReadingError::EpubWrite)?;
    }

    Ok(archive.finish()?.into_inner())
}

fn image_format(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("image/png", "png"))
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some(("image/jpeg", "jpg"))
    } else if bytes.starts_with(b"GIF") {
        Some(("image/gif", "gif"))
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

pub(super) fn completed_books(
    read: &akaru_store::ReadTransaction,
    prefix: &str,
    end: &str,
) -> Result<u32, akaru_store::StoreError> {
    let mut count = 0u32;

    if let Some(table) = read.open_if_exists(&BOOK_POSITIONS)? {
        for row in table.range(prefix..end)? {
            if row?.1.complete {
                count = count.saturating_add(1);
            }
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, fs, path::PathBuf};

    use akaru_downloads::SourceAuth;
    use tempfile::tempdir;

    use super::{App, Book, ReadingError, ReadingFile, chapter_epub, novel_chapter_item};
    use crate::MangaMatch;

    async fn install_novel_script(app: &App, script: &str) -> String {
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/extensions/novels");
        let folder = tempdir().unwrap();

        fs::create_dir(folder.path().join("assets")).unwrap();
        fs::copy(
            fixture.join("manifest.json"),
            folder.path().join("manifest.json"),
        )
        .unwrap();
        fs::copy(
            fixture.join("assets/catalog.json"),
            folder.path().join("assets/catalog.json"),
        )
        .unwrap();
        fs::copy(
            fixture.join("assets/chapter.html"),
            folder.path().join("assets/chapter.html"),
        )
        .unwrap();
        fs::write(folder.path().join("provider.js"), script).unwrap();

        let profile = app.extensions().unwrap();
        let consent = profile
            .prepare_folder(folder.path().to_owned())
            .await
            .unwrap();
        let id = consent.entry().id.clone();

        profile.approve(consent).unwrap();
        id
    }

    #[tokio::test]
    async fn novel_validates_and_orders_category_groups() {
        let app = App::synthetic().unwrap();
        let user = app.create_profile("Groups".into(), None).await.unwrap();

        app.switch_profile(user.id, None).await.unwrap();

        let script = r#"
class Provider {
    listNovels() { return [{ id: "grouped", title: "Grouped" }]; }
    search({ query }) { return this.listNovels(); }
    findNovel(id) {
        if (id === "grouped") {
            return {
                id, title: "Grouped",
                groups: [
                    { id: "side", title: "Side stories", order: 2 },
                    { id: "main", title: "Main story", order: 1 },
                    { id: "tail", title: "Tail" }
                ],
                categories: [
                    { id: "arc", title: "Arc 1", group: "main", order: 1 },
                    { id: "extra", title: "Extra", group: "side", order: 2 },
                    { id: "mixed", title: "Mixed", order: 3 }
                ]
            };
        }
        if (id === "unknown") {
            return {
                id, title: "Unknown",
                groups: [{ id: "main", title: "Main story", order: 1 }],
                categories: [{ id: "arc", title: "Arc 1", group: "missing" }]
            };
        }
        if (id === "duplicate") {
            return {
                id, title: "Duplicate",
                groups: [
                    { id: "main", title: "Main" },
                    { id: "main", title: "Other" }
                ],
                categories: []
            };
        }
        if (id === "blank") {
            return {
                id, title: "Blank",
                groups: [{ id: "main", title: "   " }],
                categories: []
            };
        }
        return { id, title: "Ungrouped", categories: [{ id: "arc", title: "Arc 1" }] };
    }
    findChapters(id) { return [{ id: id + "-1", title: "One", number: 1, category: "arc" }]; }
    findChapterContent(id) { return "<p>Text</p>"; }
}
"#;
        let provider = install_novel_script(&app, script).await;

        let (grouped, _) = app.novel(&provider, "grouped").await.unwrap();

        assert_eq!(
            grouped
                .groups
                .iter()
                .map(|g| g.id.as_str())
                .collect::<Vec<_>>(),
            ["main", "side", "tail"]
        );
        assert_eq!(grouped.categories[0].group.as_deref(), Some("main"));
        assert_eq!(grouped.categories[2].group, None);

        let (ungrouped, _) = app.novel(&provider, "ungrouped").await.unwrap();

        assert!(ungrouped.groups.is_empty());

        assert!(matches!(
            app.novel(&provider, "unknown").await,
            Err(ReadingError::UnknownCategoryGroup { category, group, .. })
                if category == "arc" && group == "missing"
        ));
        assert!(matches!(
            app.novel(&provider, "duplicate").await,
            Err(ReadingError::DuplicateCategoryGroup { group, .. }) if group == "main"
        ));
        assert!(matches!(
            app.novel(&provider, "blank").await,
            Err(ReadingError::InvalidCategoryGroup { group, .. }) if group == "main"
        ));
    }

    #[tokio::test]
    async fn offline_mode_keeps_reading_away_from_its_sources() {
        let app = App::synthetic().unwrap();
        let user = app.create_profile("Offline".into(), None).await.unwrap();

        app.switch_profile(user.id, None).await.unwrap();

        let script = r#"
class Provider {
    listNovels() { return [{ id: "harbour", title: "Harbour" }]; }
    search({ query }) { return this.listNovels(); }
    findNovel(id) { return { id, title: "Harbour", categories: [] }; }
    findChapters(id) { return [{ id: "one", title: "One", number: 1 }]; }
    findChapterContent(id) { return "<p>The tide turned.</p>"; }
}
"#;
        let provider = install_novel_script(&app, script).await;
        let (novel, chapters) = app.novel(&provider, "harbour").await.unwrap();

        let chapter = novel_chapter_item(&provider, &novel, &chapters[0]);

        assert!(app.open_book(&chapter).await.is_ok());

        app.set_offline_mode(true).unwrap();

        let matched = MangaMatch {
            provider: provider.clone(),
            title: "harbour".into(),
        };
        let file = ReadingFile {
            url: "http://127.0.0.1:9/book.epub".parse().unwrap(),
            headers: BTreeMap::new(),
            auth: SourceAuth::Anonymous,
        };

        let refusals = [
            app.list_novels(&provider).await.err(),
            app.search_novels(&provider, "harbour".into()).await.err(),
            app.novel(&provider, "harbour").await.err(),
            app.open_book(&chapter).await.err(),
            app.book_download_request(chapter.clone()).await.err(),
            app.manga_chapters(&matched).await.err(),
            app.open_remote_book(file).await.err(),
        ];

        for refusal in refusals {
            assert!(
                refusal.as_ref().is_some_and(ReadingError::is_offline),
                "{refusal:?}"
            );
        }

        app.set_offline_mode(false).unwrap();

        assert!(app.novel(&provider, "harbour").await.is_ok());
    }

    #[tokio::test]
    async fn novel_category_is_local_to_profile_provider_and_work() {
        let app = App::synthetic().unwrap();
        let first = app.create_profile("First".into(), None).await.unwrap();
        let second = app.create_profile("Second".into(), None).await.unwrap();

        app.switch_profile(first.id, None).await.unwrap();

        let reading = app.reading_profile().unwrap();

        reading.remember_novel_category("a", "1", "part").unwrap();

        assert_eq!(
            reading.novel_category("a", "1").unwrap().as_deref(),
            Some("part")
        );
        assert_eq!(reading.novel_category("b", "1").unwrap(), None);
        assert_eq!(reading.novel_category("a", "2").unwrap(), None);

        app.switch_profile(second.id, None).await.unwrap();

        assert_eq!(
            app.reading_profile()
                .unwrap()
                .novel_category("a", "1")
                .unwrap(),
            None
        );
    }

    #[test]
    fn exported_web_chapter_keeps_inline_emphasis() {
        let chapter = Book::from_html(
            "The departure".into(),
            "<h1>The departure</h1><p>The tide <em>turned</em>.</p>",
        )
        .unwrap();
        let epub = chapter_epub(&chapter).unwrap();
        let downloaded = Book::from_bytes(&epub).unwrap();

        assert_eq!(downloaded.title, chapter.title);
        assert!(downloaded.spine[0].blocks[1].markdown.contains("*turned*"));
    }
}
