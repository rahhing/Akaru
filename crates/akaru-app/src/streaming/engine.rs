use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use akaru_device::Device;
use akaru_torrent::{SessionOptions, TorrentEngine, TorrentSession, TorrentShelf, keep_newest};
use parking_lot::Mutex;
use tokio::{sync::Mutex as AsyncMutex, task::spawn_blocking, time::sleep};

use super::StreamingError;
use crate::AppScope;

const AFTER_THE_START: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sparing {
    patience: Duration,
    room: u64,
    age: Duration,
}

impl Sparing {
    const PHONE: Self = Self {
        patience: Duration::from_secs(45),
        room: 2 * 1024 * 1024 * 1024,
        age: Duration::from_secs(7 * 24 * 60 * 60),
    };

    pub(crate) fn of(device: &Device) -> Option<Self> {
        device.is_handheld().then_some(Self::PHONE)
    }

    async fn tidy(self, folder: &Path) {
        let folder = folder.to_owned();

        let _freed = spawn_blocking(move || keep_newest(&folder, self.room, self.age)).await;
    }
}

pub(crate) struct TorrentHost {
    sparing: Option<Sparing>,
    options: fn() -> SessionOptions,
    shelf: TorrentShelf,
    current: Arc<AsyncMutex<Weak<TorrentSession>>>,
    for_the_whole_run: Mutex<Option<Arc<TorrentSession>>>,
    shares: AtomicBool,
}

impl TorrentHost {
    pub(crate) fn new(sparing: Option<Sparing>, options: fn() -> SessionOptions) -> Self {
        Self {
            sparing,
            options,
            shelf: TorrentShelf::default(),
            current: Arc::default(),
            for_the_whole_run: Mutex::default(),
            shares: AtomicBool::new(true),
        }
    }

    pub(crate) async fn session(
        &self,
        scope: &AppScope,
        folder: PathBuf,
    ) -> Result<Arc<TorrentSession>, StreamingError> {
        let mut current = self.current.lock().await;

        let session = match current.upgrade() {
            Some(session) => session,
            None => self.start(scope, folder).await?,
        };

        session.share(self.shares.load(Ordering::Relaxed));
        *current = Arc::downgrade(&session);

        match self.sparing {
            Some(sparing) => {
                let held = Arc::clone(&session);
                let _task = scope.spawn(async move {
                    sleep(sparing.patience).await;
                    drop(held);
                });
            }
            None => *self.for_the_whole_run.lock() = Some(Arc::clone(&session)),
        }

        Ok(session)
    }

    pub(crate) async fn share(&self, allowed: bool) {
        self.shares.store(allowed, Ordering::Relaxed);

        if let Some(session) = self.current.lock().await.upgrade() {
            session.share(allowed);
        }
    }

    async fn start(
        &self,
        scope: &AppScope,
        folder: PathBuf,
    ) -> Result<Arc<TorrentSession>, StreamingError> {
        tokio::fs::create_dir_all(&folder)
            .await
            .map_err(StreamingError::CacheDirectory)?;

        if let Some(sparing) = self.sparing {
            sparing.tidy(&folder).await;
        }

        let mut session =
            TorrentSession::start_on(&self.shelf, folder.clone(), (self.options)()).await?;

        if let Some(sparing) = self.sparing {
            let current = Arc::clone(&self.current);
            let _task = scope.spawn(end_when_unused(session.engine(), current, folder, sparing));
        }

        Ok(Arc::new(session))
    }

    pub(crate) fn tidy_after_the_start(&self, scope: &AppScope, folder: PathBuf) {
        let Some(sparing) = self.sparing else {
            return;
        };
        let current = Arc::clone(&self.current);

        let _task = scope.spawn(async move {
            sleep(AFTER_THE_START).await;

            let current = current.lock().await;

            if current.strong_count() == 0 {
                sparing.tidy(&folder).await;
            }
        });
    }

    pub(crate) async fn stop(&self) {
        let session = self.current.lock().await.upgrade();

        if let Some(session) = session {
            session.stop().await;
        }
    }
}

async fn end_when_unused(
    mut engine: TorrentEngine,
    current: Arc<AsyncMutex<Weak<TorrentSession>>>,
    folder: PathBuf,
    sparing: Sparing,
) {
    engine.wait_until_unused().await;

    let current = current.lock().await;

    engine.stop().await;

    if current.strong_count() == 0 {
        sparing.tidy(&folder).await;
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, time::Instant};

    use akaru_secrets::MemorySecretStore;
    use tempfile::tempdir;

    use super::*;

    const PATIENCE: Duration = Duration::from_millis(100);
    const LONG_ENOUGH: Duration = Duration::from_secs(10);

    const EAGER: Sparing = Sparing {
        patience: PATIENCE,
        room: 0,
        age: Duration::from_secs(60 * 60),
    };

    fn offline() -> SessionOptions {
        SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            ..SessionOptions::default()
        }
    }

    fn scope() -> AppScope {
        AppScope::in_memory(Arc::new(MemorySecretStore::default())).unwrap()
    }

    fn leave_two_films(folder: &Path) -> [PathBuf; 2] {
        ["earlier", "later"].map(|name| {
            let film = folder.join(name).join("film.mkv");

            fs::create_dir_all(film.parent().unwrap()).unwrap();
            fs::write(&film, [7; 4096]).unwrap();
            std::thread::sleep(Duration::from_millis(20));

            film
        })
    }

    async fn soon(happened: impl Fn() -> bool) -> bool {
        let begun = Instant::now();

        while !happened() && begun.elapsed() < LONG_ENOUGH {
            sleep(Duration::from_millis(20)).await;
        }

        happened()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_phone_ends_the_engine_once_nobody_needs_it() {
        let folder = tempdir().unwrap();
        let scope = scope();
        let host = TorrentHost::new(Some(EAGER), offline);

        let watched = host
            .session(&scope, folder.path().to_owned())
            .await
            .unwrap();
        let [earlier, later] = leave_two_films(folder.path());

        sleep(PATIENCE * 4).await;

        let still_watched = host
            .session(&scope, folder.path().to_owned())
            .await
            .unwrap();

        assert!(Arc::ptr_eq(&watched, &still_watched));
        assert!(earlier.exists());

        let left = Arc::downgrade(&watched);

        drop(watched);
        drop(still_watched);

        assert!(soon(|| left.strong_count() == 0).await);
        assert!(soon(|| !earlier.exists()).await);
        assert!(later.exists());

        let next = host
            .session(&scope, folder.path().to_owned())
            .await
            .unwrap();

        assert!(left.upgrade().is_none());
        assert_eq!(Arc::strong_count(&next), 2);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_desktop_keeps_one_engine_and_every_film() {
        let folder = tempdir().unwrap();
        let scope = scope();
        let host = TorrentHost::new(None, offline);

        let watched = host
            .session(&scope, folder.path().to_owned())
            .await
            .unwrap();
        let [earlier, later] = leave_two_films(folder.path());
        let left = Arc::downgrade(&watched);

        drop(watched);
        host.tidy_after_the_start(&scope, folder.path().to_owned());
        sleep(PATIENCE * 4).await;

        let again = host
            .session(&scope, folder.path().to_owned())
            .await
            .unwrap();

        assert!(
            left.upgrade()
                .is_some_and(|kept| Arc::ptr_eq(&kept, &again))
        );
        assert!(earlier.exists());
        assert!(later.exists());
    }

    #[test]
    fn only_a_device_in_the_hand_is_sparing() {
        assert_eq!(Sparing::of(&Device::default()), None);
        assert_eq!(Sparing::of(&Device::handheld()), Some(Sparing::PHONE));
    }
}
