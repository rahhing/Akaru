use std::{fs, sync::Arc};

use akaru_core::{
    AppScope, ProfileKind,
    bridge::{ArchiveError, BUNDLE_FILE, BridgeError, first_launch, import_bundle, promote_staged},
    records::{CoreRecords, OfflineAction, PlayerPreferenceValue, PreferenceValue, ThemeMode},
    settings::{Rgb, ThemePreset},
};
use akaru_export::{Bundle, Section, read_imported};
use akaru_secrets::MemorySecretStore;
use akaru_store::{Record, Store, TableSpec};
use akaru_types::{ProfileId, ServerBackend, Timestamp};
use serde::Serialize;

const V14: &[u8] = include_bytes!("../../akaru-export/tests/fixtures/satra2-v14.json");
const V25: &[u8] = include_bytes!("../../akaru-export/tests/fixtures/satra2-v25.json");

#[tokio::test]
async fn v14_profiles_and_records_reach_core_on_first_launch() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join(BUNDLE_FILE);

    fs::write(&source, V14).unwrap();

    let (scope, imported) = AppScope::open_with_bridge(
        temp.path().join("core.redb"),
        Arc::new(MemorySecretStore::default()),
        temp.path().to_owned(),
    )
    .await
    .unwrap();
    let imported = imported.unwrap();
    let archive = imported.archive.unwrap();
    let profiles = scope.list_profiles().await.unwrap();
    let records = scope.records().unwrap();

    assert_eq!(imported.report.source_schema, 14);
    assert_eq!(fs::read(archive).unwrap(), V14);
    assert!(!source.exists());
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].id.as_str(), "fixture-local");
    assert!(profiles[0].pin_required);
    assert!(scope.current_profile().is_none());
    assert!(records.connections().unwrap().is_empty());
    assert_eq!(records.downloads().unwrap()[0].progress, 100);
    assert_eq!(
        records.offline_progress().unwrap()[0].action_type,
        OfflineAction::Watched
    );
    assert!(records.offline_progress().unwrap()[0].profile_id.is_none());
    assert!(first_launch(&scope.store(), temp.path()).unwrap().is_none());
}

#[tokio::test]
async fn v25_promotes_all_sections_and_repeat_is_idempotent() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join(BUNDLE_FILE);

    fs::write(&source, V25).unwrap();

    let (scope, imported) = AppScope::open_with_bridge(
        temp.path().join("core.redb"),
        Arc::new(MemorySecretStore::default()),
        temp.path().to_owned(),
    )
    .await
    .unwrap();
    let imported = imported.unwrap();
    let records = scope.records().unwrap();
    let local = ProfileId::new("fixture-local");
    let home = ProfileId::new("fixture-home");

    let settings = records.profile_settings(&home).unwrap().unwrap();
    let profiles = scope.list_profiles().await.unwrap();

    assert_eq!(profiles.len(), 2);
    assert_eq!(scope.current_profile().unwrap().profile().id, home);
    assert!(matches!(
        records.profile_details(&home).unwrap().unwrap().kind,
        ProfileKind::PlexHome {
            restricted: true,
            ..
        }
    ));
    assert_eq!(settings.interface.theme.preset, ThemePreset::Custom);
    assert_eq!(
        settings.interface.theme.palette.accent,
        Rgb(0x63, 0x8B, 0xFF)
    );
    assert_eq!(records.connections().unwrap().len(), 2);
    assert_eq!(
        records.connections().unwrap()[1].kind.backend(),
        ServerBackend::Jellyfin
    );
    assert_eq!(records.profile_connections().unwrap()[0].profile_id, local);
    assert_eq!(records.preferences().unwrap().len(), 5);
    assert!(
        records
            .preferences()
            .unwrap()
            .iter()
            .any(|entry| entry.value == PreferenceValue::Double(1.25))
    );
    assert_eq!(
        records.hidden_libraries().unwrap()[0].library_global_key,
        "plex-fixture:3"
    );
    assert_eq!(
        records.scoped_player_preferences().unwrap()[0].value,
        PlayerPreferenceValue::PlaybackSpeed(1.25)
    );
    assert_eq!(
        records.scoped_player_preferences().unwrap()[0]
            .profile_id
            .as_ref(),
        Some(&home)
    );
    assert_eq!(
        records.play_history().unwrap()[0].played_at.unix_millis(),
        1715000000000
    );
    assert_eq!(
        records.offline_progress().unwrap()[0]
            .view_offset
            .unwrap()
            .as_millis(),
        1500
    );
    assert_eq!(records.tracker_queues().unwrap()[0].items[0].attempts, 1);
    assert_eq!(records.sync_rules().unwrap()[0].episode_count, 3);
    assert_eq!(records.sync_rule_downloads().unwrap()[0].sync_rule_id, 12);
    assert_eq!(
        records.downloads().unwrap()[0].additional_part_paths.len(),
        2
    );
    assert_eq!(
        records.download_owners().unwrap()[0].backend,
        Some(ServerBackend::Jellyfin)
    );
    assert_eq!(records.theme().unwrap().unwrap().mode, ThemeMode::Custom);
    assert_eq!(
        records
            .theme()
            .unwrap()
            .unwrap()
            .custom_palette
            .unwrap()
            .outline,
        "#AA121212"
    );

    let first_archive = imported.archive.unwrap();

    fs::write(&source, V25).unwrap();

    let repeated = first_launch(&scope.store(), temp.path()).unwrap().unwrap();
    let second_archive = repeated.archive.unwrap();

    assert_eq!(repeated.report.sections.len(), 14);

    for (section, first) in imported.report.sections {
        let count = repeated.report.count(section);

        assert_eq!(count.unchanged, first.imported);
        assert_eq!(count.imported, 0);
    }

    assert_ne!(first_archive, second_archive);
    assert!(!source.exists());
    assert_eq!(scope.records().unwrap().downloads().unwrap().len(), 1);
}

