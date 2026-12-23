use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::{Arc, Weak},
};

use akaru_app::{
    Availability, DownloadEngine, DownloadEvent, DownloadJob, DownloadMediaKind, DownloadProgress,
    DownloadState, DownloadsTab, EpisodeCard, EpisodeRef, Payload, ProfileId, TitleKey,
};
use slint::{ComponentHandle, Model, ModelRc};
use tokio::{
    sync::{
        broadcast::{
            Receiver,
            error::{RecvError, TryRecvError},
        },
        mpsc,
    },
    task::AbortHandle,
};

use crate::{
    AppWindow, DownloadActions, DownloadPhase, DownloadStatus, MangaChapterRow, navigation::Page,
    pages::Context,
};

pub(crate) fn bind(ctx: &Rc<Context>, ui: &AppWindow) {
    let actions = ui.global::<DownloadActions>();
    let weak = Rc::downgrade(ctx);

    actions.on_queue(move || {
        if let Some(ctx) = weak.upgrade() {
            ctx.open(Page::Downloads(DownloadsTab::Queue));
        }
    });

    let weak = Rc::downgrade(ctx);

    actions.on_resume(move |key| {
        if let Some(ctx) = weak.upgrade()
            && let Err(error) = ctx.app.resume_download(key.as_str())
        {
            ctx.toast(&error.to_string());
        }
    });
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Transfer {
    pub phase: DownloadPhase,
    fraction: f32,
    title: Option<TitleKey>,
    episode: Option<EpisodeRef>,
    server: Option<TitleKey>,
    pub release: Option<String>,
    file: Option<usize>,
    pub book: bool,
}

fn progress(state: &DownloadState, progress: &DownloadProgress) -> (DownloadPhase, f32) {
    let phase = match state {
        DownloadState::Queued | DownloadState::Waiting { .. } => DownloadPhase::Queued,
        DownloadState::Running => DownloadPhase::Running,
        DownloadState::Paused => DownloadPhase::Paused,
        DownloadState::Failed { .. } => DownloadPhase::Failed,
        DownloadState::Completed => return (DownloadPhase::Done, 1.0),
    };

    (phase, progress.fraction())
}

impl Transfer {
    fn from_job(job: DownloadJob) -> (String, Self) {
        let (phase, fraction) = progress(&job.state, &job.progress);
        let server = job
            .metadata
            .server_id
            .zip(job.metadata.server_item_id)
            .map(|(server, item)| TitleKey::Server { server, item });
        let file = match job.payload {
            Payload::TorrentFile(payload) => Some(payload.index),
            _ => None,
        };

        (
            job.global_key,
            Self {
                phase,
                fraction,
                server,
                title: job.canonical_title,
                episode: job.canonical_episode,
                release: job.metadata.media_source_id,
                file,
                book: job.metadata.media_kind == DownloadMediaKind::Book,
            },
        )
    }

    pub fn matches(&self, title: &TitleKey, episode: &EpisodeCard) -> bool {
        if let Some(TitleKey::Server { server, item }) = &self.server
            && episode.availability.iter().any(|source| {
                matches!(source,
                Availability::ServerItem {server: s, item: i, ..} if s == server && i == item)
            })
        {
            return true;
        }

        (self.title.as_ref() == Some(title) || self.title.as_ref() == Some(&episode.title_key))
            && (self.episode.as_ref() == Some(&episode.reference)
                || (self.episode.is_none() && episode.reference == EpisodeRef::Movie && !self.book))
    }

    fn status(&self, key: &str) -> DownloadStatus {
        DownloadStatus {
            phase: self.phase,
            fraction: self.fraction,
            key: key.into(),
        }
    }
}

type Items = BTreeMap<String, Transfer>;

enum Update {
    Reset(Items),
    Change(String, Option<Transfer>),
}

fn snapshot(engine: &DownloadEngine, profile: &ProfileId) -> Option<Items> {
    Some(
        engine
            .list_for_profile(profile)
            .ok()?
            .into_iter()
            .map(Transfer::from_job)
            .collect(),
    )
}

async fn listen(
    engine: Weak<DownloadEngine>,
    profile: ProfileId,
    mut events: Receiver<DownloadEvent>,
    updates: mpsc::Sender<Update>,
) {
    loop {
        let mut keys = BTreeSet::new();
        let mut event = match events.recv().await {
            Ok(event) => Some(event),
            Err(RecvError::Lagged(_)) => None,
            Err(RecvError::Closed) => return,
        };
        let reset = loop {
            match event {
                Some(DownloadEvent::Updated(job)) => {
                    keys.insert(job.global_key);
                }
                Some(
                    DownloadEvent::Removed { global_key }
                    | DownloadEvent::OwnershipChanged { global_key },
                ) => {
                    keys.insert(global_key);
                }
                Some(_) => (),
                None => break true,
            }
            event = match events.try_recv() {
                Ok(event) => Some(event),
                Err(TryRecvError::Lagged(_)) => None,
                Err(_) => break false,
            };
        };

        if reset {
            let items = engine
                .upgrade()
                .and_then(|engine| snapshot(&engine, &profile));

            if let Some(items) = items
                && updates.send(Update::Reset(items)).await.is_err()
            {
                return;
            }
            continue;
        }

        for key in keys {
            let Some(job) = engine
                .upgrade()
                .map(|engine| engine.get_for_profile(&profile, &key))
            else {
                return;
            };

            if let Ok(job) = job {
                let transfer = job.map(|job| Transfer::from_job(job).1);
                if updates.send(Update::Change(key, transfer)).await.is_err() {
                    return;
                }
            }
        }
    }
}

type Changed = dyn Fn(&str, &Transfer, &Transfer);

pub(crate) struct LiveDownloads {
    items: RefCell<Items>,
    pending: RefCell<BTreeMap<String, DownloadPhase>>,
    changed: Box<Changed>,
    task: Option<AbortHandle>,
}

impl Drop for LiveDownloads {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

impl LiveDownloads {
    pub fn watch(
        ctx: &Context,
        changed: impl Fn(&str, &Transfer, &Transfer) + 'static,
    ) -> Rc<Self> {
        let engine = ctx.app.downloads_engine();
        let events = ctx.app.subscribe_downloads();
        let profile = ctx.app.active_profile().map(|p| p.id);

        let items = profile
            .as_ref()
            .and_then(|id| snapshot(engine, id))
            .unwrap_or_default();
        let (tx, mut rx) = mpsc::channel(1);
        let task = profile.clone().map(|id| {
            ctx.runtime
                .spawn(listen(Arc::downgrade(engine), id, events, tx))
                .abort_handle()
        });

        let this = Rc::new(Self {
            items: RefCell::new(items),
            pending: RefCell::default(),
            changed: Box::new(changed),
            task,
        });
        let weak = Rc::downgrade(&this);
        let app = Arc::downgrade(&ctx.app);

        let _ = slint::spawn_local(async move {
            while let Some(update) = rx.recv().await {
                let Some(this) = weak.upgrade() else { break };

                if app
                    .upgrade()
                    .and_then(|app| app.active_profile())
                    .map(|p| p.id)
                    != profile
                {
                    break;
                }
                this.apply(update);
            }
        });

        this
    }

    fn apply(&self, update: Update) {
        match update {
            Update::Reset(mut items) => {
                let keys: BTreeSet<_> = self
                    .items
                    .borrow()
                    .keys()
                    .chain(items.keys())
                    .cloned()
                    .collect();
                for key in keys {
                    let item = items.remove(&key);

                    self.apply(Update::Change(key, item));
                }
            }
            Update::Change(key, next) => {
                let previous = self.items.borrow_mut().remove(&key);
                let pending = self.pending.borrow_mut().remove(&key);

                let before = previous.unwrap_or_else(|| Transfer {
                    phase: pending.unwrap_or_default(),
                    ..Default::default()
                });
                let after = next.clone().unwrap_or_default();

                if let Some(item) = next {
                    self.items.borrow_mut().insert(key.clone(), item);
                }
                if before != after {
                    (self.changed)(&key, &before, &after);
                }
            }
        }
    }

    pub fn pending(&self, key: &str, phase: DownloadPhase) {
        if self.items.borrow().contains_key(key) {
            return;
        }

        let previous = self
            .pending
            .borrow_mut()
            .insert(key.to_owned(), phase)
            .unwrap_or_default();

        (self.changed)(
            key,
            &Transfer {
                phase: previous,
                ..Default::default()
            },
            &Transfer {
                phase,
                ..Default::default()
            },
        );
    }

    pub fn unfinished(&self) -> usize {
        self.items
            .borrow()
            .values()
            .filter(|item| item.phase.unfinished())
            .count()
    }

    pub fn reading(&self, key: &str) -> DownloadStatus {
        if let Some(item) = self.items.borrow().get(key) {
            return item.status(key);
        }

        DownloadStatus {
            key: key.into(),
            phase: self.pending.borrow().get(key).copied().unwrap_or_default(),
            ..Default::default()
        }
    }

    pub fn episode(&self, title: &TitleKey, episode: &EpisodeCard) -> DownloadStatus {
        self.items
            .borrow()
            .iter()
            .filter(|(_, item)| item.matches(title, episode))
            .max_by_key(|(_, item)| item.phase == DownloadPhase::Done)
            .map(|(key, item)| item.status(key))
            .unwrap_or_default()
    }

    pub fn release(
        &self,
        title: &TitleKey,
        episode: &EpisodeCard,
        release: &str,
        file: Option<usize>,
    ) -> DownloadStatus {
        self.items
            .borrow()
            .iter()
            .find(|(_, item)| {
                item.release.as_deref() == Some(release)
                    && file.is_none_or(|index| item.file == Some(index))
                    && item.matches(title, episode)
            })
            .map(|(key, item)| item.status(key))
            .unwrap_or_default()
    }

    pub fn update_chapters(&self, rows: &ModelRc<MangaChapterRow>, key: &str) {
        for (index, mut row) in rows.iter().enumerate() {
            if row.transfer.key != key {
                continue;
            }

            let transfer = self.reading(key);

            if row.transfer == transfer {
                continue;
            }

            row.transfer = transfer;
            row.selectable = selectable(row.transfer.phase);
            row.selected &= row.selectable;
            rows.set_row_data(index, row);
        }
    }
}

impl DownloadPhase {
    pub fn unfinished(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

pub(crate) fn selectable(phase: DownloadPhase) -> bool {
    matches!(phase, DownloadPhase::Idle | DownloadPhase::Rejected)
}

#[cfg(test)]
mod tests {
    use akaru_app::{AniListId, DownloadErrorClass, ServerId, ServerItemId, WaitReason};

    use super::*;

    #[test]
    fn bytes_pages_and_terminal_states_match_the_queue() {
        let bytes = DownloadProgress {
            downloaded_bytes: 35,
            total_bytes: Some(100),
            ..Default::default()
        };
        let pages = DownloadProgress {
            completed_units: 7,
            total_units: Some(20),
            downloaded_bytes: 100,
            ..bytes.clone()
        };
        let failed = DownloadState::Failed {
            error: DownloadErrorClass::NotFound,
            attempts: 1,
            next_retry_at: None,
        };
        let waiting = DownloadState::Waiting {
            reason: WaitReason::Offline,
        };

        assert_eq!(
            progress(&DownloadState::Running, &bytes),
            (DownloadPhase::Running, 0.35)
        );
        assert_eq!(
            progress(&DownloadState::Running, &pages),
            (DownloadPhase::Running, 0.35)
        );
        assert_eq!(
            progress(&DownloadState::Paused, &pages),
            (DownloadPhase::Paused, 0.35)
        );
        assert_eq!(progress(&waiting, &bytes), (DownloadPhase::Queued, 0.35));
        assert_eq!(progress(&failed, &bytes), (DownloadPhase::Failed, 0.35));
        assert_eq!(
            progress(&DownloadState::Completed, &DownloadProgress::default()),
            (DownloadPhase::Done, 1.0)
        );
    }

    fn downloads() -> LiveDownloads {
        LiveDownloads {
            items: RefCell::default(),
            pending: RefCell::default(),
            changed: Box::new(|_, _, _| {}),
            task: None,
        }
    }

    #[test]
    fn season_and_server_downloads_follow_the_episode_and_release_file() {
        let title = TitleKey::AniList(AniListId::new(1));
        let server = ServerId::new("server");
        let item = ServerItemId::new("part");

        let episode = EpisodeCard {
            title_key: title.clone(),
            reference: EpisodeRef::Main { number: 2 },
            availability: vec![Availability::ServerItem {
                server: server.clone(),
                item: item.clone(),
                version: None,
            }],
            title: String::new(),
            overview: String::new(),
            thumbnail: None,
            duration: None,
        };
        let mut transfer = Transfer {
            title: Some(title.clone()),
            episode: Some(episode.reference.clone()),
            phase: DownloadPhase::Running,
            fraction: 0.35,
            release: Some("atlas".into()),
            file: Some(3),
            ..Default::default()
        };
        let downloads = downloads();

        downloads.apply(Update::Change("part".into(), Some(transfer.clone())));

        assert_eq!(downloads.episode(&title, &episode).fraction, 0.35);
        assert_eq!(
            downloads.release(&title, &episode, "atlas", Some(3)).phase,
            DownloadPhase::Running
        );
        assert_eq!(
            downloads.release(&title, &episode, "atlas", Some(2)).phase,
            DownloadPhase::Idle
        );
        assert_eq!(
            downloads.release(&title, &episode, "other", None).phase,
            DownloadPhase::Idle
        );

        transfer.episode = None;

        assert!(!transfer.matches(&title, &episode));

        transfer.server = Some(TitleKey::Server { server, item });

        assert!(transfer.matches(&title, &episode));

        downloads.apply(Update::Reset(Items::new()));

        assert_eq!(
            downloads.episode(&title, &episode).phase,
            DownloadPhase::Idle
        );
    }

    #[test]
    fn chapter_identity_survives_reordering_preparation_and_removal() {
        let downloads = downloads();
        let chapter = |key| MangaChapterRow {
            transfer: downloads.reading(key),
            selectable: true,
            ..Default::default()
        };
        let other = chapter("other");

        let rows = ModelRc::new(slint::VecModel::from(vec![
            other.clone(),
            chapter("target"),
        ]));

        downloads.pending("target", DownloadPhase::Queued);
        downloads.update_chapters(&rows, "target");

        assert_eq!(rows.row_data(0).unwrap(), other);
        assert!(!rows.row_data(1).unwrap().selectable);

        let item = Transfer {
            phase: DownloadPhase::Done,
            fraction: 1.0,
            ..Default::default()
        };

        downloads.apply(Update::Change("target".into(), Some(item)));
        downloads.update_chapters(&rows, "target");

        assert_eq!(
            rows.row_data(1).unwrap().transfer.phase,
            DownloadPhase::Done
        );

        downloads.apply(Update::Change("target".into(), None));
        downloads.update_chapters(&rows, "target");

        assert_eq!(rows.row_data(0).unwrap(), other);
        assert_eq!(rows.row_data(1).unwrap(), chapter("target"));
    }
}
