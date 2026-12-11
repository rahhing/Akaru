use std::{collections::BTreeMap, sync::Arc, time::Duration};

use akaru_types::{AniListId, Timestamp};
use cynic::{MutationBuilder, OperationBuilder, QueryBuilder};
use tokio::time::Instant;

use crate::{
    Account, AniList, Availability, CollectionSnapshot, EntryPatch, Error, ListDate, ListEntry,
    ListKey, ListScope, MediaKind, OperationId, PlaybackSample, PlaybackSession, ProgressDecision,
    ProgressTarget, ReadingProgress, RefreshReason, RelatedMedia, RequestError, RewatchMode,
    Viewer,
    api::{media_id, missing},
    auth::Token,
    cache::{Mutation, Queued, Receipt, ReceiptValue},
    graphql::{
        CollectionQuery, CollectionVariables, DeleteEntry, DeleteVariables, EntryByMedia,
        EntryVariables, GetViewer, SaveEntry,
    },
};

const COLLECTION_CHUNK_SIZE: i32 = 125;
const MAX_COLLECTION_CHUNKS: i32 = 1_000;
const REPLAY_BATCH: usize = 32;
const FIRST_BACKOFF: Duration = Duration::from_secs(15);
const MAX_BACKOFF: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflict {
    NewerServerEntry,
    MissingServerTimestamp,
    ServerEntryRemoved,
    ServerEntryReplaced,
    ServerEntryExists,
    RewatchConfirmationNeeded,
}

#[derive(Debug)]
pub enum OperationOutcome {
    Applied {
        id: OperationId,
        key: ListKey,
    },
    Conflict {
        id: OperationId,
        key: ListKey,
        reason: Conflict,
    },
    Rejected {
        id: OperationId,
        key: ListKey,
        error: Error,
    },
}

#[derive(Debug, Default)]
pub struct ReplayReport {
    pub operations: Vec<OperationOutcome>,
    pub retry_at: Option<Instant>,
    pub blocked_by: Option<Error>,
    pub more_pending: bool,
}

#[derive(Debug, Default)]
pub struct Maintenance {
    pub recovered: bool,
    pub probe_error: Option<RequestError>,
    pub replay: ReplayReport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackOutcome {
    WaitingForThreshold,
    Unchanged,
    AskRewatch,
    Recorded { operation: Option<OperationId> },
}

#[derive(Clone, Debug)]
pub struct EntryRelations {
    pub key: ListKey,
    pub relations: Vec<RelatedMedia>,
}

#[derive(Default)]
pub(crate) struct ReplaySchedule(BTreeMap<i32, Retry>);

struct Retry {
    next: Instant,
    delay: Duration,
}

impl ReplaySchedule {
    fn retry_at(&self, user: i32) -> Option<Instant> {
        self.0.get(&user).map(|retry| retry.next)
    }

    fn fail(&mut self, user: i32) -> Instant {
        let delay = self
            .0
            .get(&user)
            .map_or(FIRST_BACKOFF, |retry| (retry.delay * 2).min(MAX_BACKOFF));
        let next = Instant::now() + delay;

        self.0.insert(user, Retry { next, delay });

        next
    }

    pub(crate) fn clear(&mut self, user: i32) {
        self.0.remove(&user);
    }
}

impl AniList {
    pub fn snapshot(&self, scope: ListScope, kind: MediaKind) -> Result<CollectionSnapshot, Error> {
        let scope = self.scope(scope)?;

        self.lists.snapshot(&scope, kind)
    }

    pub fn stage_edit(
        &self,
        scope: ListScope,
        key: ListKey,
        patch: EntryPatch,
        occurred_at: Timestamp,
    ) -> Result<Option<OperationId>, Error> {
        self.modify(scope, key, occurred_at, |_| {
            (Some(Mutation::Edit(Box::new(patch))), ())
        })
        .map(|(id, ())| id)
    }

