use std::{
    error::Error,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    sync::Arc,
};

pub use akaru_link::{
    ByteRange, ChatMessage, DriftCorrection, EndpointId, InviteText, LibraryPage, Link, LinkError,
    MAX_RANGE, PARTY_TICK, PairInvite, PairQr, PairStatus, PairedDevice, Pairing, PartySnapshot,
    Peer, PlaybackSample, Refusal, RemoteCommand, RemoteRequest, SharedFile, correct_drift,
};
use akaru_link::{LinkOptions, OfferedModel, Speaking, SpeechOrder, SpokenPart};
use akaru_store::{Record, RecordError, Store, StoreError, TableSpec};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use tokio::{
    runtime::Handle,
    sync::{mpsc::UnboundedSender, watch},
};

use crate::{
    App, LibraryRootId, LocalLibraryError, ProfileError, ProfileId, ProfilePreferenceError,
    SecretId, SecretStore, TtsSettings,
    context::ProfilePreference,
    local_library::LocalProfile,
    tts::{self, ReadAloud},
};

pub const LINK_SCHEME: &str = "akaru-link-media";

const LINK_DEVICES: TableSpec<&str, DeviceRecord> = TableSpec::new("link_devices");

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct LinkPreferences {
    pub enabled: bool,
    pub shared_root: Option<LibraryRootId>,
    pub companion_remote: bool,
    pub host: bool,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct LinkPreferencesV1 {
    enabled: bool,
    shared_root: Option<LibraryRootId>,
    companion_remote: bool,
}

impl Record for LinkPreferences {
    const VERSION: u16 = 2;

    fn upgrade(version: u16, payload: &[u8]) -> Result<Self, RecordError> {
        if version != 1 {
            return Err(RecordError::UnsupportedVersion {
                found: version,
                current: Self::VERSION,
            });
        }

        let old = RecordError::decode::<LinkPreferencesV1>(payload)?;

        Ok(Self {
            enabled: old.enabled,
            shared_root: old.shared_root,
            companion_remote: old.companion_remote,
            host: false,
        })
    }
}

impl ProfilePreference for LinkPreferences {
    const TABLE: TableSpec<&'static str, Self> = TableSpec::new("link_preferences");
}

#[derive(Default, Deserialize, Serialize)]
struct DeviceRecord(Vec<PairedDevice>);

impl Record for DeviceRecord {}

#[derive(Debug, thiserror::Error)]
pub enum LinkAppError {
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Preferences(#[from] ProfilePreferenceError),
    #[error(transparent)]
    Library(#[from] LocalLibraryError),
    #[error(transparent)]
    Transport(#[from] LinkError),
    #[error("turn on Akaru Link in Settings first")]
    Disabled,
    #[error("you’re offline. Akaru Link needs a connection")]
    Offline,
    #[error("the shared file was moved or changed")]
    FileUnavailable,
    #[error("this file is too large to share")]
    FileTooLarge,
}

pub(crate) struct LinkHub {
    secrets: Arc<dyn SecretStore>,
    current: RwLock<Option<(ProfileId, Arc<Link>)>>,
}

impl LinkHub {
    pub(crate) fn new(secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            secrets,
            current: RwLock::new(None),
        }
    }

    pub(crate) fn suspend(&self, runtime: &Handle) {
        if let Some((_, link)) = self.current.write().take() {
            link.set_remote_enabled(false);
            link.cancel_invite();

            runtime.spawn(async move { link.close().await });
        }
    }

    pub(crate) async fn stop(&self) {
        let current = self.current.write().take();

        if let Some((_, link)) = current {
            link.close().await;
        }
    }
}

struct LinkProfile {
    store: Arc<Store>,
    id: ProfileId,
    local: Arc<LocalProfile>,
    tts: Arc<ReadAloud>,
}

impl LinkProfile {
    fn preferences(&self) -> Result<LinkPreferences, StoreError> {
        Ok(self
            .store
            .load(&LinkPreferences::TABLE, self.id.as_str())?
            .unwrap_or_default())
    }

    fn voice_settings(&self) -> Result<TtsSettings, Refusal> {
        self.preferences()
            .ok()
            .filter(|preferences| preferences.enabled && preferences.host)
            .ok_or(Refusal::HostDisabled)?;

        Ok(self
            .store
            .load(&TtsSettings::TABLE, self.id.as_str())
            .ok()
            .flatten()
            .unwrap_or_default())
    }
}

impl akaru_link::DeviceStore for LinkProfile {
    fn load(&self) -> Result<Vec<PairedDevice>, Box<dyn Error + Send + Sync>> {
        let devices = self
            .store
            .load(&LINK_DEVICES, self.id.as_str())?
            .unwrap_or_default();

        Ok(devices.0)
    }

    fn save(&self, devices: &[PairedDevice]) -> Result<(), Box<dyn Error + Send + Sync>> {
        Ok(self.store.save(
            &LINK_DEVICES,
            self.id.as_str(),
            &DeviceRecord(devices.to_vec()),
        )?)
    }
}

impl akaru_link::SharedLibrary for LinkProfile {
    fn list(&self, start: u32) -> Result<LibraryPage, akaru_link::LibraryError> {
        let preferences = self.preferences()?;

        match preferences.shared_root.filter(|_| preferences.enabled) {
            Some(root) => Ok(self.local.link_library(&root, start)?),
            None => Ok(LibraryPage::default()),
        }
    }

    fn open(&self, id: &str) -> Result<Option<File>, akaru_link::LibraryError> {
        let preferences = self.preferences()?;

        match preferences.shared_root.filter(|_| preferences.enabled) {
            Some(root) => self.local.link_file(&root, id),
            None => Ok(None),
        }
    }
}

impl akaru_link::SharedVoices for LinkProfile {
    fn offer(&self) -> Result<Vec<OfferedModel>, Refusal> {
        self.voice_settings()?;

        tts::offer()
    }

    fn speak(&self, order: SpeechOrder, parts: UnboundedSender<SpokenPart>) -> Speaking {
        let tts = self.tts.clone();
        let settings = self.voice_settings();

        Box::pin(async move {
            tts.speak_for_a_device(settings?.advanced, order, parts)
                .await
        })
    }
}

impl App {
    pub fn link_preferences(&self) -> Result<LinkPreferences, ProfilePreferenceError> {
        self.preference()
    }

    pub async fn set_link_preferences(
        &self,
        profile: ProfileId,
        preferences: LinkPreferences,
    ) -> Result<(), LinkAppError> {
        if let Some(root) = &preferences.shared_root
            && preferences.shared_root != self.link_preferences()?.shared_root
            && !self.library_roots()?.iter().any(|entry| &entry.id == root)
        {
            return Err(LocalLibraryError::UnknownRoot(root.clone()).into());
        }

        self.set_preference(profile.clone(), preferences).await?;

        let _switch = self.profile_switch.lock().await;

        if self
            .active_profile()
            .is_some_and(|active| active.id == profile)
        {
            let preferences = self.link_preferences()?;

            if preferences.enabled {
                if let Some(link) = self.active_link() {
                    link.set_remote_enabled(preferences.companion_remote);
                }
            } else {
                self.link.stop().await;
            }
        }

        Ok(())
    }

    pub(crate) fn paired_devices(&self) -> Result<Vec<PairedDevice>, ProfilePreferenceError> {
        let profile = self.active_profile().ok_or(ProfileError::NoActiveProfile)?;

        Ok(self
            .scope
            .store()
            .load(&LINK_DEVICES, profile.id.as_str())?
            .unwrap_or_default()
            .0)
    }

    pub fn active_link(&self) -> Option<Arc<Link>> {
        if self.is_offline_mode() {
            return None;
        }

        let active = self.active_profile()?.id;
        let current = self.link.current.read();

        current
            .as_ref()
            .filter(|(profile, _)| *profile == active)
            .map(|(_, link)| link.clone())
    }

    pub async fn start_link(&self) -> Result<Arc<Link>, LinkAppError> {
        self.start_link_with(link_options()).await
    }

    pub(crate) async fn start_link_with(
        &self,
        options: LinkOptions,
    ) -> Result<Arc<Link>, LinkAppError> {
        let _switch = self.profile_switch.lock().await;
        let preferences = self.link_preferences()?;

        if !preferences.enabled {
            return Err(LinkAppError::Disabled);
        }

        if self.is_offline_mode() {
            return Err(LinkAppError::Offline);
        }

        if let Some(link) = self.active_link() {
            return Ok(link);
        }

        let profile = self.active_profile().ok_or(ProfileError::NoActiveProfile)?;
        let resources = Arc::new(LinkProfile {
            store: self.scope.store(),
            id: profile.id.clone(),
            local: self.local_profile()?,
            tts: self.tts.clone(),
        });
        let identity = SecretId::new(format!("akaru-link/identity/{}", profile.id.as_str()))
            .map_err(LinkError::from)?;

        let link = Arc::new(
            Link::start(
                options,
                self.link.secrets.as_ref(),
                &identity,
                resources.clone(),
                resources.clone(),
                resources,
            )
            .await?,
        );

        link.set_remote_enabled(preferences.companion_remote);

        {
            let mut active = self.link.current.write();

            if !self.is_offline_mode() {
                *active = Some((profile.id, link.clone()));

                return Ok(link);
            }
        }

        link.close().await;

        Err(LinkAppError::Offline)
    }

    pub fn link_local_library(&self, start: u32) -> Result<LibraryPage, LinkAppError> {
        let preferences = self.link_preferences()?;

        if !preferences.enabled {
            return Err(LinkAppError::Disabled);
        }

        match preferences.shared_root {
            Some(root) => Ok(self.local_profile()?.link_library(&root, start)?),
            None => Ok(LibraryPage::default()),
        }
    }

    pub fn link_local_file(&self, file: &SharedFile) -> Result<std::path::PathBuf, LinkAppError> {
        let preferences = self.link_preferences()?;
        let root = preferences
            .shared_root
            .filter(|_| preferences.enabled)
            .ok_or(LinkAppError::Disabled)?;

        self.local_profile()?
            .link_path(&root, &file.id)?
            .map(|(root, file)| root.directory.join(file.path.as_path()))
            .ok_or(LinkAppError::FileUnavailable)
    }

    pub async fn prepare_link_playback(
        &self,
        device: EndpointId,
        file: SharedFile,
    ) -> Result<LinkPlayback, LinkAppError> {
        let link = self.active_link().ok_or(LinkAppError::Disabled)?;
        let peer = link.peer(device)?;

        if file.size == 0 {
            return Err(LinkAppError::FileUnavailable);
        }

        if i64::try_from(file.size).is_err() {
            return Err(LinkAppError::FileTooLarge);
        }

        let opening = peer
            .read(
                file.id.clone(),
                ByteRange {
                    offset: 0,
                    length: 1,
                },
            )
            .await?;

        if opening.len() != 1 {
            return Err(LinkAppError::FileUnavailable);
        }

        let uri = format!("{LINK_SCHEME}://{}", uuid::Uuid::new_v4());

        Ok(LinkPlayback { peer, file, uri })
    }
}

#[derive(Clone)]
pub struct LinkPlayback {
    peer: Peer,
    pub file: SharedFile,
    uri: String,
}

impl LinkPlayback {
    pub fn uri(&self) -> &str {
        &self.uri
    }

    pub fn reader(&self, runtime: Handle) -> (LinkReader, LinkReadCancel) {
        let (cancel, cancelled) = watch::channel(false);
        let reader = LinkReader {
            source: self.clone(),
            runtime,
            cancelled,
            position: 0,
            buffer_start: 0,
            buffer: Vec::new(),
        };

        (reader, LinkReadCancel(cancel))
    }
}

fn link_options() -> LinkOptions {
    let name = match std::env::consts::OS {
        "windows" => "Akaru on Windows",
        "macos" => "Akaru on Mac",
        "linux" => "Akaru on Linux",
        "android" => "Akaru on Android",
        "ios" => "Akaru on iOS",
        _ => "Akaru device",
    };
    let mut options = LinkOptions::new(name.to_owned());

    if akaru_net::is_closed_off() {
        options.relay = akaru_link::RelayMode::Disabled;
        options.discovery = false;
    }

    options
}

pub struct LinkReadCancel(watch::Sender<bool>);

impl LinkReadCancel {
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }
}

pub struct LinkReader {
    source: LinkPlayback,
    runtime: Handle,
    cancelled: watch::Receiver<bool>,
    position: u64,
    buffer_start: u64,
    buffer: Vec<u8>,
}

impl Read for LinkReader {
    fn read(&mut self, destination: &mut [u8]) -> io::Result<usize> {
        if destination.is_empty() || self.position >= self.source.file.size {
            return Ok(0);
        }

        if *self.cancelled.borrow() {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }

        let buffer_end = self.buffer_start + self.buffer.len() as u64;

        if !(self.buffer_start..buffer_end).contains(&self.position) {
            let range = ByteRange {
                offset: self.position,
                length: MAX_RANGE
                    .min((self.source.file.size - self.position).min(u64::from(u32::MAX)) as u32),
            };
            let request = self.source.peer.read(self.source.file.id.clone(), range);

            self.buffer = self.runtime.block_on(async {
                tokio::select! {
                    _ = self.cancelled.wait_for(|cancelled| *cancelled) => Err(io::ErrorKind::ConnectionAborted.into()),
                    bytes = request => bytes.map_err(io::Error::other),
                }
            })?;
            self.buffer_start = self.position;
        }

        let start = (self.position - self.buffer_start) as usize;
        let count = destination.len().min(self.buffer.len() - start);

        destination[..count].copy_from_slice(&self.buffer[start..start + count]);

        self.position += count as u64;

        Ok(count)
    }
}

impl Seek for LinkReader {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let offset = match position {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
            SeekFrom::End(offset) => self.source.file.size.checked_add_signed(offset),
        };

        self.position = offset.ok_or(io::ErrorKind::InvalidInput)?;

        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Arc};

    use akaru_link::SharedLibrary;
    use akaru_store::Record;

    use crate::{
        App, MemorySecretStore, StartConfig,
        link::{LinkAppError, LinkPreferences, LinkPreferencesV1, LinkProfile},
    };

    #[test]
    fn link_settings_from_before_akaru_host_are_kept_and_hosting_starts_off() {
        let old = LinkPreferencesV1 {
            enabled: true,
            shared_root: None,
            companion_remote: true,
        };
        let preferences =
            LinkPreferences::upgrade(1, &postcard::to_allocvec(&old).unwrap()).unwrap();

        assert_eq!(
            preferences,
            LinkPreferences {
                enabled: true,
                companion_remote: true,
                ..LinkPreferences::default()
            }
        );
        assert!(LinkPreferences::upgrade(3, &[]).is_err());
    }

    #[tokio::test]
    async fn sharing_only_opens_indexed_files_from_the_selected_profile_root() {
        let directory = tempfile::tempdir().unwrap();
        let media = directory.path().join("Shared");
        let private = directory.path().join("Private");
        let public_file = media.join("Orbit Station - 01.mkv");
        let private_file = private.join("Cloud Circuit - 01.mkv");

        fs::create_dir(&media).unwrap();
        fs::create_dir(&private).unwrap();
        fs::write(&public_file, b"public fixture").unwrap();
        fs::write(&private_file, b"private fixture").unwrap();

        let app = App::start(
            StartConfig {
                database_path: directory.path().join("app.redb"),
                synthetic_catalog: false,
            },
            Arc::new(MemorySecretStore::default()),
        )
        .await
        .unwrap();
        let owner = app.active_profile().unwrap().id;
        let guest = app.create_profile("Guest".into(), None).await.unwrap();
        let (shared, _) = app.add_library_root(media).await.unwrap();
        let (private, _) = app.add_library_root(private).await.unwrap();

        let resource = LinkProfile {
            store: app.scope.store(),
            id: owner.clone(),
            local: app.local_profile().unwrap(),
            tts: app.tts.clone(),
        };

        assert!(matches!(
            app.start_link().await,
            Err(LinkAppError::Disabled)
        ));
        assert!(resource.list(0).unwrap().files.is_empty());

        let private_id = resource.local.link_library(&private.id, 0).unwrap().files[0]
            .id
            .clone();
        let mut preferences = LinkPreferences {
            enabled: true,
            shared_root: Some(shared.id.clone()),
            ..LinkPreferences::default()
        };

        app.set_link_preferences(owner.clone(), preferences.clone())
            .await
            .unwrap();

        let page = app.link_local_library(0).unwrap();
        let file = &page.files[0];

        assert_eq!(page.name.as_deref(), Some("Shared"));
        assert_eq!(page.files.len(), 1);
        assert_eq!(app.link_local_file(file).unwrap(), public_file);
        assert_eq!(
            resource
                .open(&file.id)
                .unwrap()
                .unwrap()
                .metadata()
                .unwrap()
                .len(),
            file.size
        );
        assert!(resource.open(&private_id).unwrap().is_none());
        assert!(resource.open("../../Private").unwrap().is_none());

        app.remove_library_root(shared.id).await.unwrap();

        preferences.enabled = false;

        app.set_link_preferences(owner.clone(), preferences.clone())
            .await
            .unwrap();

        assert!(resource.open(&file.id).unwrap().is_none());

        app.switch_profile(guest.id, None).await.unwrap();

        assert_eq!(app.link_preferences().unwrap(), LinkPreferences::default());
        assert!(app.set_link_preferences(owner, preferences).await.is_err());

        app.shutdown().await;
    }
}
