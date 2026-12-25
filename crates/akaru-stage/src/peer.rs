use std::{fs, io, path::Path, sync::Arc, time::Duration};

use akaru_app::{
    App, LocalLibraryError, MemorySecretStore, ProfileError, StartConfig, StartError,
    link::{Link, LinkAppError, LinkError, LinkPreferences, PairStatus, Pairing},
};
use tempfile::TempDir;

use crate::words::SHARED_FILM;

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
}

pub struct Invite {
    pub address: String,
    pub code: String,
    pub scanned: String,
}

pub(crate) struct Computer {
    link: Arc<Link>,
    _app: App,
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
                companion_remote: false,
            },
        )
        .await?;

        Ok(Self {
            link: app.start_link().await?,
            _app: app,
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
