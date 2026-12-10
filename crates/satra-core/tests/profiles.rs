use std::{future, sync::Arc, time::Duration};

use satra_core::{
    AppScope, DomainEvent, ProfileError, ProfilePin, ProfileSettings,
    settings::{HomeItem, MenuItem},
};
use satra_secrets::MemorySecretStore;
use satra_types::{AniListId, TitleKey};
use tokio::{sync::oneshot, time::timeout};

#[tokio::test]
async fn protected_profiles_require_pin_and_switch_drains_views()
-> Result<(), Box<dyn std::error::Error>> {
    let app = AppScope::in_memory(Arc::new(MemorySecretStore::default()))?;
    let old = app.current_profile().unwrap();
    let scope = old.view_scope();
    let subscription = scope.child();
    let (started, waiting) = oneshot::channel();

    let worker = subscription.spawn(async move {
        started.send(()).unwrap();
        future::pending::<()>().await;
    })?;
    let mut events = app.subscribe_events();

    waiting.await?;

    let protected = app
        .create_profile("Guest".into(), Some(ProfilePin::new("0492".into())))
        .await?;
    let without_pin = app.switch_profile(protected.id.clone(), None).await;
    let wrong = app
        .switch_profile(protected.id.clone(), Some(ProfilePin::new("4920".into())))
        .await;

    assert!(protected.pin_required);
    assert!(matches!(without_pin, Err(ProfileError::PinRequired(_))));
    assert!(matches!(wrong, Err(ProfileError::IncorrectPin(_))));
    assert!(!scope.cancellation().is_cancelled());
    assert_eq!(app.current_profile().unwrap().profile(), old.profile());
    assert_eq!(
        events.recv().await?,
        DomainEvent::ProfileCreated {
            profile: protected.id.clone()
        }
    );

    let switched = app
        .switch_profile(protected.id.clone(), Some(ProfilePin::new("0492".into())))
        .await?;

    assert_eq!(switched, protected);
    assert_eq!(worker.await?, None);
    assert!(subscription.cancellation().is_cancelled());
    assert!(scope.spawn(async {}).is_err());
    assert_eq!(
        events.recv().await?,
        DomainEvent::ProfileSwitched {
            previous: Some(old.profile().id.clone()),
            current: protected.id
        }
    );

    app.shutdown().await;

    Ok(())
}

#[tokio::test]
async fn settings_and_watch_state_are_profile_local_and_survive_reopen()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("satra.redb");
    let secrets = Arc::new(MemorySecretStore::default());

    let app = AppScope::open(path.clone(), secrets.clone()).await?;
    let local = app.current_profile().unwrap().profile().id.clone();
    let second = app.create_profile("Other".into(), None).await?;
    let title = TitleKey::AniList(AniListId::new(73));
    let another_title = TitleKey::AniList(AniListId::new(74));
    let mut settings = ProfileSettings::default();

    settings
        .interface
        .navigation
        .unpinned_items
        .push(MenuItem::Downloads);
    settings.home.items.insert(
        0,
        HomeItem::CenteredTitle {
            title: title.clone(),
        },
    );
    settings.interface.accessibility.interface_zoom_percent = 125;

    app.set_settings(settings.clone()).await?;
    app.mark_watched(title.clone(), true).await?;
    app.switch_profile(second.id.clone(), None).await?;

    let active = app.current_profile().unwrap();

    assert_eq!(active.settings(), ProfileSettings::default());
    assert!(!active.is_watched(&title));

    app.mark_watched(another_title.clone(), true).await?;
    app.shutdown().await;
    drop(app);

    let reopened = AppScope::open(path, secrets).await?;
    let profiles = reopened.list_profiles().await?;

    reopened.switch_profile(local.clone(), None).await?;

    let active = reopened.current_profile().unwrap();

    assert_eq!(profiles.len(), 2);
    assert_eq!(active.settings(), settings);
    assert!(active.is_watched(&title));
    assert!(!active.is_watched(&another_title));

    let mut invalid = settings.clone();

    invalid.interface.banners.background_opacity = 101;

    assert!(matches!(
        reopened.set_settings(invalid).await,
        Err(ProfileError::Settings(_))
    ));
    assert_eq!(active.settings(), settings);

    reopened.mark_watched(title.clone(), false).await?;
    reopened.switch_profile(second.id, None).await?;

    assert!(
        reopened
            .current_profile()
            .unwrap()
            .is_watched(&another_title)
    );

    reopened.switch_profile(local, None).await?;

    assert!(!reopened.current_profile().unwrap().is_watched(&title));

    Ok(())
}

#[tokio::test]
async fn shutdown_cancels_and_drains_nested_tasks() -> Result<(), Box<dyn std::error::Error>> {
    let app = AppScope::in_memory(Arc::new(MemorySecretStore::default()))?;
    let view = app.view_scope();
    let nested = view.child();
    let task = nested.spawn(future::pending::<()>())?;

    timeout(Duration::from_secs(2), app.shutdown()).await?;

    assert_eq!(task.await?, None);
    assert!(nested.spawn(async {}).is_err());

    Ok(())
}
