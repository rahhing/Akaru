mod lyrics;
mod queue;

use std::{collections::HashSet, sync::Arc};

use futures_util::{StreamExt, stream};
use satra_servers::{
    BrowseQuery, Item, MediaKind, PageRequest, ServerSession, SortBy, collect_music_pages,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub use self::{
    lyrics::{LyricLine, Lyrics},
    queue::{MusicQueue, RepeatMode},
};
use crate::{
    App, ArtworkSet, MediaDuration, MediaError, TitleKey, media::MediaProfile,
    server_catalog::capability,
};

const RECENT_LIMIT: u32 = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MusicTab {
    #[default]
    Artists,
    Albums,
    Playlists,
    Songs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicKind {
    Artist,
    Album,
    Playlist,
    Track,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MusicItem {
    pub key: TitleKey,
    pub kind: MusicKind,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub artwork: ArtworkSet,
    pub year: Option<u32>,
    pub disc: Option<u32>,
    pub track: Option<u32>,
    pub duration: Option<MediaDuration>,
}

impl MusicItem {
    fn from_item(item: Item) -> Option<Self> {
        let kind = match item.kind {
            MediaKind::Artist => MusicKind::Artist,
            MediaKind::Album => MusicKind::Album,
            MediaKind::Playlist => MusicKind::Playlist,
            MediaKind::Track => MusicKind::Track,
            _ => return None,
        };

        Some(Self {
            key: item.key,
            kind,
            title: item.title,
            artist: item.series_title,
            album: item.album_title,
            artwork: item.artwork,
            year: item.year,
            disc: item.season,
            track: item.episode,
            duration: item.duration.map(|duration| {
                MediaDuration::from_millis(duration.as_millis().try_into().unwrap_or(u64::MAX))
            }),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MusicHome {
    pub recently_played: Vec<MusicItem>,
    pub recently_added: Vec<MusicItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MusicDetail {
    pub item: MusicItem,
    pub albums: Vec<MusicItem>,
    pub tracks: Vec<MusicItem>,
}

impl App {
    pub async fn music_home(&self) -> Result<MusicHome, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move {
                owner.restore(&media).await?;

                let sessions = owner
                    .sessions()
                    .into_iter()
                    .filter(|session| session.source.music().is_some());
                let fetches =
                    stream::iter(sessions.map(|session| recent_on_server(session, &owner)))
                        .buffered(4);
                let mut played = Vec::new();
                let mut added = Vec::new();
                let mut first_error = None;
                let mut succeeded = false;

                futures_util::pin_mut!(fetches);

                while let Some(result) = fetches.next().await {
                    match result {
                        Ok((server_played, server_added)) => {
                            succeeded = true;
                            played.extend(server_played);
                            added.extend(server_added);
                        }
                        Err(error) => {
                            first_error.get_or_insert(error);
                        }
                    }
                }

                if let Some(error) = first_error.filter(|_| !succeeded) {
                    return Err(error);
                }

                Ok(MusicHome {
                    recently_played: recent(played, |item| item.last_played.as_deref()),
                    recently_added: recent(added, |item| item.date_added.as_deref()),
                })
            })
            .await
    }

    pub async fn music_items(&self, tab: MusicTab) -> Result<Vec<MusicItem>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move {
                owner.restore(&media).await?;

                let sessions = owner
                    .sessions()
                    .into_iter()
                    .filter(|session| session.source.music().is_some());
                let fetches =
                    stream::iter(sessions.map(|session| items_on_server(session, &owner, tab)))
                        .buffered(4);
                let mut items = Vec::new();
                let mut first_error = None;
                let mut succeeded = false;

                futures_util::pin_mut!(fetches);

                while let Some(result) = fetches.next().await {
                    match result {
                        Ok(server_items) => {
                            succeeded = true;
                            items.extend(server_items);
                        }
                        Err(error) => {
                            first_error.get_or_insert(error);
                        }
                    }
                }

                if let Some(error) = first_error.filter(|_| !succeeded) {
                    return Err(error);
                }

                let mut seen = HashSet::new();

                let mut items = music_items(items)
                    .filter(|item| seen.insert(item.key.clone()))
                    .collect::<Vec<_>>();

                items.sort_by_cached_key(|item| item.title.to_lowercase());
                Ok(items)
            })
            .await
    }

    pub async fn music_detail(
        &self,
        key: TitleKey,
        kind: MusicKind,
    ) -> Result<MusicDetail, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move {
                owner.restore(&media).await?;

                let (session, id) = owner.target(&key)?;
                let music = session
                    .source
                    .music()
                    .ok_or_else(|| capability(&session, "music"))?;
                let browse = session
                    .source
                    .browse()
                    .ok_or_else(|| capability(&session, "music browsing"))?;

                let header = async {
                    let item = match kind {
                        MusicKind::Playlist => music.music_playlist(&id).await?,
                        _ => browse.item(&id).await?,
                    };

                    item.and_then(MusicItem::from_item)
                        .filter(|item| item.kind == kind)
                        .ok_or_else(|| MediaError::UnknownTitle(key.clone()))
                };
                let content = async {
                    match kind {
                        MusicKind::Artist => {
                            tokio::try_join!(music.albums(&id), music.artist_tracks(&id, Some(12)))
                        }
                        MusicKind::Album => Ok((Vec::new(), music.tracks(&id).await?)),
                        MusicKind::Playlist => Ok((
                            Vec::new(),
                            collect_music_pages(|page| browse.playlist_items(&id, page)).await?,
                        )),
                        MusicKind::Track => Ok((Vec::new(), Vec::new())),
                    }
                    .map_err(MediaError::from)
                };

                let (item, (albums, tracks)) = tokio::try_join!(header, content)?;

                owner.ensure_current(&session)?;

                let tracks = track_items(tracks)
                    .map(|mut track| {
                        if kind == MusicKind::Album {
                            track.album.get_or_insert_with(|| item.title.clone());

                            if track.artist.is_none() {
                                track.artist.clone_from(&item.artist);
                            }
                            if track.artwork.poster.is_none() {
                                track.artwork.poster.clone_from(&item.artwork.poster);
                            }
                        }

                        track
                    })
                    .collect();

                Ok(MusicDetail {
                    item,
                    albums: music_items(albums)
                        .filter(|item| item.kind == MusicKind::Album)
                        .collect(),
                    tracks,
                })
            })
            .await
    }

    pub async fn music_artist_tracks(&self, key: TitleKey) -> Result<Vec<MusicItem>, MediaError> {
        self.music_tracks_for(key, true).await
    }

    pub async fn music_instant_mix(&self, key: TitleKey) -> Result<Vec<MusicItem>, MediaError> {
        self.music_tracks_for(key, false).await
    }

    async fn music_tracks_for(
        &self,
        key: TitleKey,
        artist: bool,
    ) -> Result<Vec<MusicItem>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move {
                owner.restore(&media).await?;

                let (session, id) = owner.target(&key)?;
                let music = session
                    .source
                    .music()
                    .ok_or_else(|| capability(&session, "music"))?;

                let tracks = if artist {
                    music.artist_tracks(&id, None).await?
                } else {
                    music.instant_mix(&id).await?
                };

                owner.ensure_current(&session)?;
                Ok(track_items(tracks).collect())
            })
            .await
    }

    pub async fn music_lyrics(&self, key: TitleKey) -> Result<Option<Lyrics>, MediaError> {
        let (media, profile) = self.media_profile()?;
        let owner = profile.clone();

        profile
            .run(async move {
                owner.restore(&media).await?;

                let (session, id) = owner.target(&key)?;
                let music = session
                    .source
                    .music()
                    .ok_or_else(|| capability(&session, "music"))?;

                let lyrics = music.lyrics(&id).await?;

                owner.ensure_current(&session)?;
                Ok(lyrics
                    .map(|text| Lyrics::parse(&text))
                    .filter(|lyrics| !lyrics.lines().is_empty()))
            })
            .await
    }
}

