use akaru_types::{ExtensionId, LibraryId, ProfileId, ServerId, TitleKey};
use tokio::sync::broadcast;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DomainEvent {
    ProfileCreated {
        profile: ProfileId,
    },
    ProfileSwitched {
        previous: Option<ProfileId>,
        current: ProfileId,
    },
    ProfileUpdated {
        profile: ProfileId,
    },
    ProfileDeleted {
        profile: ProfileId,
    },
    SettingsChanged {
        profile: ProfileId,
    },
    WatchStateChanged {
        profile: ProfileId,
        title: TitleKey,
        watched: bool,
    },
    ItemDeleted {
        title: TitleKey,
    },
    LibraryChanged {
        library: LibraryId,
    },
    ServerConnected {
        server: ServerId,
    },
    ScanProgress {
        library: LibraryId,
        completed: u64,
        total: Option<u64>,
    },
    DownloadProgress {
        title: TitleKey,
        bytes: u64,
        total: Option<u64>,
    },
    ExtensionsChanged {
        extension: ExtensionId,
    },
}

#[derive(Clone)]
pub(crate) struct EventBus(broadcast::Sender<DomainEvent>);

impl Default for EventBus {
    fn default() -> Self {
        Self(broadcast::channel(128).0)
    }
}

impl EventBus {
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<DomainEvent> {
        self.0.subscribe()
    }

    pub(crate) fn emit(&self, event: DomainEvent) {
        let _ = self.0.send(event);
    }
}
