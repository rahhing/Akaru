use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Bound,
};

use satra_store::{
    Record, RecordRange, Store, StoreError, TableSpec, WriteTable, WriteTransaction,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    schema::{BridgeData, Bundle, FORMAT_VERSION},
    validate::validate,
};

const BRIDGE: TableSpec<(&str, &str), StoredRow> = TableSpec::new("satra2_bridge_v1");

#[derive(Deserialize, Serialize)]
struct StoredRow(Vec<u8>);

impl Record for StoredRow {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Profiles,
    Connections,
    ProfileConnections,
    Settings,
    HiddenLibraries,
    ScopedPlayerPreferences,
    LocalPlayHistory,
    OfflineProgressQueue,
    TrackerWriteQueues,
    SyncRules,
    SyncRuleDownloads,
    Downloads,
    DownloadOwners,
    Theme,
}

impl Section {
    const fn key(self) -> &'static str {
        match self {
            Self::Profiles => "profiles",
            Self::Connections => "connections",
            Self::ProfileConnections => "profile_connections",
            Self::Settings => "settings",
            Self::HiddenLibraries => "hidden_libraries",
            Self::ScopedPlayerPreferences => "scoped_player_preferences",
            Self::LocalPlayHistory => "local_play_history",
            Self::OfflineProgressQueue => "offline_progress_queue",
            Self::TrackerWriteQueues => "tracker_write_queues",
            Self::SyncRules => "sync_rules",
            Self::SyncRuleDownloads => "sync_rule_downloads",
            Self::Downloads => "downloads",
            Self::DownloadOwners => "download_owners",
            Self::Theme => "theme",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub imported: usize,
    pub unchanged: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub source_schema: u16,
    pub sections: BTreeMap<Section, Count>,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("invalid export JSON")]
    Decode(#[source] serde_json::Error),
    #[error("unsupported export version {0}")]
    Version(u16),
    #[error("could not encode an import key for {section:?}")]
    Key {
        section: Section,
        #[source]
        source: serde_json::Error,
    },
    #[error("could not encode an imported record for {section:?}")]
    Encode {
        section: Section,
        #[source]
        source: serde_json::Error,
    },
    #[error("could not decode a saved import record for {section:?}")]
    Read {
        section: Section,
        #[source]
        source: serde_json::Error,
    },
    #[error("entry in {section:?} has a duplicate key")]
    Duplicate { section: Section },
    #[error("existing import record conflicts with a row in {section:?}")]
    Conflict { section: Section },
    #[error("entry in {section:?} has an empty {field}")]
    Empty {
        section: Section,
        field: &'static str,
    },
    #[error("entry in {section:?} references missing profile {id}")]
    Profile { section: Section, id: String },
    #[error("entry in {section:?} references missing or incompatible connection {id}")]
    Connection { section: Section, id: String },
    #[error("entry in {section:?} references missing download {id}")]
    Download { section: Section, id: String },
    #[error("sync rule download references missing rule {id} for its profile")]
    SyncRule { id: u64 },
    #[error("setting {key} has a disallowed key, scope or storage type")]
    Setting { key: String },
    #[error("invalid or credential-bearing URL in {section:?} field {field}")]
    Url {
        section: Section,
        field: &'static str,
    },
    #[error("invalid scoped player preference {property}")]
    PlayerPreference { property: &'static str },
    #[error("invalid download status {status}")]
    DownloadStatus { status: u8 },
    #[error("invalid download progress {progress}")]
    DownloadProgress { progress: u8 },
    #[error("MD5 tag does not match the download global key {global_key}")]
    DownloadTag { global_key: String },
    #[error("invalid theme palette color {field}")]
    Palette { field: &'static str },
    #[error("bridge storage operation failed")]
    Store(#[from] StoreError),
}

impl ImportReport {
    pub fn count(&self, section: Section) -> Count {
        self.sections.get(&section).copied().unwrap_or_default()
    }
}

pub fn import(store: &Store, bundle: &Bundle) -> Result<ImportReport, ImportError> {
    let tx = store.write()?;
    let report = import_in(&tx, bundle)?;

    tx.commit()?;

    Ok(report)
}

pub fn import_in(tx: &WriteTransaction, bundle: &Bundle) -> Result<ImportReport, ImportError> {
    if bundle.format_version != FORMAT_VERSION {
        return Err(ImportError::Version(bundle.format_version));
    }

    let data = &bundle.data;

    validate(data)?;

    let mut report = ImportReport {
        source_schema: bundle.source_schema,
        ..ImportReport::default()
    };

    {
        let mut table = tx.open(&BRIDGE)?;

        let mut writer = Writer {
            table: &mut table,
            report: &mut report,
        };

        writer.section(Section::Profiles, &data.profiles, |row| &row.id)?;
        writer.section(Section::Connections, &data.connections, |row| &row.id)?;
        writer.section(
            Section::ProfileConnections,
            &data.profile_connections,
            |row| (&row.profile_id, &row.connection_id),
        )?;
        writer.section(Section::Settings, &data.settings, |row| {
            (&row.profile_id, &row.key)
        })?;
        writer.section(Section::HiddenLibraries, &data.hidden_libraries, |row| {
            (&row.profile_id, &row.library_global_key)
        })?;
        writer.section(
            Section::ScopedPlayerPreferences,
            &data.scoped_player_preferences,
            |row| (row.value.property(), &row.scope_key),
        )?;
        writer.section(Section::LocalPlayHistory, &data.local_play_history, |row| {
            &row.global_key
        })?;
        writer.section(
            Section::OfflineProgressQueue,
            &data.offline_progress_queue,
            |row| (&row.profile_id, &row.server_id, row.id),
        )?;
        writer.section(
            Section::TrackerWriteQueues,
            &data.tracker_write_queues,
            |row| &row.profile_id,
        )?;
        writer.section(Section::SyncRules, &data.sync_rules, |row| {
            (&row.profile_id, row.id)
        })?;
        writer.section(
            Section::SyncRuleDownloads,
            &data.sync_rule_downloads,
            |row| (row.sync_rule_id, &row.profile_id, &row.download_global_key),
        )?;
        writer.section(Section::Downloads, &data.downloads, |row| &row.global_key)?;
        writer.section(Section::DownloadOwners, &data.download_owners, |row| {
            (&row.profile_id, &row.global_key)
        })?;
        writer.section(Section::Theme, bundle.data.theme.as_slice(), |_| ())?;
    }

    Ok(report)
}

struct Writer<'a, 'tx> {
    table: &'a mut WriteTable<'tx, (&'static str, &'static str), StoredRow>,
    report: &'a mut ImportReport,
}

impl Writer<'_, '_> {
    fn section<'a, Row: Serialize, Key: Serialize>(
        &mut self,
        section: Section,
        rows: &'a [Row],
        key: impl Fn(&'a Row) -> Key,
    ) -> Result<(), ImportError> {
        let mut keys = BTreeSet::new();
        let mut count = Count::default();

        for row in rows {
            let key = serde_json::to_string(&key(row))
                .map_err(|source| ImportError::Key { section, source })?;
            let row = StoredRow(
                serde_json::to_vec(row)
                    .map_err(|source| ImportError::Encode { section, source })?,
            );

            if !keys.insert(key.clone()) {
                return Err(ImportError::Duplicate { section });
            }

            let key = (section.key(), key.as_str());

            match self.table.get(key)? {
                Some(existing) if existing.0 == row.0 => count.unchanged += 1,
                Some(_) => return Err(ImportError::Conflict { section }),
                None => {
                    self.table.insert(key, &row)?;
                    count.imported += 1;
                }
            }
        }

        self.report.sections.insert(section, count);

        Ok(())
    }
}

fn read_section<T: DeserializeOwned>(
    section: Section,
    range: RecordRange<'_, (&'static str, &'static str), StoredRow>,
) -> Result<Vec<T>, ImportError> {
    let mut rows = Vec::new();

    for row in range {
        let (key, stored) = row?;

        if key.value().0 != section.key() {
            break;
        }

        rows.push(
            serde_json::from_slice(&stored.0)
                .map_err(|source| ImportError::Read { section, source })?,
        );
    }

    Ok(rows)
}

pub fn read_imported(store: &Store) -> Result<BridgeData, ImportError> {
    let tx = store.read()?;
    let Some(table) = tx.open_if_exists(&BRIDGE)? else {
        return Ok(BridgeData::default());
    };

    read_data(|section| table.range((Bound::Included((section.key(), "")), Bound::Unbounded)))
}

pub fn read_imported_in(tx: &WriteTransaction) -> Result<BridgeData, ImportError> {
    let table = tx.open(&BRIDGE)?;

    read_data(|section| table.range((Bound::Included((section.key(), "")), Bound::Unbounded)))
}

fn read_data<'a>(
    range: impl Fn(
        Section,
    ) -> Result<RecordRange<'a, (&'static str, &'static str), StoredRow>, StoreError>,
) -> Result<BridgeData, ImportError> {
    let mut offline_progress_queue = read_section::<crate::OfflineProgress>(
        Section::OfflineProgressQueue,
        range(Section::OfflineProgressQueue)?,
    )?;

    offline_progress_queue.sort_by_key(|row| row.id);

    Ok(BridgeData {
        profiles: read_section(Section::Profiles, range(Section::Profiles)?)?,
        connections: read_section(Section::Connections, range(Section::Connections)?)?,
        profile_connections: read_section(
            Section::ProfileConnections,
            range(Section::ProfileConnections)?,
        )?,
        settings: read_section(Section::Settings, range(Section::Settings)?)?,
        hidden_libraries: read_section(Section::HiddenLibraries, range(Section::HiddenLibraries)?)?,
        scoped_player_preferences: read_section(
            Section::ScopedPlayerPreferences,
            range(Section::ScopedPlayerPreferences)?,
        )?,
        local_play_history: read_section(
            Section::LocalPlayHistory,
            range(Section::LocalPlayHistory)?,
        )?,
        offline_progress_queue,
        tracker_write_queues: read_section(
            Section::TrackerWriteQueues,
            range(Section::TrackerWriteQueues)?,
        )?,
        sync_rules: read_section(Section::SyncRules, range(Section::SyncRules)?)?,
        sync_rule_downloads: read_section(
            Section::SyncRuleDownloads,
            range(Section::SyncRuleDownloads)?,
        )?,
        downloads: read_section(Section::Downloads, range(Section::Downloads)?)?,
        download_owners: read_section(Section::DownloadOwners, range(Section::DownloadOwners)?)?,
        theme: read_section(Section::Theme, range(Section::Theme)?)?
            .into_iter()
            .next(),
    })
}