    pub fn stage_delete(
        &self,
        scope: ListScope,
        key: ListKey,
        occurred_at: Timestamp,
    ) -> Result<Option<OperationId>, Error> {
        self.modify(scope, key, occurred_at, |_| (Some(Mutation::Delete), ()))
            .map(|(id, ())| id)
    }

    pub fn playback_sample(
        &self,
        scope: ListScope,
        session: &mut PlaybackSession,
        sample: PlaybackSample,
        occurred_at: Timestamp,
        rewatch: RewatchMode,
    ) -> Result<PlaybackOutcome, Error> {
        let eligible = session.observe(sample);

        self.record_sample(scope, session, eligible, occurred_at, rewatch)
    }

    pub fn playback_stopped(
        &self,
        scope: ListScope,
        session: &mut PlaybackSession,
        sample: PlaybackSample,
        occurred_at: Timestamp,
        rewatch: RewatchMode,
    ) -> Result<PlaybackOutcome, Error> {
        let eligible = session.stop(sample);

        self.record_sample(scope, session, eligible, occurred_at, rewatch)
    }

    fn record_sample(
        &self,
        scope: ListScope,
        session: &mut PlaybackSession,
        eligible: bool,
        occurred_at: Timestamp,
        rewatch: RewatchMode,
    ) -> Result<PlaybackOutcome, Error> {
        if session.is_recorded() {
            return Ok(PlaybackOutcome::Unchanged);
        }

        if !eligible {
            return Ok(PlaybackOutcome::WaitingForThreshold);
        }

        let result = self.record_progress(scope, session.target, occurred_at, rewatch)?;

        if result != PlaybackOutcome::AskRewatch {
            session.mark_recorded();
        }

        Ok(result)
    }

    pub fn record_progress(
        &self,
        scope: ListScope,
        target: ProgressTarget,
        occurred_at: Timestamp,
        rewatch: RewatchMode,
    ) -> Result<PlaybackOutcome, Error> {
        let date = ListDate::from_utc(occurred_at);

        self.change_progress(
            scope,
            target.key,
            occurred_at,
            Mutation::Watch {
                target,
                date,
                rewatch,
            },
        )
    }

    pub fn record_reading(
        &self,
        scope: ListScope,
        id: AniListId,
        progress: ReadingProgress,
        occurred_at: Timestamp,
    ) -> Result<PlaybackOutcome, Error> {
        self.change_progress(
            scope,
            ListKey::manga(id),
            occurred_at,
            Mutation::Read {
                progress,
                date: ListDate::from_utc(occurred_at),
            },
        )
    }

    pub fn record_unwatched(
        &self,
        scope: ListScope,
        key: ListKey,
        remaining: u32,
        occurred_at: Timestamp,
    ) -> Result<PlaybackOutcome, Error> {
        self.change_progress(scope, key, occurred_at, Mutation::Unwatch { remaining })
    }

    fn change_progress(
        &self,
        scope: ListScope,
        key: ListKey,
        occurred_at: Timestamp,
        mutation: Mutation,
    ) -> Result<PlaybackOutcome, Error> {
        let (id, outcome) = self.modify(scope, key, occurred_at, |entry| {
            match mutation.progress(entry) {
                ProgressDecision::Unchanged => (None, PlaybackOutcome::Unchanged),
                ProgressDecision::AskRewatch => (None, PlaybackOutcome::AskRewatch),
                ProgressDecision::Write(_) => (
                    Some(mutation),
                    PlaybackOutcome::Recorded { operation: None },
                ),
            }
        })?;

        Ok(match outcome {
            PlaybackOutcome::Recorded { .. } => PlaybackOutcome::Recorded { operation: id },
            other => other,
        })
    }

    fn modify<T>(
        &self,
        scope: ListScope,
        key: ListKey,
        occurred_at: Timestamp,
        decide: impl FnOnce(Option<&ListEntry>) -> (Option<Mutation>, T),
    ) -> Result<(Option<OperationId>, T), Error> {
        media_id(key.id)?;

        let name = self.scope(scope)?;

        self.lists
            .modify(&name, key, scope == ListScope::Account, occurred_at, decide)
    }

