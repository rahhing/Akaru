use std::{
    io,
    path::Path,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use notify::{Error, ErrorKind, RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{DebounceEventResult, Debouncer, RecommendedCache, new_debouncer};
use parking_lot::RwLock;

use crate::{
    engine::{Library, LibraryError, LibraryEvent, ScanMode, check_root},
    model::{FileFingerprint, FileIdentity, LibraryRoot},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PollingReason {
    ConfiguredShare,
    WatchLimit,
    RootUnavailable,
    EventBackend,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchMode {
    Starting,
    Events,
    Polling { reason: PollingReason },
}

#[derive(Clone, Copy, Debug)]
pub struct WatchSettings {
    pub debounce: Duration,
    pub poll_interval: Duration,
    pub polling_only: bool,
}

impl Default for WatchSettings {
    fn default() -> Self {
        Self {
            debounce: Duration::from_millis(350),
            poll_interval: Duration::from_secs(60),
            polling_only: false,
        }
    }
}

pub struct RootWatch {
    sender: mpsc::Sender<WatchCommand>,
    mode: Arc<RwLock<WatchMode>>,
    worker: Option<JoinHandle<()>>,
}

impl RootWatch {
    pub fn mode(&self) -> WatchMode {
        *self.mode.read()
    }

    pub fn refresh(&self) -> bool {
        self.sender.send(WatchCommand::Refresh).is_ok()
    }

    pub fn rest(&self) -> bool {
        self.sender.send(WatchCommand::Rest).is_ok()
    }
}

impl Drop for RootWatch {
    fn drop(&mut self) {
        let _ = self.sender.send(WatchCommand::Stop);

        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Library {
    pub fn watch(
        self: &Arc<Self>,
        root: LibraryRoot,
        settings: WatchSettings,
    ) -> Result<RootWatch, LibraryError> {
        if settings.debounce < Duration::from_millis(4)
            || settings.poll_interval.is_zero()
            || Instant::now().checked_add(settings.poll_interval).is_none()
        {
            return Err(LibraryError::WatchInterval);
        }

        check_root(&self.store.read()?, &root)?;

        let (sender, receiver) = mpsc::channel();
        let mode = Arc::new(RwLock::new(WatchMode::Starting));
        let library = Arc::clone(self);

        let state = Worker {
            library,
            root,
            settings,
            mode: Arc::clone(&mode),
            sender: sender.clone(),
            receiver,
            backend: None,
            identity: None,
        };
        let worker = thread::Builder::new()
            .name("akaru-library-watch".to_owned())
            .spawn(move || state.run())
            .map_err(LibraryError::WatchWorker)?;

        Ok(RootWatch {
            sender,
            mode,
            worker: Some(worker),
        })
    }
}

enum WatchCommand {
    Events,
    Fallback(PollingReason),
    Refresh,
    Rest,
    Stop,
}

type Backend = Debouncer<RecommendedWatcher, RecommendedCache>;

struct Worker {
    library: Arc<Library>,
    root: LibraryRoot,
    settings: WatchSettings,
    mode: Arc<RwLock<WatchMode>>,
    sender: mpsc::Sender<WatchCommand>,
    receiver: mpsc::Receiver<WatchCommand>,
    backend: Option<Backend>,
    identity: Option<FileIdentity>,
}

impl Worker {
    fn run(mut self) {
        self.install();
        self.scan();

        let mut next_poll = Instant::now() + self.settings.poll_interval;

        loop {
            let command = self
                .receiver
                .recv_timeout(next_poll.saturating_duration_since(Instant::now()));

            match command {
                Ok(WatchCommand::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Ok(WatchCommand::Fallback(reason)) => {
                    self.backend = None;
                    self.set_mode(WatchMode::Polling { reason });
                    self.scan();
                }
                Ok(WatchCommand::Events) => self.scan(),
                Ok(WatchCommand::Refresh) => {
                    self.refresh_backend();
                    self.scan();
                }
                Ok(WatchCommand::Rest) => {
                    if !self.rest() {
                        return;
                    }

                    next_poll = Instant::now();
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }

            if Instant::now() >= next_poll {
                self.refresh_backend();
                self.scan();
                next_poll = Instant::now() + self.settings.poll_interval;
            }
        }
    }

    fn rest(&mut self) -> bool {
        self.backend = None;

        loop {
            match self.receiver.recv() {
                Ok(WatchCommand::Refresh) => return true,
                Ok(WatchCommand::Stop) | Err(mpsc::RecvError) => return false,
                Ok(WatchCommand::Rest | WatchCommand::Events | WatchCommand::Fallback(_)) => {}
            }
        }
    }

    fn set_mode(&self, mode: WatchMode) {
        let mut state = self.mode.write();

        if *state != mode {
            *state = mode;
            self.library.emit(LibraryEvent::WatchModeChanged {
                root: self.root.id.clone(),
                mode,
            });
        }
    }

    fn refresh_backend(&mut self) {
        let identity = root_identity(&self.root.directory);

        if self.backend.is_none() || self.identity != identity {
            self.backend = None;
            self.install();
        }
    }

    fn install(&mut self) {
        if self.settings.polling_only {
            self.set_mode(WatchMode::Polling {
                reason: PollingReason::ConfiguredShare,
            });

            return;
        }

        let sender = self.sender.clone();
        let start = new_debouncer(
            self.settings.debounce,
            None,
            move |result: DebounceEventResult| {
                let command = match result {
                    Ok(events) if events.is_empty() => return,
                    Ok(_) => WatchCommand::Events,
                    Err(errors) => WatchCommand::Fallback(polling_reason(&errors)),
                };

                let _ = sender.send(command);
            },
        )
        .and_then(|mut backend| {
            backend.watch(&self.root.directory, RecursiveMode::Recursive)?;

            Ok(backend)
        });

        match start {
            Ok(backend) => {
                self.backend = Some(backend);
                self.identity = root_identity(&self.root.directory);
                self.set_mode(WatchMode::Events);
            }
            Err(error) => self.set_mode(WatchMode::Polling {
                reason: polling_reason(&[error]),
            }),
        }
    }

    fn scan(&mut self) {
        match self.library.scan(&self.root, ScanMode::Incremental) {
            Ok(report) if report.offline => {
                self.backend = None;
                self.set_mode(WatchMode::Polling {
                    reason: PollingReason::RootUnavailable,
                });
            }
            Ok(_) => {}
            Err(error) => self.library.emit(LibraryEvent::ScanFailed {
                root: self.root.id.clone(),
                error: Arc::new(error),
            }),
        }
    }
}

fn root_identity(path: &Path) -> Option<FileIdentity> {
    FileFingerprint::read(path)
        .ok()
        .and_then(|fingerprint| fingerprint.identity)
}

fn polling_reason(errors: &[Error]) -> PollingReason {
    if errors
        .iter()
        .any(|error| matches!(error.kind, ErrorKind::MaxFilesWatch))
    {
        return PollingReason::WatchLimit;
    }

    if errors.iter().any(|error| {
        matches!(&error.kind, ErrorKind::PathNotFound)
            || matches!(&error.kind, ErrorKind::Io(error) if error.kind() == io::ErrorKind::NotFound)
    }) {
        return PollingReason::RootUnavailable;
    }

    PollingReason::EventBackend
}

#[cfg(test)]
mod tests {
    use notify::{Error, ErrorKind};

    use super::{PollingReason, polling_reason};

    #[test]
    fn inotify_limit_is_distinct_from_an_unavailable_root() {
        let errors = [
            Error::path_not_found(),
            Error::new(ErrorKind::MaxFilesWatch),
        ];

        assert_eq!(polling_reason(&errors), PollingReason::WatchLimit);
    }
}
