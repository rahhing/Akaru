mod moving_home;
mod read_cache;
use std::{borrow::Borrow, marker::PhantomData, path::Path};

pub use moving_home::{present_path, remembered_path};
pub use read_cache::ReadCache;
use redb::{
    AccessGuard, Database, Key, KeyRange, Range, ReadOnlyTable, ReadableDatabase, ReadableTable,
    Table, TableDefinition, backends::InMemoryBackend,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub trait Record: Serialize + DeserializeOwned {
    const VERSION: u16 = 1;

    fn upgrade(version: u16, _payload: &[u8]) -> Result<Self, RecordError> {
        Err(RecordError::UnsupportedVersion {
            found: version,
            current: Self::VERSION,
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error("invalid record payload")]
    Decode(#[source] postcard::Error),
    #[error("record payload has trailing bytes")]
    TrailingBytes,
    #[error("unsupported record version {found} for schema {current}")]
    UnsupportedVersion { found: u16, current: u16 },
}

impl RecordError {
    pub fn decode<T: DeserializeOwned>(payload: &[u8]) -> Result<T, Self> {
        let (record, rest) = postcard::take_from_bytes(payload).map_err(Self::Decode)?;

        if !rest.is_empty() {
            return Err(Self::TrailingBytes);
        }

        Ok(record)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("could not open database")]
    Database(#[from] redb::DatabaseError),
    #[error("could not begin transaction")]
    Begin(#[from] redb::TransactionError),
    #[error("could not open table")]
    Table(#[from] redb::TableError),
    #[error("could not access table storage")]
    Storage(#[from] redb::StorageError),
    #[error("could not commit transaction")]
    Commit(#[from] redb::CommitError),
    #[error("could not encode record payload")]
    EncodePayload(#[source] postcard::Error),
    #[error("could not encode record envelope")]
    EncodeEnvelope(#[source] postcard::Error),
    #[error("invalid record envelope")]
    Envelope(#[source] RecordError),
    #[error("could not decode record from table {table}")]
    Record {
        table: &'static str,
        #[source]
        source: RecordError,
    },
}

#[derive(Deserialize, Serialize)]
struct Envelope<'a> {
    schema_version: u16,
    payload: &'a [u8],
}

fn encode<R: Record>(record: &R) -> Result<Vec<u8>, StoreError> {
    let payload = postcard::to_allocvec(record).map_err(StoreError::EncodePayload)?;

    postcard::to_allocvec(&Envelope {
        schema_version: R::VERSION,
        payload: &payload,
    })
    .map_err(StoreError::EncodeEnvelope)
}

fn envelope(bytes: &[u8]) -> Result<Envelope<'_>, StoreError> {
    let (value, rest) = postcard::take_from_bytes(bytes)
        .map_err(|error| StoreError::Envelope(RecordError::Decode(error)))?;

    if !rest.is_empty() {
        return Err(StoreError::Envelope(RecordError::TrailingBytes));
    }

    Ok(value)
}

fn decode<R: Record>(name: &'static str, bytes: &[u8]) -> Result<R, StoreError> {
    let Envelope {
        schema_version,
        payload,
    } = envelope(bytes)?;

    match schema_version.cmp(&R::VERSION) {
        std::cmp::Ordering::Equal => RecordError::decode(payload),
        std::cmp::Ordering::Less => R::upgrade(schema_version, payload),
        std::cmp::Ordering::Greater => Err(RecordError::UnsupportedVersion {
            found: schema_version,
            current: R::VERSION,
        }),
    }
    .map_err(|source| StoreError::Record {
        table: name,
        source,
    })
}

pub struct TableSpec<K: Key + 'static, R> {
    name: &'static str,
    raw: TableDefinition<'static, K, &'static [u8]>,
    record: PhantomData<fn() -> R>,
}

impl<K: Key, R> TableSpec<K, R> {
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            raw: TableDefinition::new(name),
            record: PhantomData,
        }
    }

    pub const fn name(&self) -> &'static str {
        self.name
    }
}

pub struct Store(Database);

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        Ok(Self(Database::create(path)?))
    }

    pub fn in_memory() -> Result<Self, StoreError> {
        Ok(Self(
            Database::builder().create_with_backend(InMemoryBackend::new())?,
        ))
    }

    pub fn read(&self) -> Result<ReadTransaction, StoreError> {
        Ok(ReadTransaction(self.0.begin_read()?))
    }

    pub fn write(&self) -> Result<WriteTransaction, StoreError> {
        Ok(WriteTransaction(self.0.begin_write()?))
    }

    pub fn load<'k, K: Key, R: Record>(
        &self,
        spec: &TableSpec<K, R>,
        key: impl Borrow<K::SelfType<'k>>,
    ) -> Result<Option<R>, StoreError> {
        match self.read()?.open_if_exists(spec)? {
            Some(table) => table.get(key),
            None => Ok(None),
        }
    }

    pub fn save<'k, K: Key, R: Record>(
        &self,
        spec: &TableSpec<K, R>,
        key: impl Borrow<K::SelfType<'k>>,
        record: &R,
    ) -> Result<(), StoreError> {
        let write = self.write()?;

        write.open(spec)?.insert(key, record)?;
        write.commit()
    }
}

pub struct ReadTransaction(redb::ReadTransaction);

impl ReadTransaction {
    pub fn open_if_exists<K: Key, R: Record>(
        &self,
        spec: &TableSpec<K, R>,
    ) -> Result<Option<ReadTable<K, R>>, StoreError> {
        match self.open(spec) {
            Ok(table) => Ok(Some(table)),
            Err(StoreError::Table(redb::TableError::TableDoesNotExist(_))) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn open<K: Key, R: Record>(
        &self,
        spec: &TableSpec<K, R>,
    ) -> Result<ReadTable<K, R>, StoreError> {
        Ok(ReadTable {
            name: spec.name,
            raw: self.0.open_table(spec.raw)?,
            record: PhantomData,
        })
    }
}

pub struct WriteTransaction(redb::WriteTransaction);

impl WriteTransaction {
    pub fn open<K: Key, R: Record>(
        &self,
        spec: &TableSpec<K, R>,
    ) -> Result<WriteTable<'_, K, R>, StoreError> {
        Ok(WriteTable {
            name: spec.name,
            raw: self.0.open_table(spec.raw)?,
            record: PhantomData,
        })
    }

    pub fn commit(self) -> Result<(), StoreError> {
        Ok(self.0.commit()?)
    }
}

pub struct ReadTable<K: Key + 'static, R> {
    name: &'static str,
    raw: ReadOnlyTable<K, &'static [u8]>,
    record: PhantomData<fn() -> R>,
}

impl<K: Key, R: Record> ReadTable<K, R> {
    pub fn get<'k>(&self, key: impl Borrow<K::SelfType<'k>>) -> Result<Option<R>, StoreError> {
        self.raw
            .get(key)?
            .map(|bytes| decode(self.name, bytes.value()))
            .transpose()
    }

    pub fn range(&self, range: impl KeyRange<K>) -> Result<RecordRange<'_, K, R>, StoreError> {
        Ok(RecordRange {
            name: self.name,
            raw: self.raw.range(range)?,
            record: PhantomData,
        })
    }
}