    pub fn stage_local_push(&self, kind: MediaKind) -> Result<Vec<OperationId>, Error> {
        let (account, _) = self.account_and_token()?;
        let target = self.lists.scope(Some(account.user_id));
        let snapshot = self.snapshot(ListScope::Local, kind)?;

        self.lists
            .push_local(&target, snapshot.entries, Timestamp::now())
    }

    pub async fn refresh_if_due(
        &self,
        kind: MediaKind,
        reason: RefreshReason,
    ) -> Result<Option<CollectionSnapshot>, Error> {
        let _sync = self.sync.lock().await;
        let (account, token) = self.account_and_token()?;
        let name = self.lists.scope(Some(account.user_id));
        let snapshot = self.lists.snapshot(&name, kind)?;

        if !snapshot.should_refresh(reason, Timestamp::now()) {
            return Ok(None);
        }

        let collection = self.fetch_collection(&account, &token, kind, false).await?;

        self.lists
            .replace_collection(&name, kind, collection.entries, Timestamp::now())?;

        Ok(Some(self.lists.snapshot(&name, kind)?))
    }

    pub async fn refresh_with_relations(
        &self,
        kind: MediaKind,
    ) -> Result<(CollectionSnapshot, Vec<EntryRelations>), Error> {
        let _sync = self.sync.lock().await;
        let (account, token) = self.account_and_token()?;
        let name = self.lists.scope(Some(account.user_id));

        let collection = self.fetch_collection(&account, &token, kind, true).await?;

        self.lists
            .replace_collection(&name, kind, collection.entries, Timestamp::now())?;

        Ok((
            self.lists.snapshot(&name, kind)?,
            collection.relations.into_values().collect(),
        ))
    }

    pub async fn maintain(&self) -> Result<Maintenance, Error> {
        let mut schedule = self.sync.lock().await;
        let mut maintenance = Maintenance::default();

        match self.transport.probe_if_due().await {
            Ok(recovered) => maintenance.recovered = recovered,
            Err(error) => maintenance.probe_error = Some(error),
        }

        if let Some((account, token)) = self.auth.token() {
            maintenance.replay = self.replay(&mut schedule, &account, &token).await?;
        }

        Ok(maintenance)
    }

    fn scope(&self, list: ListScope) -> Result<String, Error> {
        let account = match list {
            ListScope::Local => None,
            ListScope::Account => Some(self.account_id()?),
        };

        Ok(self.lists.scope(account))
    }

    async fn fetch_collection(
        &self,
        account: &Account,
        token: &Arc<Token>,
        kind: MediaKind,
        with_relations: bool,
    ) -> Result<FetchedCollection, Error> {
        let name = match (kind, with_relations) {
            (MediaKind::Anime, false) => "AnimeCollection",
            (MediaKind::Anime, true) => "AnimeCollectionWithRelations",
            (MediaKind::Manga, false) => "MangaCollection",
            (MediaKind::Manga, true) => "MangaCollectionWithRelations",
        };
        let mut out = FetchedCollection::default();

        for chunk in 1..=MAX_COLLECTION_CHUNKS {
            let per_chunk = if with_relations {
                25
            } else {
                COLLECTION_CHUNK_SIZE
            };
            let variables = CollectionVariables {
                user_id: account.user_id,
                kind,
                chunk,
                per_chunk,
            };
            let mut operation = OperationBuilder::<CollectionQuery, _>::query()
                .with_operation_name(name)
                .with_variables(variables);

            if with_relations {
                operation.enable_feature("relations");
            }

            let result = self
                .query(operation.build().map_err(RequestError::Build)?, Some(token))
                .await?;
            let collection = result.collection.ok_or_else(|| missing(name))?;

            for group in collection.lists {
                let custom = group.name.filter(|_| group.is_custom_list == Some(true));

                for mut item in group.entries {
                    let relations = item.media.as_mut().and_then(|media| media.relations.take());
                    let mut entry = ListEntry::from_response(kind, account.user_id, item)?;

                    let key = entry.key.storage_id();

                    if let Some(name) = &custom {
                        entry.custom_lists.push(name.clone());
                    }

                    if let Some(relations) = relations {
                        out.relations.insert(
                            key,
                            EntryRelations {
                                key: entry.key,
                                relations: relations.edges,
                            },
                        );
                    }

                    out.insert(key, entry);
                }
            }

            if collection.has_next_chunk != Some(true) {
                return Ok(out);
            }
        }

        Err(Error::CollectionChunkLimit)
    }

