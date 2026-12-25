use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use akaru_app::{App, DomainEvent, LocalLibraryError};
use tokio::{runtime::Handle, sync::broadcast::error::RecvError};

pub async fn keep(app: &App, folder: &Path) -> Result<(), LocalLibraryError> {
    if app.active_profile().is_none() {
        return Ok(());
    }

    let (kept, moved): (Vec<_>, Vec<_>) = app
        .library_roots()?
        .into_iter()
        .partition(|root| root.directory == folder);

    for root in moved {
        app.remove_library_root(root.id).await?;
    }
    if kept.is_empty() {
        app.add_library_root(folder.to_owned()).await?;
    }

    Ok(())
}

pub fn keep_in_every_profile(app: &Arc<App>, runtime: &Handle, folder: PathBuf) {
    let mut events = app.subscribe_events();
    let app = Arc::downgrade(app);

    runtime.spawn(async move {
        loop {
            match events.recv().await {
                Ok(DomainEvent::ProfileSwitched { .. }) | Err(RecvError::Lagged(_)) => {}
                Ok(_) => continue,
                Err(RecvError::Closed) => return,
            }

            let Some(app) = app.upgrade() else {
                return;
            };

            if let Err(error) = keep(&app, &folder).await {
                eprintln!("akaru-slint: {error}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use std::{error::Error, path::Path, sync::Arc, time::Duration};

    use akaru_app::{
        App, LocalLibraryError, MemorySecretStore, ProfileId, ProfilePin, StartConfig,
    };
    use tokio::{
        runtime::Handle,
        time::{sleep, timeout},
    };

    use super::{keep, keep_in_every_profile};

    const PIN: &str = "4271";
    const LONG_ENOUGH: Duration = Duration::from_secs(10);
    const MOMENT: Duration = Duration::from_millis(20);

    async fn opens_with_the_folder(
        app: &App,
        profile: ProfileId,
        pin: Option<ProfilePin>,
        folder: &Path,
    ) -> Result<(), Box<dyn Error>> {
        app.switch_profile(profile, pin).await?;
        timeout(LONG_ENOUGH, async {
            while app.library_roots()?.is_empty() {
                sleep(MOMENT).await;
            }

            Ok::<_, LocalLibraryError>(())
        })
        .await??;

        let roots = app.library_roots()?;

        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].directory, folder);

        Ok(())
    }

    #[tokio::test]
    async fn every_profile_gets_the_folder_once_it_is_opened() -> Result<(), Box<dyn Error>> {
        let place = tempfile::tempdir()?;
        let folder = place.path().join("Documents");
        let config = StartConfig {
            database_path: place.path().join("accounts.redb"),
            synthetic_catalog: false,
        };
        let secrets = Arc::new(MemorySecretStore::default());

        std::fs::create_dir_all(&folder)?;

        let app = App::start(config.clone(), secrets.clone()).await?;
        let locked = app
            .set_profile_pin(Some(ProfilePin::new(PIN.into())))
            .await?
            .id;

        app.shutdown().await;
        drop(app);

        let app = Arc::new(App::start(config, secrets).await?);

        assert!(app.active_profile().is_none());

        keep(&app, &folder).await?;
        keep_in_every_profile(&app, &Handle::current(), folder.clone());

        let pin = ProfilePin::new(PIN.into());

        opens_with_the_folder(&app, locked, Some(pin), &folder).await?;

        let second = app.create_profile("Robin".into(), None).await?.id;

        opens_with_the_folder(&app, second, None, &folder).await
    }
}