pub struct RecordRange<'a, K: Key + 'static, R> {
    name: &'static str,
    raw: Range<'a, K, &'static [u8]>,
    record: PhantomData<fn() -> R>,
}

impl<'a, K: Key, R: Record> Iterator for RecordRange<'a, K, R> {
    type Item = Result<(AccessGuard<'a, K>, R), StoreError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.raw.next().map(|row| {
            let (key, bytes) = row?;

            Ok((key, decode(self.name, bytes.value())?))
        })
    }
}

pub struct WriteTable<'a, K: Key + 'static, R> {
    name: &'static str,
    raw: Table<'a, K, &'static [u8]>,
    record: PhantomData<fn() -> R>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertOutcome {
    Inserted,
    Unchanged,
    Conflict,
}

impl<K: Key, R: Record> WriteTable<'_, K, R> {
    pub fn get<'k>(&self, key: impl Borrow<K::SelfType<'k>>) -> Result<Option<R>, StoreError> {
        self.raw
            .get(key)?
            .map(|bytes| decode(self.name, bytes.value()))
            .transpose()
    }

    pub fn insert<'k>(
        &mut self,
        key: impl Borrow<K::SelfType<'k>>,
        record: &R,
    ) -> Result<(), StoreError> {
        let bytes = encode(record)?;

        self.raw.insert(key, bytes.as_slice())?;

        Ok(())
    }

    pub fn insert_or_compare<'k>(
        &mut self,
        key: impl Borrow<K::SelfType<'k>>,
        record: &R,
    ) -> Result<InsertOutcome, StoreError>
    where
        R: PartialEq,
    {
        match self.get(key.borrow())? {
            Some(existing) if &existing == record => Ok(InsertOutcome::Unchanged),
            Some(_) => Ok(InsertOutcome::Conflict),
            None => {
                self.insert(key, record)?;

                Ok(InsertOutcome::Inserted)
            }
        }
    }

    pub fn range(&self, range: impl KeyRange<K>) -> Result<RecordRange<'_, K, R>, StoreError> {
        Ok(RecordRange {
            name: self.name,
            raw: self.raw.range(range)?,
            record: PhantomData,
        })
    }

    pub fn remove<'k>(&mut self, key: impl Borrow<K::SelfType<'k>>) -> Result<bool, StoreError> {
        Ok(self.raw.remove(key)?.is_some())
    }

    pub fn migrate(&mut self) -> Result<usize, StoreError> {
        let mut upgrades = Vec::new();

        for row in self.raw.iter()? {
            let (key, bytes) = row?;
            let bytes = bytes.value();

            if envelope(bytes)?.schema_version != R::VERSION {
                let key = K::as_bytes(&key.value()).as_ref().to_vec();
                let upgraded = encode(&decode::<R>(self.name, bytes)?)?;

                upgrades.push((key, upgraded));
            }
        }

        for (key, value) in &upgrades {
            self.raw.insert(K::from_bytes(key), value.as_slice())?;
        }

        Ok(upgrades.len())
    }
}
