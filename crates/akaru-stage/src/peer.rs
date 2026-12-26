use std::{
    fs, io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use akaru_app::{
    App, LocalLibraryError, MemorySecretStore, ProfileError, StartConfig, StartError,
    link::{
        Link, LinkAppError, LinkError, LinkPreferences, PARTY_TICK, PairStatus, Pairing,
        PartySnapshot, PlaybackSample,
    },
};
use tempfile::TempDir;

use crate::words::{GREETING, SHARED_FILM};

const LOOK_AGAIN: Duration = Duration::from_millis(100);

#[derive(Debug, thiserror::Error)]
pub enum PeerError {
    #[error("a file of the made-up computer can't be used")]
    File(#[from] io::Error),
    #[error("the made-up computer didn't start")]
    Start(#[from] StartError),
    #[error("the made-up computer has no profile")]
    Profile(#[from] ProfileError),
    #[error("the made-up computer has no library")]
    Library(#[from] LocalLibraryError),
    #[error("the made-up computer didn't join Akaru Link")]
    Link(#[from] LinkAppError),
    #[error("the made-up computer didn't invite anyone")]
    Invite(#[from] LinkError),
    #[error("the made-up computer didn't start a party")]
    Party(#[source] LinkError),
    #[error("the made-up computer shares no film")]
    NoFilm,
}

pub struct Invite {
    pub address: String,
    pub code: String,
    pub scanned: String,
}

pub(crate) struct Computer {
    link: Arc<Link>,
    pub(crate) app: App,
    plays: Arc<AtomicBool>,
    _folder: TempDir,
}

impl Computer {
    pub(crate) async fn start(clip: &[u8]) -> Result<Self, PeerError> {
        let folder = tempfile::tempdir()?;
        let app = start_app(folder.path()).await?;
        let shared = folder.path().join("Shared");

        fs::create_dir_all(&shared)?;
        fs::write(shared.join(SHARED_FILM), clip)?;

        let profile = app.create_profile("Computer".to_owned(), None).await?;

        app.switch_profile(profile.id.clone(), None).await?;
        app.finish_profile_setup().await?;

        let (root, _) = app.add_library_root(shared).await?;

        app.set_link_preferences(
            profile.id,
            LinkPreferences {
                enabled: true,
                shared_root: Some(root.id),
                ..LinkPreferences::default()
            },
        )
        .await?;

        Ok(Self {
            link: app.start_link().await?,
            app,
            plays: Arc::default(),
            _folder: folder,
        })
    }

    pub(crate) fn invite(&self) -> Result<Invite, PeerError> {
        let invite = self.link.invite()?;

        tokio::spawn(agree(invite.pairing));

        Ok(Invite {
            address: invite.address,
            code: invite.code.to_string(),
            scanned: invite.qr_payload.to_string(),
        })
    }

    pub(crate) fn host_a_party(&self, begins: Duration) -> Result<(), PeerError> {
        let shared = self.app.link_local_library(0)?.files;
        let film = shared.into_iter().next().ok_or(PeerError::NoFilm)?;

        self.link.host_party(film).map_err(PeerError::Party)?;

        for device in self.link.devices() {
            self.link
                .invite_to_party(device.id())
                .map_err(PeerError::Party)?;
        }

        self.link.party_chat(GREETING).map_err(PeerError::Party)?;
        self.link.party_sample(PlaybackSample {
            position_ms: begins.as_millis() as u64,
            playing: true,
        });
        self.play(true);
        tokio::spawn(keep_playing(self.link.clone(), self.plays.clone()));

        Ok(())
    }

    pub(crate) fn play(&self, plays: bool) {
        self.plays.store(plays, Ordering::Relaxed);
    }

    pub(crate) fn party(&self) -> Option<PartySnapshot> {
        self.link.party()
    }

    pub(crate) fn end_the_party(&self) {
        self.link.end_party();
    }
}

async fn keep_playing(link: Arc<Link>, plays: Arc<AtomicBool>) {
    while let Some(party) = link.party() {
        link.party_sample(PlaybackSample {
            playing: plays.load(Ordering::Relaxed),
            ..party.playback
        });
        tokio::time::sleep(PARTY_TICK).await;
    }
}

async fn start_app(folder: &Path) -> Result<App, StartError> {
    App::start(
        StartConfig {
            database_path: folder.join("accounts.redb"),
            synthetic_catalog: false,
        },
        Arc::new(MemorySecretStore::default()),
    )
    .await
}

async fn agree(pairing: Pairing) {
    loop {
        match pairing.status() {
            PairStatus::Waiting => tokio::time::sleep(LOOK_AGAIN).await,

            PairStatus::Confirm { .. } => {
                let _ = pairing.confirm(true);

                return;
            }

            _ => return,
        }
    }
}