    async fn replay(
        &self,
        schedule: &mut ReplaySchedule,
        account: &Account,
        token: &Arc<Token>,
    ) -> Result<ReplayReport, Error> {
        let scope = self.lists.scope(Some(account.user_id));
        let operations = self.lists.pending(&scope)?;

        if operations.is_empty() {
            schedule.clear(account.user_id);
            return Ok(ReplayReport::default());
        }

        let available_after = match self.transport.availability() {
            Availability::Available => None,
            Availability::Unavailable { probe_at } => Some(probe_at),
        };
        let retry_at = [
            schedule.retry_at(account.user_id),
            available_after,
            self.rate_limit_until(),
        ]
        .into_iter()
        .flatten()
        .filter(|at| *at > Instant::now())
        .max();

        if retry_at.is_some() || available_after.is_some() {
            return Ok(ReplayReport {
                retry_at,
                more_pending: true,
                ..ReplayReport::default()
            });
        }

        let mut report = ReplayReport {
            more_pending: operations.len() > REPLAY_BATCH,
            ..ReplayReport::default()
        };

        for operation in operations.into_iter().take(REPLAY_BATCH) {
            let outcome = match self.replay_one(&scope, account, token, &operation).await {
                Ok(outcome) => outcome,
                Err(error) => {
                    report.retry_at = Some(schedule.fail(account.user_id));
                    report.blocked_by = Some(error);
                    report.more_pending = true;
                    break;
                }
            };

            schedule.clear(account.user_id);
            report.operations.push(outcome);
        }

        Ok(report)
    }

    async fn replay_one(
        &self,
        scope: &str,
        account: &Account,
        token: &Arc<Token>,
        op: &Queued,
    ) -> Result<OperationOutcome, Error> {
        let id = op.id;
        let key = op.key;
        let existing = self.remote_entry(account, token, key).await?;
        let receipt = self.lists.receipt(scope, op.key)?;

        let conflict = conflict(op, existing.as_ref(), receipt.as_ref()).or_else(|| {
            (op.mutation.progress(existing.as_ref()) == ProgressDecision::AskRewatch)
                .then_some(Conflict::RewatchConfirmationNeeded)
        });

        if let Some(conflict) = conflict {
            self.lists.resolve(scope, op, existing, None)?;
            return Ok(OperationOutcome::Conflict {
                id,
                key,
                reason: conflict,
            });
        }

        match self
            .apply_operation(account, token, op, existing.as_ref())
            .await
        {
            Ok((entry, receipt)) => {
                self.lists.resolve(scope, op, entry, receipt)?;
                Ok(OperationOutcome::Applied { id, key })
            }
            Err(error) if rejected_write(&error) => {
                self.lists.resolve(scope, op, existing, None)?;
                Ok(OperationOutcome::Rejected { id, key, error })
            }
            Err(error) => Err(error),
        }
    }

