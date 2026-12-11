use std::{future, sync::Arc, time::Duration};

use satra_core::{
    AppScope, DomainEvent, MAX_AVATAR_BYTES, ProfileError, ProfilePin, ProfileSettings,
    settings::{HomeItem, MenuItem},
};
use satra_secrets::{MemorySecretStore, SecretId, SecretStore};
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

    assert_eq!(switched.id, protected.id);
    assert!(switched.last_used_at.is_some());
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

#[tokio::test]
async fn the_active_profile_can_be_renamed_locked_and_given_a_picture()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("satra.redb");
    let secrets = Arc::new(MemorySecretStore::default());

    let app = AppScope::open(path.clone(), secrets.clone()).await?;
    let id = app.current_profile().unwrap().profile().id.clone();
    let mut events = app.subscribe_events();

    let renamed = app.rename_profile("  Mika ".into()).await?;
    let blank = app.rename_profile("   ".into()).await;
    let pictured = app.set_profile_avatar(Some(vec![7; 64])).await?;
    let oversized = app
        .set_profile_avatar(Some(vec![0; MAX_AVATAR_BYTES + 1]))
        .await;
    let locked = app
        .set_profile_pin(Some(ProfilePin::new("2468".into())))
        .await?;
    let set_up = app.finish_profile_setup().await?;

    assert_eq!(renamed.display_name, "Mika");
    assert!(matches!(blank, Err(ProfileError::EmptyName)));
    assert!(pictured.avatar.is_some());
    assert!(matches!(
        oversized,
        Err(ProfileError::AvatarTooLarge { size }) if size == MAX_AVATAR_BYTES + 1
    ));
    assert!(locked.pin_required);
    assert!(set_up.set_up);
    assert_eq!(app.current_profile().unwrap().summary(), set_up);
    assert_eq!(app.profile_avatar(id.clone()).await?, Some(vec![7; 64]));
    assert_eq!(
        events.recv().await?,
        DomainEvent::ProfileUpdated {
            profile: id.clone()
        }
    );

    app.shutdown().await;
    drop(app);

    let reopened = AppScope::open(path, secrets).await?;
    let stored = reopened.list_profiles().await?.remove(0);
    let without_pin = reopened.switch_profile(id.clone(), None).await;

    assert_eq!(stored.display_name, "Mika");
    assert!(stored.pin_required && stored.set_up && stored.avatar.is_some());
    assert!(reopened.current_profile().is_none());
    assert!(matches!(without_pin, Err(ProfileError::PinRequired(_))));

    reopened
        .switch_profile(id.clone(), Some(ProfilePin::new("2468".into())))
        .await?;

    let unlocked = reopened.set_profile_pin(None).await?;
    let cleared = reopened.set_profile_avatar(None).await?;

    assert!(!unlocked.pin_required);
    assert_eq!(cleared.avatar, None);
    assert_eq!(reopened.profile_avatar(id).await?, None);

    Ok(())
}

#[tokio::test]
async fn deleting_a_profile_removes_its_records_and_leaves_none_active()
-> Result<(), Box<dyn std::error::Error>> {
    let secrets = Arc::new(MemorySecretStore::default());
    let app = AppScope::in_memory(secrets.clone())?;
    let local = app.current_profile().unwrap().profile().id.clone();
    let title = TitleKey::AniList(AniListId::new(91));

    let only = app.delete_profile().await;

    assert!(matches!(only, Err(ProfileError::LastProfile)));

    let guest = app
        .create_profile("Guest".into(), Some(ProfilePin::new("1357".into())))
        .await?;

    app.switch_profile(guest.id.clone(), Some(ProfilePin::new("1357".into())))
        .await?;
    app.mark_watched(title.clone(), true).await?;
    app.set_profile_avatar(Some(vec![1, 2, 3])).await?;

    let pin_secret = SecretId::new(format!("profile-pin/{}", guest.id))?;
    let mut events = app.subscribe_events();

    assert!(secrets.get(&pin_secret)?.is_some());

    let deleted = app.delete_profile().await?;
    let remaining = app.list_profiles().await?;

    assert_eq!(deleted, guest.id);
    assert!(app.current_profile().is_none());
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, local);
    assert_eq!(app.profile_avatar(guest.id.clone()).await?, None);
    assert!(secrets.get(&pin_secret)?.is_none());
    assert_eq!(
        events.recv().await?,
        DomainEvent::ProfileDeleted { profile: guest.id }
    );

    app.switch_profile(local, None).await?;

    assert!(!app.current_profile().unwrap().is_watched(&title));

    Ok(())
}
