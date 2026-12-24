use std::collections::BTreeMap;

use akaru_downloads::{SourceAuth, extension_from_url};
use akaru_net::{AddressPolicy, ClientProfile, FetchRequest, RedirectMode, ScopedClient};
use akaru_secrets::{SecretId, SecretValue};
use akaru_servers::{BrowseQuery, MediaKind, PageRequest, SortBy};
use akaru_store::{Record, TableSpec};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{
    BookFormat, BookItem, BookSource, ReadingError, ReadingFile,
    books::book_id,
    epub::{node_text, parse_xml},
};
use crate::{App, MediaError, ProfileId, ServerId, ServerItemId, context::ProfilePreference};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct OpdsCatalog {
    pub id: Uuid,
    pub name: String,
    pub url: Url,
    pub authenticated: bool,
}

#[derive(Default, Deserialize, Serialize)]
struct OpdsCatalogs(Vec<OpdsCatalog>);

impl Record for OpdsCatalogs {}

impl ProfilePreference for OpdsCatalogs {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("opds_catalogs");
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpdsLink {
    pub title: String,
    pub url: Url,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpdsPublication {
    pub format: BookFormat,
    pub title: String,
    pub author: String,
    pub url: Url,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsFeed {
    pub title: String,
    pub publications: Vec<OpdsPublication>,
    pub navigation: Vec<OpdsLink>,
    pub next: Option<Url>,
}

impl App {
    pub fn opds_catalogs(&self) -> Result<Vec<OpdsCatalog>, ReadingError> {
        let catalogs: OpdsCatalogs = self.preference()?;

        Ok(catalogs.0)
    }

    pub async fn add_opds_catalog(
        &self,
        name: String,
        url: String,
        username: String,
        password: Zeroizing<String>,
    ) -> Result<OpdsCatalog, ReadingError> {
        let _switch = self.profile_switch.lock().await;
        let profile = self.reading_profile()?.profile_id().clone();
        let media = self.media.as_ref().ok_or(MediaError::Synthetic)?;
        let url = super::http_url(&url)
            .filter(|url| url.query().is_none())
            .ok_or(ReadingError::OpdsUrl)?;
        let id = Uuid::new_v4();
        let authenticated = !username.is_empty() || !password.is_empty();
        let name = name.trim();

        let entry = OpdsCatalog {
            id,
            name: if name.is_empty() {
                url.host_str().unwrap_or_default().into()
            } else {
                name.into()
            },
            url,
            authenticated,
        };
        let secret = opds_secret(&profile, id)?;
        let mut catalogs = self.opds_catalogs()?;

        if authenticated {
            if username.contains([':', '\r', '\n']) {
                return Err(ReadingError::OpdsUsername);
            }

            let credentials = Zeroizing::new(format!("{username}:{}", password.as_str()));
            let token = Zeroizing::new(STANDARD.encode(credentials.as_bytes()));

            media
                .secrets()
                .set(&secret, &SecretValue::new(token.as_bytes().to_vec()))?;
        }

        catalogs.push(entry.clone());

        if let Err(error) = self.write_opds_catalogs(&profile, catalogs) {
            if authenticated {
                let _cleaned = media.secrets().delete(&secret);
            }

            return Err(error);
        }

        Ok(entry)
    }

    pub async fn remove_opds_catalog(&self, id: Uuid) -> Result<(), ReadingError> {
        let _switch = self.profile_switch.lock().await;
        let profile = self.reading_profile()?.profile_id().clone();
        let mut catalogs = self.opds_catalogs()?;

        let Some(index) = catalogs.iter().position(|catalog| catalog.id == id) else {
            return Err(ReadingError::OpdsCatalogMissing);
        };
        let removed = catalogs.remove(index);

        self.write_opds_catalogs(&profile, catalogs)?;

        if removed.authenticated {
            let media = self.media.as_ref().ok_or(MediaError::Synthetic)?;

            media.secrets().delete(&opds_secret(&profile, id)?)?;
        }

        Ok(())
    }

    pub(crate) fn forget_opds_catalogs(&self, profile: &ProfileId) -> Result<(), ReadingError> {
        if let Some(media) = &self.media {
            for catalog in self.opds_catalogs()? {
                media.secrets().delete(&opds_secret(profile, catalog.id)?)?;
            }
        }

        self.write_opds_catalogs(profile, Vec::new())
    }

    pub(crate) fn write_opds_catalogs(
        &self,
        profile: &ProfileId,
        catalogs: Vec<OpdsCatalog>,
    ) -> Result<(), ReadingError> {
        Ok(self.scope.store().save(
            &OpdsCatalogs::TABLE,
            profile.as_str(),
            &OpdsCatalogs(catalogs),
        )?)
    }

    pub async fn opds_feed(
        &self,
        id: Uuid,
        page: Option<Url>,
    ) -> Result<(OpdsFeed, Vec<BookItem>), ReadingError> {
        self.ensure_reading_online()?;

        let profile = self.reading_profile()?.profile_id().clone();
        let catalog = self
            .opds_catalogs()?
            .into_iter()
            .find(|catalog| catalog.id == id)
            .ok_or(ReadingError::OpdsCatalogMissing)?;
        let url = page.unwrap_or_else(|| catalog.url.clone());
        let client = ScopedClient::new(ClientProfile {
            address_policy: AddressPolicy::AllowPrivate,
            ..ClientProfile::default()
        })?;

        let headers = if catalog.authenticated {
            let credential = opds_secret(&profile, id)?;

            self.opds_headers(&credential)?
        } else {
            Vec::new()
        };

        if url.origin() != catalog.url.origin() {
            return Err(ReadingError::OpdsOrigin);
        }

        let (url, bytes) = fetch_opds(&client, url, headers).await?;

        let feed = parse_opds(&bytes, &url)?;
        let origin = catalog.url.origin().ascii_serialization();
        let auth = if catalog.authenticated {
            SourceAuth::Opds {
                secret: opds_secret(&profile, id)?.as_str().to_owned(),
                origin,
            }
        } else {
            SourceAuth::Anonymous
        };

        let books = feed
            .publications
            .iter()
            .map(|listing| BookItem {
                format: listing.format,
                key: book_id(&["opds", &id.to_string(), listing.url.as_str()]),
                title: listing.title.clone(),
                detail: listing.author.clone(),
                target: None,
                source: BookSource::Remote(ReadingFile {
                    url: listing.url.clone(),
                    headers: BTreeMap::new(),
                    auth: auth.clone(),
                }),
            })
            .collect();

        Ok((feed, books))
    }

    pub(super) fn opds_headers(
        &self,
        id: &SecretId,
    ) -> Result<Vec<(String, String)>, ReadingError> {
        let media = self.media.as_ref().ok_or(MediaError::Synthetic)?;

        opds_headers(media.secrets().as_ref(), id)
    }

    pub async fn server_books(&self) -> Result<Vec<BookItem>, ReadingError> {
        let (media, profile) = self.media_profile()?;
        let mut output = Vec::new();

        profile.restore(&media).await?;

        for summary in profile.summaries() {
            let Ok(session) = profile.session(&summary.id) else {
                continue;
            };

            if session.source.books().is_none() {
                continue;
            }

            let Some(browse) = session.source.browse() else {
                continue;
            };

            let Ok(libraries) = browse.libraries().await else {
                continue;
            };

            for library in libraries
                .into_iter()
                .filter(|library| library.kind == MediaKind::Book)
            {
                let mut offset = 0;
                let limit = 100;

                loop {
                    let page = browse
                        .library_items(
                            &library.id,
                            &BrowseQuery {
                                page: PageRequest { offset, limit },
                                kind: Some(MediaKind::Book),
                                sort: Some(SortBy::Name),
                                ..BrowseQuery::default()
                            },
                        )
                        .await?;
                    let count = page.items.len() as u32;

                    output.extend(page.items.into_iter().map(|item| BookItem {
                        format: BookFormat::Epub,
                        key: book_id(&["server", summary.id.as_str(), item.id.as_str()]),
                        title: item.title,
                        detail: item.overview.unwrap_or_else(|| library.name.clone()),
                        target: None,
                        source: BookSource::Server {
                            server: summary.id.clone(),
                            item: item.id,
                        },
                    }));

                    offset = offset.saturating_add(count);

                    if count < limit || page.total.is_some_and(|total| total <= offset) {
                        break;
                    }
                }
            }
        }

        Ok(output)
    }

    pub(super) async fn server_book_file(
        &self,
        server: &ServerId,
        item: &ServerItemId,
    ) -> Result<ReadingFile, ReadingError> {
        let (_, profile) = self.media_profile()?;
        let session = profile.session(server)?;
        let books = session
            .source
            .books()
            .ok_or(ReadingError::BookDownloadUnavailable)?;
        let url = books.book_url(item)?;

        Ok(ReadingFile {
            url,
            headers: BTreeMap::new(),
            auth: SourceAuth::Server(server.clone()),
        })
    }
}

pub(crate) fn opds_headers(
    secrets: &dyn akaru_secrets::SecretStore,
    id: &SecretId,
) -> Result<Vec<(String, String)>, ReadingError> {
    let value = secrets.get(id)?.ok_or(ReadingError::OpdsCredentials)?;
    let value = std::str::from_utf8(value.expose()).map_err(|_| ReadingError::OpdsCredentials)?;

    Ok(vec![("Authorization".into(), format!("Basic {value}"))])
}

fn opds_secret(profile: &ProfileId, id: Uuid) -> Result<SecretId, akaru_secrets::SecretError> {
    SecretId::new(format!("opds/{profile}/{id}"))
}

async fn fetch_opds(
    client: &ScopedClient,
    mut url: Url,
    headers: Vec<(String, String)>,
) -> Result<(Url, Vec<u8>), ReadingError> {
    let origin = url.origin();

    for _ in 0..5 {
        let mut request = FetchRequest::get(url.as_str());

        request.headers = headers.clone();
        request.headers.push((
            "Accept".into(),
            "application/atom+xml, application/opds+json".into(),
        ));
        request.redirect = RedirectMode::Manual;

        let response = client.fetch(request).await?;

        if response.is_success() {
            return Ok((url, response.body.to_vec()));
        }

        if matches!(response.status, 301 | 302 | 303 | 307 | 308)
            && let Some(location) = response
                .headers
                .iter()
                .find_map(|(name, value)| name.eq_ignore_ascii_case("location").then_some(value))
            && let Ok(next) = url.join(location)
            && next.origin() == origin
            && next.username().is_empty()
            && next.password().is_none()
        {
            url = next;
            continue;
        }

        return Err(ReadingError::BookHttp {
            status: response.status,
        });
    }

    Err(ReadingError::OpdsRedirects)
}

pub fn parse_opds(bytes: &[u8], base: &Url) -> Result<OpdsFeed, ReadingError> {
    let xml = std::str::from_utf8(bytes).map_err(ReadingError::OpdsEncoding)?;

    if xml
        .trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('{')
    {
        return parse_json_feed(xml, base);
    }

    let document = parse_xml(xml)?;
    let root = document.root_element();

    if !root.has_tag_name("feed") {
        return Err(ReadingError::OpdsFeed);
    }

    let title = root
        .children()
        .find(|node| node.has_tag_name("title"))
        .map(node_text)
        .unwrap_or_default();
    let mut feed = OpdsFeed {
        title,
        ..OpdsFeed::default()
    };

    for entry in root.children().filter(|node| node.has_tag_name("entry")) {
        let title = entry
            .children()
            .find(|node| node.has_tag_name("title"))
            .map(node_text)
            .unwrap_or_default();
        let author = entry
            .children()
            .find(|node| node.has_tag_name("author"))
            .map(node_text)
            .unwrap_or_default();

        for link in entry.children().filter(|node| node.has_tag_name("link")) {
            let Some(url) = link
                .attribute("href")
                .and_then(|href| opds_href(base, href))
            else {
                continue;
            };
            let kind = link.attribute("type").unwrap_or_default();
            let rel = link.attribute("rel").unwrap_or_default();

            if let Some(format) = acquisition(rel, kind, &url) {
                feed.publications.push(OpdsPublication {
                    format,
                    title: title.clone(),
                    author: author.clone(),
                    url,
                });
                break;
            }

            if kind.contains("atom+xml") && matches!(rel, "" | "subsection" | "alternate") {
                feed.navigation.push(OpdsLink {
                    title: title.clone(),
                    url,
                });
            }
        }
    }

    feed.next = root
        .children()
        .filter(|node| node.has_tag_name("link") && node.attribute("rel") == Some("next"))
        .find_map(|link| {
            link.attribute("href")
                .and_then(|href| opds_href(base, href))
        });

    Ok(feed)
}

fn parse_json_feed(json: &str, base: &Url) -> Result<OpdsFeed, ReadingError> {
    let root: serde_json::Value = serde_json::from_str(json).map_err(ReadingError::OpdsJson)?;
    let mut feed = OpdsFeed {
        title: root["metadata"]["title"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        ..OpdsFeed::default()
    };

    for group in std::iter::once(&root).chain(root["groups"].as_array().into_iter().flatten()) {
        for entry in group["navigation"].as_array().into_iter().flatten() {
            if let Some(url) = entry["href"]
                .as_str()
                .and_then(|href| opds_href(base, href))
            {
                feed.navigation.push(OpdsLink {
                    title: entry["title"].as_str().unwrap_or_default().to_owned(),
                    url,
                });
            }
        }

        for entry in group["publications"].as_array().into_iter().flatten() {
            let author = &entry["metadata"]["author"];
            let author = author
                .as_str()
                .or_else(|| author["name"].as_str())
                .or_else(|| author[0]["name"].as_str());
            let title = entry["metadata"]["title"].as_str().unwrap_or_default();
            let url = entry["links"]
                .as_array()
                .into_iter()
                .flatten()
                .find_map(|link| {
                    let url = opds_href(base, link["href"].as_str()?)?;
                    let kind = link["type"].as_str().unwrap_or_default();
                    let rel = &link["rel"];
                    let rels = rel.as_str().into_iter().chain(
                        rel.as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(serde_json::Value::as_str),
                    );

                    rels.into_iter()
                        .find_map(|rel| acquisition(rel, kind, &url))
                        .map(|format| (url, format))
                });

            if let Some((url, format)) = url {
                feed.publications.push(OpdsPublication {
                    format,
                    title: title.into(),
                    author: author.unwrap_or_default().into(),
                    url,
                });
            }
        }
    }

    feed.next = root["links"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|link| {
            let rel = &link["rel"];

            if rel.as_str() == Some("next")
                || rel
                    .as_array()
                    .is_some_and(|rels| rels.iter().any(|rel| rel == "next"))
            {
                opds_href(base, link["href"].as_str()?)
            } else {
                None
            }
        });

    Ok(feed)
}

fn acquisition(rel: &str, kind: &str, url: &Url) -> Option<BookFormat> {
    if !matches!(
        rel,
        "http://opds-spec.org/acquisition" | "http://opds-spec.org/acquisition/open-access"
    ) {
        return None;
    }

    let extension = extension_from_url(url.as_str(), "");
    let content_type = kind.split(';').next().unwrap_or_default();

    match (content_type, extension.as_str()) {
        ("application/epub+zip", _) | (_, "epub") => Some(BookFormat::Epub),
        ("application/vnd.comicbook+zip" | "application/x-cbz", _) | (_, "cbz") => {
            Some(BookFormat::Comic)
        }
        _ => None,
    }
}

fn opds_href(base: &Url, href: &str) -> Option<Url> {
    let url = base.join(href).ok()?;

    (url.origin() == base.origin() && url.username().is_empty() && url.password().is_none())
        .then_some(url)
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::{OpdsCatalogs, parse_opds};
    use crate::context::ProfilePreference;

    #[test]
    fn the_catalog_table_keeps_its_stored_name() {
        assert_eq!(OpdsCatalogs::TABLE.name(), "opds_catalogs");
    }

    #[test]
    fn resolves_opds_atom_navigation_acquisitions_and_next() {
        let base = Url::parse("https://catalog.example/opds/index").unwrap();
        let feed = parse_opds(br#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Library</title>
            <link rel="next" href="?page=2"/>
            <entry><title>History</title><link rel="subsection" type="application/atom+xml" href="./history"/></entry>
            <entry><title>Star Charts</title><author><name>A. Doe</name></author>
            <link rel="http://opds-spec.org/acquisition/open-access" type="application/epub+zip" href="/files/a"/>
            <link rel="http://opds-spec.org/acquisition" type="application/epub+zip" href="https://elsewhere.example/book.epub"/>
            </entry></feed>"#, &base).unwrap();

        assert_eq!(feed.title, "Library");
        assert_eq!(feed.navigation[0].url.path(), "/opds/history");
        assert_eq!(feed.publications.len(), 1);
        assert_eq!(feed.publications[0].author, "A. Doe");
        assert_eq!(feed.publications[0].url.path(), "/files/a");
        assert_eq!(feed.next.unwrap().query(), Some("page=2"));
    }
}
