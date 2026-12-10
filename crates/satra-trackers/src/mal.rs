use std::collections::BTreeSet;

use futures_util::future::BoxFuture;
use satra_types::MalId;
use serde::{Deserialize, Serialize};

use crate::{
    TrackerClient, TrackerError, TrackerService,
    transport::{RequestBody, check_status, decode},
};

satra_types::stable_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ListStatus {
        Watching = "watching",
        Completed = "completed",
        OnHold = "on_hold",
        Dropped = "dropped",
        PlanToWatch = "plan_to_watch",
    }
}

impl ListStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Watching => "watching",
            Self::Completed => "completed",
            Self::OnHold => "on_hold",
            Self::Dropped => "dropped",
            Self::PlanToWatch => "plan_to_watch",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ListEntry {
    pub id: MalId,
    pub title: String,
    pub episode_count: Option<u32>,
    pub status: ListStatus,
    pub progress: u32,
    pub score: u8,
    pub rewatching: bool,
    pub rewatch_count: u32,
    pub updated_at: Option<String>,
    pub start_date: Option<String>,
    pub finish_date: Option<String>,
    pub tags: Vec<String>,
    pub comments: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListPage {
    pub entries: Vec<ListEntry>,
    pub next_offset: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListPatch {
    pub status: Option<ListStatus>,
    pub progress: Option<u32>,
    pub score: Option<u8>,
    pub rewatching: Option<bool>,
    pub rewatch_count: Option<u32>,
    pub start_date: Option<String>,
    pub finish_date: Option<String>,
    pub tags: Option<Vec<String>>,
    pub comments: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct MalProgress {
    pub id: MalId,
    pub episode: Option<u32>,
    pub mapped_progress: Option<u32>,
    pub movie: bool,
}

impl MalProgress {
    pub fn claimed(self) -> Option<u32> {
        (if self.movie {
            Some(1)
        } else {
            self.mapped_progress.or(self.episode)
        })
        .filter(|progress| *progress > 0)
    }
}

pub trait SeriesProgressTracker: Send + Sync {
    fn series_entry_id(&self, target: &MalProgress) -> MalId;

    fn series_progress(&self, target: &MalProgress) -> Option<u32>;

    fn mark_progress(
        &self,
        target: MalProgress,
        watched: bool,
    ) -> BoxFuture<'_, Result<(), TrackerError>>;
}

#[derive(Clone)]
pub struct MalTracker {
    client: TrackerClient,
}

impl MalTracker {
    pub fn new(client: TrackerClient) -> Result<Self, TrackerError> {
        if client.service() != TrackerService::Mal {
            return Err(TrackerError::Unsupported(client.service()));
        }

        Ok(Self { client })
    }

    pub fn client(&self) -> &TrackerClient {
        &self.client
    }

    pub async fn list_page(&self, offset: u32, limit: u16) -> Result<ListPage, TrackerError> {
        let limit = limit.clamp(1, 1000).to_string();
        let response = self
            .client
            .request(
                "GET",
                "users/@me/animelist",
                &[
                    ("fields", "list_status,num_episodes"),
                    ("limit", &limit),
                    ("offset", &offset.to_string()),
                ],
                RequestBody::Empty,
            )
            .await?;
        let page: PageWire = decode(&check_status(response)?)?;
        let next_offset = match (page.paging.next, page.data.len()) {
            (Some(_), 0) => return Err(TrackerError::ListPagination),
            (Some(_), count) => Some(
                offset
                    .checked_add(count as u32)
                    .ok_or(TrackerError::ListPagination)?,
            ),
            (None, _) => None,
        };

        Ok(ListPage {
            entries: page
                .data
                .into_iter()
                .map(|item| item.node.entry(item.list_status))
                .collect(),
            next_offset,
        })
    }

    pub async fn pull_list(&self) -> Result<Vec<ListEntry>, TrackerError> {
        let mut offset = 0;
        let mut list = Vec::new();
        let mut seen = BTreeSet::new();
        let epoch = self.client.auth_epoch();

        loop {
            self.client.ensure_epoch(epoch)?;

            let page = self.list_page(offset, 1000).await?;
            let next_offset = page.next_offset;

            let previous_size = list.len();

            list.extend(
                page.entries
                    .into_iter()
                    .filter(|entry| seen.insert(entry.id)),
            );

            match next_offset {
                Some(next) if list.len() > previous_size => offset = next,
                Some(_) => return Err(TrackerError::ListPagination),
                None => return Ok(list),
            }
        }
    }

    pub async fn list_entry(&self, id: MalId) -> Result<Option<ListEntry>, TrackerError> {
        let response = self
            .client
            .request(
                "GET",
                &format!("anime/{id}"),
                &[("fields", "num_episodes,my_list_status")],
                RequestBody::Empty,
            )
            .await?;

        if response.status == 404 {
            return Ok(None);
        }

        let snapshot: DetailWire = decode(&check_status(response)?)?;

        Ok(snapshot.status.map(|status| snapshot.node.entry(status)))
    }

    pub async fn update_list(&self, id: MalId, patch: ListPatch) -> Result<(), TrackerError> {
        let epoch = self.client.auth_epoch();
        let _guard = self.client.mal_writes().lock().await;

        self.client.ensure_epoch(epoch)?;
        self.save(id, patch).await
    }

    pub async fn remove_from_list(&self, id: MalId) -> Result<(), TrackerError> {
        let epoch = self.client.auth_epoch();
        let _guard = self.client.mal_writes().lock().await;

        self.client.ensure_epoch(epoch)?;

        let response = self
            .client
            .request(
                "DELETE",
                &format!("anime/{id}/my_list_status"),
                &[],
                RequestBody::Empty,
            )
            .await?;

        if response.status != 404 {
            check_status(response)?;
        }

        Ok(())
    }

    async fn save(&self, id: MalId, patch: ListPatch) -> Result<(), TrackerError> {
        let fields = patch.form_fields();

        if fields.is_empty() {
            return Ok(());
        }

        let response = self
            .client
            .request(
                "PUT",
                &format!("anime/{id}/my_list_status"),
                &[],
                RequestBody::Form(fields),
            )
            .await?;

        check_status(response)?;

        Ok(())
    }

    async fn progress(&self, target: MalProgress, watched: bool) -> Result<(), TrackerError> {
        if watched && target.claimed().is_none() {
            return Ok(());
        }

        let epoch = self.client.auth_epoch();
        let _guard = self.client.mal_writes().lock().await;

        self.client.ensure_epoch(epoch)?;

        let response = self
            .client
            .request(
                "GET",
                &format!("anime/{}", target.id),
                &[("fields", "num_episodes,my_list_status")],
                RequestBody::Empty,
            )
            .await?;
        let (total, status) = if response.status == 404 {
            (None, None)
        } else {
            let details: DetailWire = decode(&check_status(response)?)?;
            let total = details
                .node
                .num_episodes
                .filter(|count| *count > 0 && target.mapped_progress.is_some());
            (total, details.status)
        };

        self.client.ensure_epoch(epoch)?;

        let patch = match target.claimed().filter(|_| watched) {
            Some(progress) => watched_patch(target, progress, total, status.as_ref()),
            None => {
                let Some(status) = status.filter(|status| {
                    status.progress > 0
                        && (status.status != ListStatus::Completed || status.rewatching)
                }) else {
                    return Ok(());
                };

                ListPatch {
                    status: (!status.rewatching).then_some(ListStatus::Watching),
                    progress: Some(0),
                    rewatching: status.rewatching.then_some(true),
                    ..ListPatch::default()
                }
            }
        };

        self.save(target.id, patch).await
    }
}

impl SeriesProgressTracker for MalTracker {
    fn series_entry_id(&self, target: &MalProgress) -> MalId {
        target.id
    }

    fn series_progress(&self, target: &MalProgress) -> Option<u32> {
        target.claimed()
    }

    fn mark_progress(
        &self,
        target: MalProgress,
        watched: bool,
    ) -> BoxFuture<'_, Result<(), TrackerError>> {
        Box::pin(self.progress(target, watched))
    }
}

fn watched_patch(
    target: MalProgress,
    progress: u32,
    total: Option<u32>,
    status: Option<&StatusWire>,
) -> ListPatch {
    let count = progress.min(total.unwrap_or(progress));
    let completed = target.movie || total.is_some_and(|total| count >= total);
    let status_completed = status.is_some_and(|status| status.status == ListStatus::Completed);
    let already_rewatching = status.is_some_and(|status| status.rewatching);

    if completed
        && status_completed
        && !already_rewatching
        && status.is_some_and(|status| status.progress >= count)
    {
        return ListPatch::default();
    }
    if !completed
        && (!status_completed || already_rewatching)
        && status.is_some_and(|status| status.progress >= count)
    {
        return ListPatch::default();
    }

    let rewatching = !completed && (status_completed || already_rewatching);
    let rewatch_count = status
        .filter(|status| completed && status.rewatching)
        .map(|status| status.rewatch_count.saturating_add(1));

    ListPatch {
        status: (!rewatching).then_some(if completed {
            ListStatus::Completed
        } else {
            ListStatus::Watching
        }),
        progress: Some(count),
        rewatching: if rewatching {
            Some(true)
        } else {
            rewatch_count.map(|_| false)
        },
        rewatch_count,
        ..ListPatch::default()
    }
}

impl ListPatch {
    fn form_fields(self) -> Vec<(String, String)> {
        [
            (
                "status",
                self.status.map(|status| status.as_str().to_owned()),
            ),
            (
                "num_watched_episodes",
                self.progress.map(|value| value.to_string()),
            ),
            ("score", self.score.map(|value| value.min(10).to_string())),
            (
                "is_rewatching",
                self.rewatching.map(|value| value.to_string()),
            ),
            (
                "num_times_rewatched",
                self.rewatch_count.map(|value| value.to_string()),
            ),
            ("start_date", self.start_date),
            ("finish_date", self.finish_date),
            ("tags", self.tags.map(|tags| tags.join(","))),
            ("comments", self.comments),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key.to_owned(), value)))
        .collect()
    }
}