#[tokio::test]
async fn native_profile_conflict_rolls_back_staging_and_other_native_writes() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join(BUNDLE_FILE);
    let scope = AppScope::in_memory(Arc::new(MemorySecretStore::default())).unwrap();
    let existing = scope.current_profile().unwrap().profile().id.clone();
    let mut bundle = Bundle::from_json(V25).unwrap();

    bundle.data.profiles[1].id = existing.to_string();

    fs::write(&source, serde_json::to_vec(&bundle).unwrap()).unwrap();

    assert!(matches!(
        first_launch(&scope.store(), temp.path()),
        Err(BridgeError::Conflict(Section::Profiles))
    ));
    assert!(source.exists());
    assert!(!temp.path().join("bridge-archive").exists());
    assert!(read_imported(&scope.store()).unwrap().profiles.is_empty());
    assert!(scope.records().unwrap().connections().unwrap().is_empty());
    assert_eq!(scope.list_profiles().await.unwrap().len(), 1);
}

#[test]
fn earlier_staged_rows_can_be_promoted_directly() {
    let store = Store::in_memory().unwrap();
    let bundle = Bundle::from_json(V25).unwrap();

    akaru_export::import(&store, &bundle).unwrap();

    assert!(
        CoreRecords::new(&store)
            .unwrap()
            .downloads()
            .unwrap()
            .is_empty()
    );

    promote_staged(&store).unwrap();
    promote_staged(&store).unwrap();

    assert_eq!(
        CoreRecords::new(&store).unwrap().downloads().unwrap().len(),
        1
    );
}

#[test]
fn archive_failure_is_reported_and_leaves_the_source_for_retry() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join(BUNDLE_FILE);
    let blocked = temp.path().join("bridge-archive");
    let store = Store::in_memory().unwrap();

    fs::write(&source, V14).unwrap();
    fs::write(&blocked, b"blocked").unwrap();

    let first = first_launch(&store, temp.path()).unwrap().unwrap();

    assert!(matches!(first.archive, Err(ArchiveError::Directory(_))));
    assert_eq!(first.report.count(Section::Profiles).imported, 1);
    assert!(source.exists());

    fs::remove_file(blocked).unwrap();

    let second = first_launch(&store, temp.path()).unwrap().unwrap();

    assert_eq!(second.report.count(Section::Profiles).unchanged, 1);
    assert_eq!(fs::read(second.archive.unwrap()).unwrap(), V14);
    assert!(!source.exists());
}

#[test]
fn later_native_setting_conflict_rolls_back_new_sections() {
    let store = Store::in_memory().unwrap();
    let initial = Bundle::from_json(V14).unwrap();
    let mut conflicting = initial.clone();

    let mut extra = conflicting.data.profiles[0].clone();

    extra.id = "new-profile".into();
    conflicting.data.profiles.insert(0, extra);
    conflicting.data.settings.push(akaru_export::Setting {
        profile_id: None,
        key: "hide_spoilers".into(),
        value: akaru_export::PreferenceValue::Bool(true),
    });

    import_bundle(&store, initial).unwrap();

    assert!(matches!(
        import_bundle(&store, conflicting),
        Err(BridgeError::Conflict(Section::Settings))
    ));
    assert!(
        CoreRecords::new(&store)
            .unwrap()
            .profile_details(&ProfileId::new("new-profile"))
            .unwrap()
            .is_none()
    );
    assert!(read_imported(&store).unwrap().settings.is_empty());
}

#[tokio::test]
async fn existing_core_profile_rows_are_still_readable() {
    #[derive(serde::Deserialize, Serialize)]
    struct OldProfile {
        id: ProfileId,
        display_name: String,
        plex_home_user_uuid: Option<String>,
        created_at: Timestamp,
        pin: Option<akaru_secrets::SecretId>,
    }

    impl Record for OldProfile {}

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("core.redb");
    let id = ProfileId::new("existing");

    {
        let store = Store::open(&path).unwrap();
        let write = store.write().unwrap();
        let old_profiles: TableSpec<&str, OldProfile> = TableSpec::new("profiles");

        write
            .open(&old_profiles)
            .unwrap()
            .insert(
                id.as_str(),
                &OldProfile {
                    id: id.clone(),
                    display_name: "Existing".into(),
                    plex_home_user_uuid: None,
                    created_at: Timestamp::from_unix_millis(100),
                    pin: None,
                },
            )
            .unwrap();
        write.commit().unwrap();
    }

    let scope = AppScope::open(path, Arc::new(MemorySecretStore::default()))
        .await
        .unwrap();

    assert_eq!(scope.current_profile().unwrap().profile().id, id);
    assert_eq!(
        scope
            .records()
            .unwrap()
            .profile_details(&id)
            .unwrap()
            .unwrap()
            .kind,
        ProfileKind::Local
    );
}