fn music_items(items: Vec<Item>) -> impl Iterator<Item = MusicItem> {
    items.into_iter().filter_map(MusicItem::from_item)
}

fn track_items(items: Vec<Item>) -> impl Iterator<Item = MusicItem> {
    music_items(items).filter(|item| item.kind == MusicKind::Track)
}

async fn items_on_server(
    session: Arc<ServerSession>,
    owner: &MediaProfile,
    tab: MusicTab,
) -> Result<Vec<Item>, MediaError> {
    let music = session
        .source
        .music()
        .ok_or_else(|| capability(&session, "music"))?;
    let browse = session
        .source
        .browse()
        .ok_or_else(|| capability(&session, "music browsing"))?;

    let kind = match tab {
        MusicTab::Artists => Some(MediaKind::Artist),
        MusicTab::Albums => Some(MediaKind::Album),
        MusicTab::Songs => Some(MediaKind::Track),
        MusicTab::Playlists => None,
    };
    let mut items = Vec::new();

    if let Some(kind) = kind {
        for library in browse
            .libraries()
            .await?
            .into_iter()
            .filter(|library| library.kind == MediaKind::Artist)
        {
            items.extend(
                collect_music_pages(|page| {
                    let query = BrowseQuery {
                        page,
                        kind: Some(kind),
                        sort: Some(SortBy::Name),
                        ..BrowseQuery::default()
                    };

                    let id = &library.id;

                    async move { browse.library_items(id, &query).await }
                })
                .await?,
            );
        }
    } else {
        items = collect_music_pages(|page| music.music_playlists(page)).await?;
    }

    owner.ensure_current(&session)?;
    Ok(items)
}