#[derive(Deserialize)]
struct PageWire {
    data: Vec<ListWire>,
    paging: Paging,
}

#[derive(Deserialize)]
struct Paging {
    next: Option<String>,
}

#[derive(Deserialize)]
struct ListWire {
    node: NodeWire,
    list_status: StatusWire,
}

#[derive(Deserialize)]
struct DetailWire {
    #[serde(flatten)]
    node: NodeWire,
    #[serde(rename = "my_list_status")]
    status: Option<StatusWire>,
}

#[derive(Deserialize)]
struct NodeWire {
    id: MalId,
    #[serde(default)]
    title: String,
    num_episodes: Option<u32>,
}

impl NodeWire {
    fn entry(self, status: StatusWire) -> ListEntry {
        ListEntry {
            id: self.id,
            title: self.title,
            episode_count: self.num_episodes.filter(|count| *count > 0),
            status: status.status,
            progress: status.progress,
            score: status.score,
            rewatching: status.rewatching,
            rewatch_count: status.rewatch_count,
            updated_at: status.updated_at,
            start_date: status.start_date,
            finish_date: status.finish_date,
            tags: status.tags,
            comments: status.comments,
        }
    }
}

#[derive(Deserialize)]
struct StatusWire {
    status: ListStatus,
    #[serde(
        default,
        rename = "num_episodes_watched",
        alias = "num_watched_episodes"
    )]
    progress: u32,
    #[serde(default)]
    score: u8,
    #[serde(default, rename = "is_rewatching")]
    rewatching: bool,
    #[serde(default, rename = "num_times_rewatched")]
    rewatch_count: u32,
    updated_at: Option<String>,
    start_date: Option<String>,
    finish_date: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    comments: Option<String>,
}
