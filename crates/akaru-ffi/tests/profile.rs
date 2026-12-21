use akaru_ffi::{Akaru, ProfileError, ServerId, ServerSearchError};

#[tokio::test]
async fn setup_and_pin_survive_switching_profiles() -> Result<(), Box<dyn std::error::Error>> {
    let core = Akaru::synthetic()?;

    assert!(matches!(
        core.rename_profile(" ".into()).await,
        Err(ProfileError::EmptyName)
    ));
    assert!(matches!(
        core.set_profile_pin(Some("123".into())).await,
        Err(ProfileError::PinFormat)
    ));

    let renamed = core.rename_profile("Viewer".into()).await?;
    let locked = core.set_profile_pin(Some("1234".into())).await?;
    let ready = core.finish_profile_setup().await?;

    assert_eq!(renamed.display_name, "Viewer");
    assert!(locked.pin_required);
    assert!(ready.set_up);

    let second = core.create_profile("Guest".into(), None).await?;

    core.switch_profile(second.id.clone(), None).await?;

    assert!(matches!(
        core.switch_profile(ready.id.clone(), None).await,
        Err(ProfileError::PinRequired { id }) if id == ready.id
    ));
    assert_eq!(core.active_profile().map(|p| p.id), Some(second.id));

    let reopened = core.switch_profile(ready.id, Some("1234".into())).await?;

    assert_eq!(reopened.display_name, "Viewer");
    assert!(reopened.set_up);
    assert!(!core.set_profile_pin(None).await?.pin_required);

    core.shutdown().await;

    Ok(())
}

#[tokio::test]
async fn server_search_distinguishes_empty_results_from_a_closed_profile()
-> Result<(), Box<dyn std::error::Error>> {
    let core = Akaru::synthetic()?;
    let cards = core
        .search_server(ServerId::new("fixture"), " ".into())
        .await?;

    assert!(cards.is_empty());

    core.shutdown().await;

    assert!(matches!(
        core.search_server(ServerId::new("fixture"), "Glass".into())
            .await,
        Err(ServerSearchError::ProfileClosed)
    ));

    Ok(())
}
