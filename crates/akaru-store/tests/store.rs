use std::{hint::black_box, time::Instant};

use akaru_store::{Record, RecordError, Store, StoreError, TableSpec};
use serde::{Deserialize, Serialize};

const LEGACY: TableSpec<u64, LegacyRow> = TableSpec::new("migration");
const CURRENT: TableSpec<u64, Row> = TableSpec::new("migration");
const BENCHMARK: TableSpec<u64, Row> = TableSpec::new("benchmark");

#[derive(Deserialize, Serialize)]
struct LegacyRow(String);

impl Record for LegacyRow {}

#[derive(Debug, PartialEq, Deserialize, Serialize)]
struct Row {
    name: String,
    duration_ms: u32,
}

impl Record for Row {
    const VERSION: u16 = 2;

    fn upgrade(version: u16, payload: &[u8]) -> Result<Self, RecordError> {
        match version {
            1 => {
                let LegacyRow(name) = RecordError::decode(payload)?;

                Ok(Self {
                    name,
                    duration_ms: 0,
                })
            }
            found => Err(RecordError::UnsupportedVersion {
                found,
                current: Self::VERSION,
            }),
        }
    }
}

#[test]
fn old_rows_upgrade_and_explicit_migration_is_idempotent() -> Result<(), StoreError> {
    let store = Store::in_memory()?;
    let write = store.write()?;

    write.open(&LEGACY)?.insert(1, &LegacyRow("Title".into()))?;
    write.commit()?;

    let old_snapshot = store.read()?;
    let row = old_snapshot.open(&CURRENT)?.get(1)?;
    let write = store.write()?;
    let changed = write.open(&CURRENT)?.migrate()?;

    assert_eq!(
        row,
        Some(Row {
            name: "Title".into(),
            duration_ms: 0
        })
    );
    assert_eq!(changed, 1);

    write.commit()?;

    let old_read = old_snapshot.open(&LEGACY)?.get(1)?;
    let new_read = store.read()?.open(&LEGACY)?.get(1);
    let unchanged = store.write()?.open(&CURRENT)?.migrate()?;

    assert!(old_read.is_some());
    assert!(matches!(
        new_read,
        Err(StoreError::Record {
            source: RecordError::UnsupportedVersion {
                found: 2,
                current: 1
            },
            ..
        })
    ));
    assert_eq!(unchanged, 0);

    Ok(())
}

#[test]
fn one_row_is_saved_and_loaded_without_creating_missing_tables() -> Result<(), StoreError> {
    let store = Store::in_memory()?;
    let row = Row {
        name: "Title".into(),
        duration_ms: 90,
    };

    let missing_table = store.load(&CURRENT, 1)?;
    let still_missing = store.read()?.open_if_exists(&CURRENT)?.is_none();

    assert_eq!(missing_table, None);
    assert!(still_missing);

    store.save(&CURRENT, 1, &row)?;

    let saved = store.load(&CURRENT, 1)?;
    let missing_row = store.load(&CURRENT, 2)?;
    let newer_than_schema = store.load(&LEGACY, 1);

    assert_eq!(CURRENT.name(), "migration");
    assert_eq!(saved, Some(row));
    assert_eq!(missing_row, None);
    assert!(matches!(
        newer_than_schema,
        Err(StoreError::Record {
            table: "migration",
            source: RecordError::UnsupportedVersion {
                found: 2,
                current: 1
            }
        })
    ));

    Ok(())
}

#[test]
fn dropping_a_write_rolls_back() -> Result<(), StoreError> {
    let store = Store::in_memory()?;
    let initial = store.write()?;

    drop(initial.open(&CURRENT)?);
    initial.commit()?;

    let write = store.write()?;

    write.open(&CURRENT)?.insert(
        1,
        &Row {
            name: "Discarded".into(),
            duration_ms: 0,
        },
    )?;
    drop(write);

    assert_eq!(store.read()?.open(&CURRENT)?.get(1)?, None);

    Ok(())
}

#[test]
#[ignore = "one-million-row release benchmark"]
fn million_rows() -> Result<(), Box<dyn std::error::Error>> {
    const ROWS: u64 = 1_000_000;
    const POINT_READS: u64 = 100_000;
    const SCAN: std::ops::Range<u64> = 100_000..900_000;

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("akaru.redb");
    let store = Store::open(&path)?;
    let row = Row {
        name: "Synthetic catalog title".into(),
        duration_ms: 1_440_000,
    };
    let start = Instant::now();
    let write = store.write()?;

    {
        let mut table = write.open(&BENCHMARK)?;

        for key in 0..ROWS {
            table.insert(key, &row)?;
        }
    }

    write.commit()?;

    let insert = start.elapsed();
    let read = store.read()?;
    let table = read.open(&BENCHMARK)?;
    let start = Instant::now();

    for index in 0..POINT_READS {
        let key = index * 7919 % ROWS;

        assert_eq!(black_box(table.get(key)?).as_ref(), Some(&row));
    }

    let point = start.elapsed();
    let start = Instant::now();
    let count = table.range(SCAN)?.try_fold(0_u64, |count, result| {
        let (key, value) = result?;

        black_box((key.value(), value));

        Ok::<_, StoreError>(count + 1)
    })?;
    let scan = start.elapsed();

    assert_eq!(count, SCAN.end - SCAN.start);

    drop(table);
    drop(read);
    drop(store);

    let start = Instant::now();
    let reopened = Store::open(&path)?;
    let reopen = start.elapsed();
    let size = path.metadata()?.len();

    assert_eq!(reopened.read()?.open(&BENCHMARK)?.get(ROWS - 1)?, Some(row));

    println!("insert and commit ({ROWS}): {insert:?}");
    println!(
        "point reads ({POINT_READS}): {point:?}, {:?}/read",
        point / POINT_READS as u32
    );
    println!(
        "range scan ({count}): {scan:?}, {:?}/row",
        scan / count as u32
    );
    println!("reopen: {reopen:?}");
    println!("database bytes: {size}");

    Ok(())
}