    async fn apply_operation(
        &self,
        account: &Account,
        token: &Arc<Token>,
        op: &Queued,
        existing: Option<&ListEntry>,
    ) -> Result<(Option<ListEntry>, Option<ReceiptValue>), Error> {
        match &op.mutation {
            Mutation::Edit(patch) | Mutation::Push(patch) => {
                self.apply_patch(account, token, op.key, existing, patch.as_ref().clone())
                    .await
            }
            Mutation::Watch { .. } | Mutation::Unwatch { .. } | Mutation::Read { .. } => {
                if let ProgressDecision::Write(patch) = op.mutation.progress(existing) {
                    self.apply_patch(account, token, op.key, existing, *patch)
                        .await
                } else {
                    Ok((existing.cloned(), None))
                }
            }
            Mutation::Delete => {
                let receipt = if let Some(entry) = existing {
                    let remote_id = entry.remote_id.ok_or(Error::MissingDeletionId)?;

                    self.delete(token, remote_id).await?;
                    Some(ReceiptValue::Deleted { remote_id })
                } else {
                    None
                };

                Ok((None, receipt))
            }
        }
    }

    async fn apply_patch(
        &self,
        account: &Account,
        token: &Arc<Token>,
        key: ListKey,
        existing: Option<&ListEntry>,
        mut patch: EntryPatch,
    ) -> Result<(Option<ListEntry>, Option<ReceiptValue>), Error> {
        patch.validate()?;

        if existing.is_none() {
            patch.status.get_or_insert_default();
        }

        if patch.advanced_scores.is_some() {
            let viewer = self
                .query(GetViewer::build(()), Some(token))
                .await?
                .viewer
                .ok_or_else(|| missing("GetViewer"))?;

            reorder_advanced_scores(key.kind, &mut patch, &viewer)?;
        }

        let entry = self.save(account, token, key, &patch).await?;
        let receipt = Some(ReceiptValue::Saved(Box::new(entry.clone())));

        Ok((Some(entry), receipt))
    }