async fn recent_on_server(
    session: Arc<ServerSession>,
    owner: &MediaProfile,
) -> Result<(Vec<Item>, Vec<Item>), MediaError> {
    let browse = session
        .source
        .browse()
        .ok_or_else(|| capability(&session, "music browsing"))?;
    let page = PageRequest {
        offset: 0,
        limit: RECENT_LIMIT,
    };
    let played_query = BrowseQuery {
        page,
        kind: Some(MediaKind::Track),
        watched: Some(true),
        sort: Some(SortBy::LastPlayed),
        descending: true,
        ..BrowseQuery::default()
    };
    let added_query = BrowseQuery {
        page,
        kind: Some(MediaKind::Album),
        sort: Some(SortBy::DateAdded),
        descending: true,
        ..BrowseQuery::default()
    };
    let mut played = Vec::new();
    let mut added = Vec::new();

    for library in browse
        .libraries()
        .await?
        .into_iter()
        .filter(|library| library.kind == MediaKind::Artist)
    {
        let (library_played, library_added) = tokio::try_join!(
            browse.library_items(&library.id, &played_query),
            browse.library_items(&library.id, &added_query),
        )?;

        played.extend(
            library_played
                .items
                .into_iter()
                .filter(|item| item.last_played.is_some()),
        );
        added.extend(library_added.items);
    }

    owner.ensure_current(&session)?;
    Ok((played, added))
}

fn recent(mut items: Vec<Item>, field: impl Fn(&Item) -> Option<&str>) -> Vec<MusicItem> {
    let mut seen = HashSet::new();

    items.sort_by_cached_key(|item| {
        std::cmp::Reverse(field(item).and_then(|date| {
            date.parse::<i64>().ok().or_else(|| {
                OffsetDateTime::parse(date, &Rfc3339)
                    .ok()
                    .map(OffsetDateTime::unix_timestamp)
            })
        }))
    });

    music_items(items)
        .filter(|item| seen.insert(item.key.clone()))
        .take(RECENT_LIMIT as usize)
        .collect()
}
