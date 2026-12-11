use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

use akaru_app::{
    ActionOutcome, ActionUnavailable, App, Card, LibraryQuery, MediaAction, VectorDiff, ViewUpdate,
};
use tokio::time::timeout;

#[test]
fn delivers_snapshot_and_limits_diff_batch_frequency() -> Result<(), Box<dyn std::error::Error>> {
    let app = App::synthetic()?;
    let collection = app.library(LibraryQuery {
        page_size: Some(1),
        ..LibraryQuery::default()
    });
    let (sender, receiver) = mpsc::channel();

    let _subscription = collection.subscribe_with(move |update| {
        let _ = sender.send((Instant::now(), update));
    })?;
    let (mut previous, snapshot) = receiver.recv_timeout(Duration::from_secs(2))?;
    let ViewUpdate::Snapshot(mut cards) = snapshot else {
        panic!("expected snapshot");
    };

    assert_eq!(cards.len(), 1);
    assert!(collection.load_more());
    assert!(collection.load_more());

    while cards.len() < 3 {
        let (delivered, batch) = receiver.recv_timeout(Duration::from_secs(2))?;
        let ViewUpdate::Diffs(diffs) = batch else {
            panic!("expected diffs")
        };

        for diff in diffs {
            diff.apply(&mut cards);
        }

        assert!(delivered.duration_since(previous) >= Duration::from_millis(16));

        previous = delivered;
    }

    assert_eq!(cards, collection.view().snapshot());

    Ok(())
}

#[test]
fn subscribes_on_a_plain_ui_thread_and_can_drop_the_view_handle()
-> Result<(), Box<dyn std::error::Error>> {
    let app = App::synthetic()?;
    let (sender, receiver) = mpsc::channel::<ViewUpdate<Card>>();

    let subscription = app.home().trending.subscribe_with(move |update| {
        let _ = sender.send(update);
    })?;
    let first = receiver.recv_timeout(Duration::from_secs(2))?;

    assert!(matches!(first, ViewUpdate::Snapshot(cards) if cards.len() == 24));

    subscription.cancel();

    assert!(matches!(
        receiver.recv_timeout(Duration::from_secs(2)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));

    Ok(())
}

#[tokio::test]
async fn watch_command_updates_collection_and_profile_switch_closes_subscription()
-> Result<(), Box<dyn std::error::Error>> {
    let app = App::synthetic()?;
    let collection = app.library(LibraryQuery::default());
    let mut subscription = collection.subscribe()?;

    let Some(ViewUpdate::Snapshot(cards)) = subscription.recv().await else {
        panic!("expected snapshot")
    };
    let card = &cards[0];
    let actions = app.actions(&card.key)?;
    let outcome = app
        .perform(MediaAction::MarkWatched {
            key: card.key.clone(),
        })
        .await?;
    let next = timeout(Duration::from_secs(2), subscription.recv()).await?;

    assert!(
        actions
            .iter()
            .any(|item| matches!(item.action, MediaAction::Play { .. })
                && item.availability == Err(ActionUnavailable::NoSource))
    );
    assert_eq!(
        outcome,
        ActionOutcome::WatchStateChanged {
            key: card.key.clone(),
            watched: true
        }
    );
    assert!(
        matches!(next, Some(ViewUpdate::Diffs(diffs)) if matches!(diffs.as_slice(), [VectorDiff::Set { index: 0, value }] if value.watched))
    );

    let other = app.create_profile("Other".into(), None).await?;

    app.switch_profile(other.id, None).await?;

    assert_eq!(
        timeout(Duration::from_secs(2), subscription.recv()).await?,
        None
    );
    assert!(!app.title(&card.key).unwrap().card.watched);

    Ok(())
}

#[test]
fn synthetic_catalog_has_home_rails_genres_art_and_episodes()
-> Result<(), Box<dyn std::error::Error>> {
    let app = App::synthetic()?;
    let home = app.home();
    let hero = home.hero.view().snapshot();

    let title = app.title(&hero[0].key).unwrap();
    let collection = app.library(LibraryQuery {
        page_size: Some(1_000),
        ..LibraryQuery::default()
    });

    assert_eq!(collection.view().snapshot().len(), 1_000);
    assert!(!home.genres.is_empty());
    assert_eq!(home.rails.len(), 4);
    assert!(
        home.continue_watching
            .view()
            .snapshot()
            .iter()
            .all(|card| card.progress.is_some())
    );
    assert!(
        hero.iter()
            .all(|card| card.artwork.poster.is_some() && card.artwork.backdrop.is_some())
    );
    assert_eq!(
        title.episodes.snapshot().len(),
        title.card.episode_count as usize
    );
    assert!(!home.aired_recently.snapshot().is_empty());

    Ok(())
}