    async fn remote_entry(
        &self,
        account: &Account,
        token: &Arc<Token>,
        key: ListKey,
    ) -> Result<Option<ListEntry>, Error> {
        let variables = EntryVariables {
            user_id: account.user_id,
            media_id: media_id(key.id)?,
            kind: key.kind,
        };
        let result = self
            .query(EntryByMedia::build(variables), Some(token))
            .await;

        match result {
            Ok(data) => data
                .entry
                .map(|fields| {
                    ListEntry::from_response(key.kind, account.user_id, fields)
                        .and_then(|entry| check_key(key, entry))
                })
                .transpose(),
            Err(Error::Request(error)) if error.is_not_found() => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn save(
        &self,
        account: &Account,
        token: &Arc<Token>,
        key: ListKey,
        patch: &EntryPatch,
    ) -> Result<ListEntry, Error> {
        let name = if patch
            == &(EntryPatch {
                repeat: patch.repeat,
                ..EntryPatch::default()
            })
            && patch.repeat.is_some()
        {
            "UpdateMediaListEntryRepeat"
        } else if patch
            == &(EntryPatch {
                progress: patch.progress,
                status: patch.status,
                ..EntryPatch::default()
            })
            && patch.progress.is_some()
        {
            "UpdateMediaListEntryProgress"
        } else {
            "SaveMediaListEntry"
        };
        let operation = OperationBuilder::<SaveEntry, _>::mutation()
            .with_operation_name(name)
            .with_variables(patch.to_save_variables(media_id(key.id)?))
            .build()
            .map_err(RequestError::Build)?;
        let data = self.query(operation, Some(token)).await?;

        let fields = data.entry.ok_or_else(|| missing(name))?;

        check_key(
            key,
            ListEntry::from_response(key.kind, account.user_id, fields)?,
        )
    }

    async fn delete(&self, token: &Arc<Token>, id: i32) -> Result<(), Error> {
        let result = self
            .query(DeleteEntry::build(DeleteVariables { id }), Some(token))
            .await?;

        if result.result.and_then(|result| result.deleted) != Some(true) {
            return Err(Error::DeleteRejected);
        }

        Ok(())
    }
}

#[derive(Default)]
struct FetchedCollection {
    entries: BTreeMap<u64, ListEntry>,
    relations: BTreeMap<u64, EntryRelations>,
}

impl FetchedCollection {
    fn insert(&mut self, id: u64, mut entry: ListEntry) {
        if let Some(old) = self.entries.remove(&id) {
            let mut lists = old.custom_lists.clone();

            lists.append(&mut entry.custom_lists);

            if old.updated_at > entry.updated_at {
                entry = old;
            }

            entry.custom_lists = lists;
        }

        entry.custom_lists.sort_unstable();
        entry.custom_lists.dedup();

        self.entries.insert(id, entry);
    }
}

fn check_key(expected: ListKey, entry: ListEntry) -> Result<ListEntry, Error> {
    if expected != entry.key {
        return Err(Error::UnexpectedEntry {
            expected,
            found: entry.key,
        });
    }

    Ok(entry)
}

fn conflict(
    op: &Queued,
    existing: Option<&ListEntry>,
    receipt: Option<&Receipt>,
) -> Option<Conflict> {
    let own_write = receipt.filter(|receipt| receipt.order < op.order());

    let Some(entry) = existing else {
        if matches!(op.mutation, Mutation::Delete | Mutation::Push(_)) {
            return None;
        }

        return op.observed_remote_id
            .filter(|remote_id| !own_write.is_some_and(|receipt| matches!(receipt.value, ReceiptValue::Deleted { remote_id: deleted } if deleted == *remote_id)))
            .map(|_| Conflict::ServerEntryRemoved);
    };

    if matches!(op.mutation, Mutation::Push(_)) {
        return Some(Conflict::ServerEntryExists);
    }

    if own_write.is_some_and(|receipt| matches!(&receipt.value, ReceiptValue::Saved(saved) if saved.version_matches(entry))) {
        return None;
    }

    if op.observed_remote_id.is_some() && op.observed_remote_id != entry.remote_id {
        return Some(Conflict::ServerEntryReplaced);
    }

    match entry.updated_at {
        Some(updated_at)
            if updated_at.unix_millis().div_euclid(1000)
                >= op.occurred_at.unix_millis().div_euclid(1000) =>
        {
            Some(Conflict::NewerServerEntry)
        }
        Some(_) => None,
        None => Some(Conflict::MissingServerTimestamp),
    }
}

fn reorder_advanced_scores(
    kind: MediaKind,
    patch: &mut EntryPatch,
    viewer: &Viewer,
) -> Result<(), Error> {
    let options = viewer
        .media_list_options
        .as_ref()
        .and_then(|lists| match kind {
            MediaKind::Anime => lists.anime_list.as_ref(),
            MediaKind::Manga => lists.manga_list.as_ref(),
        })
        .filter(|options| options.advanced_scoring_enabled == Some(true))
        .ok_or(Error::AdvancedScoringUnavailable { kind })?;

    let Some(scores) = patch.advanced_scores.as_mut() else {
        return Ok(());
    };

    let expected = &options.advanced_scoring;

    if scores.is_empty() {
        scores.extend(expected.iter().map(|category| crate::AdvancedScore {
            category: category.clone(),
            score: 0.0,
        }));
    }

    let found = |scores: &[crate::AdvancedScore]| {
        scores
            .iter()
            .map(|score| score.category.clone())
            .collect::<Vec<_>>()
    };

    if expected.len() != scores.len()
        || expected
            .iter()
            .any(|name| !scores.iter().any(|score| &score.category == name))
    {
        return Err(Error::AdvancedScoreCategories {
            expected: expected.clone(),
            found: found(scores),
        });
    }

    scores.sort_by_key(|score| expected.iter().position(|name| name == &score.category));

    Ok(())
}

fn rejected_write(error: &Error) -> bool {
    matches!(
        error,
        Error::AdvancedScoringUnavailable { .. }
            | Error::AdvancedScoreCategories { .. }
            | Error::DeleteRejected
    ) || matches!(error, Error::Request(request) if request.is_rejected_write())
}
