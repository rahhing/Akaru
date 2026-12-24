use std::{fs, path::PathBuf, sync::Arc};

use akaru_core::{
    AppScope, ProfileDetails, ProfileError, ProfileKind, ProfilePin, ProfileSettings,
    records::{PlayerPreferenceValue, ScopedPlayerPreference},
};
use akaru_secrets::{MemorySecretStore, SecretId, SecretStore, SecretValue};
use akaru_store::{Record, RecordError, Store, TableSpec};
use akaru_types::{ProfileId, Timestamp};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error, ser::SerializeTuple};

const VARIANTS: [&str; 2] = ["default", "custom"];
const PROFILE_ID: &str = "stored";

struct Recorded<const VERSION: u16>(Vec<u8>);

impl<const VERSION: u16> Serialize for Recorded<VERSION> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut bytes = serializer.serialize_tuple(self.0.len())?;

        for byte in &self.0 {
            bytes.serialize_element(byte)?;
        }

        bytes.end()
    }
}

impl<'de, const VERSION: u16> Deserialize<'de> for Recorded<VERSION> {
    fn deserialize<D: Deserializer<'de>>(_: D) -> Result<Self, D::Error> {
        Err(D::Error::custom("recorded bytes are only written"))
    }
}

impl<const V: u16> Record for Recorded<V> {
    const VERSION: u16 = V;
}

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/records")
        .join(name);

    fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn load<R: Record>(version: u16, payload: &[u8]) -> Result<R, RecordError> {
    if version == R::VERSION {
        RecordError::decode(payload)
    } else {
        R::upgrade(version, payload)
    }
}

fn expected_settings(version: u16, variant: &str) -> ProfileSettings {
    let text = fixture(&format!("settings-v{version}-{variant}.json"));

    serde_json::from_slice(&text).unwrap()
}

fn write_recorded<const VERSION: u16>(store: &Store, table: &'static str, payload: Vec<u8>) {
    let table: TableSpec<&str, Recorded<VERSION>> = TableSpec::new(table);
    let write = store.write().unwrap();

    write
        .open(&table)
        .unwrap()
        .insert(PROFILE_ID, &Recorded(payload))
        .unwrap();
    write.commit().unwrap();
}

async fn open_with_profile<const VERSION: u16>(
    payload: Vec<u8>,
    secrets: Arc<MemorySecretStore>,
) -> (tempfile::TempDir, AppScope) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("core.redb");
    let store = Store::open(&path).unwrap();

    write_recorded::<VERSION>(&store, "profiles", payload);
    write_recorded::<10>(&store, "settings", fixture("settings-v10-custom.bin"));
    drop(store);

    (directory, AppScope::open(path, secrets).await.unwrap())
}

async fn check_profile<const VERSION: u16>(variant: &str, details: ProfileDetails) {
    let payload = fixture(&format!("profile-v{VERSION}-{variant}.bin"));
    let secrets = Arc::new(MemorySecretStore::default());
    let customised = variant == "custom";
    let id = ProfileId::new(PROFILE_ID);

    secrets
        .set(
            &SecretId::new("profile/stored/pin").unwrap(),
            &SecretValue::new(b"unreadable".to_vec()),
        )
        .unwrap();

    let (_directory, scope) = open_with_profile::<VERSION>(payload, secrets).await;
    let profiles = scope.list_profiles().await.unwrap();
    let stored = scope.records().unwrap().profile_details(&id).unwrap();

    assert_eq!(profiles.len(), 1, "version {VERSION} {variant}");
    assert_eq!(profiles[0].id, id);
    assert_eq!(profiles[0].display_name, "Stored");
    assert_eq!(
        profiles[0].plex_home_user_uuid.as_deref(),
        customised.then_some("home-user")
    );
    assert_eq!(
        profiles[0].created_at,
        Timestamp::from_unix_millis(1_700_000_000_100)
    );
    assert_eq!(profiles[0].pin_required, customised);
    assert_eq!(stored, Some(details), "version {VERSION} {variant}");

    if customised {
        let pin = ProfilePin::new("0492".into());

        assert!(matches!(
            scope.switch_profile(id, Some(pin)).await,
            Err(ProfileError::VerifierFormat(_))
        ));
    } else {
        assert_eq!(
            scope.current_profile().unwrap().settings(),
            expected_settings(10, "custom")
        );
    }

    scope.shutdown().await;
}

fn customised_details() -> ProfileDetails {
    ProfileDetails {
        avatar_thumb_url: Some("https://example.invalid/thumb".into()),
        sort_order: -3,
        last_used_at: Some(Timestamp::from_unix_millis(1_700_000_000_200)),
        kind: ProfileKind::PlexHome {
            parent_connection_id: Some("connection-1".into()),
            restricted: true,
            admin: false,
            protected: true,
        },
        avatar: Some(Timestamp::from_unix_millis(1_700_000_000_300)),
        set_up_at: Some(Timestamp::from_unix_millis(1_700_000_000_400)),
    }
}

#[test]
fn stored_settings_from_every_version_still_load() {
    for version in 1..=ProfileSettings::VERSION {
        for variant in VARIANTS {
            let payload = fixture(&format!("settings-v{version}-{variant}.bin"));
            let loaded: ProfileSettings = load(version, &payload)
                .unwrap_or_else(|error| panic!("version {version} {variant}: {error:?}"));

            assert_eq!(
                loaded,
                expected_settings(version, variant),
                "version {version} {variant}"
            );
            assert_eq!(loaded.validate(), Ok(()));
        }
    }
}

#[test]
fn settings_backups_from_released_versions_still_import() {
    for version in [10, 11, 12] {
        for variant in VARIANTS {
            let backup = fixture(&format!("backup-v{version}-{variant}.json"));

            assert_eq!(
                ProfileSettings::import(&backup).unwrap(),
                expected_settings(version, variant),
                "version {version} {variant}"
            );
        }
    }
}

#[tokio::test]
async fn stored_profiles_from_every_version_still_open_with_their_settings() {
    let local = ProfileDetails::default();
    let plex_home = ProfileDetails {
        kind: ProfileKind::PlexHome {
            parent_connection_id: None,
            restricted: false,
            admin: false,
            protected: false,
        },
        ..ProfileDetails::default()
    };
    let without_picture = ProfileDetails {
        avatar: None,
        set_up_at: None,
        ..customised_details()
    };

    check_profile::<1>("default", local.clone()).await;
    check_profile::<1>("custom", plex_home).await;
    check_profile::<2>("default", local.clone()).await;
    check_profile::<2>("custom", without_picture).await;
    check_profile::<3>("default", local).await;
    check_profile::<3>("custom", customised_details()).await;
}

#[test]
fn stored_player_preferences_from_every_version_still_load() {
    let expected = |profile_id| ScopedPlayerPreference {
        profile_id,
        scope_key: "series/1".into(),
        updated_at: Timestamp::from_unix_millis(1_700_000_000_100),
        value: PlayerPreferenceValue::ShaderPreset("anime4k".into()),
    };
    let load = |version| {
        load::<ScopedPlayerPreference>(
            version,
            &fixture(&format!("player-preference-v{version}.bin")),
        )
        .unwrap()
    };

    assert_eq!(ScopedPlayerPreference::VERSION, 2);
    assert_eq!(load(1), expected(None));
    assert_eq!(load(2), expected(Some(ProfileId::new(PROFILE_ID))));
}
