use akaru_store::{Record, Store, StoreError, TableSpec};
use akaru_types::ProfileId;

use crate::{QueueItem, Rule, ScoringProfile, Settings};

pub const SETTINGS: TableSpec<&str, Settings> = TableSpec::new("autodl.settings");
const RULES: TableSpec<(&str, u64), Rule> = TableSpec::new("autodl.rules");
const PROFILES: TableSpec<(&str, u64), ScoringProfile> = TableSpec::new("autodl.profiles");
const QUEUE: TableSpec<(&str, u64), QueueItem> = TableSpec::new("autodl.queue");

impl Record for Settings {}
impl Record for Rule {}
impl Record for ScoringProfile {}
impl Record for QueueItem {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Configuration {
    pub rules: Vec<Rule>,
    pub profiles: Vec<ScoringProfile>,
}

pub struct Repository<'a> {
    store: &'a Store,
    profile: &'a str,
}

impl<'a> Repository<'a> {
    pub fn new(store: &'a Store, profile: &'a ProfileId) -> Self {
        Self {
            store,
            profile: profile.as_str(),
        }
    }

    pub fn configuration(&self) -> Result<Configuration, StoreError> {
        Ok(Configuration {
            rules: self.list(&RULES)?,
            profiles: self.list(&PROFILES)?,
        })
    }

    pub fn queue(&self) -> Result<Vec<QueueItem>, StoreError> {
        self.list(&QUEUE)
    }

    pub fn save_rule(&self, rule: &Rule) -> Result<(), StoreError> {
        self.save(&RULES, rule.id, rule)
    }

    pub fn remove_rule(&self, id: u64) -> Result<(), StoreError> {
        self.remove(&RULES, id)
    }

    pub fn save_profile(&self, profile: &ScoringProfile) -> Result<(), StoreError> {
        self.save(&PROFILES, profile.id, profile)
    }

    pub fn remove_profile(&self, id: u64) -> Result<(), StoreError> {
        self.remove(&PROFILES, id)
    }

    pub fn save_item(&self, item: &QueueItem) -> Result<(), StoreError> {
        self.save(&QUEUE, item.id, item)
    }

    fn list<T: Record>(&self, table: &TableSpec<(&str, u64), T>) -> Result<Vec<T>, StoreError> {
        let read = self.store.read()?;
        let Some(table) = read.open_if_exists(table)? else {
            return Ok(Vec::new());
        };

        table
            .range((self.profile, 0)..=(self.profile, u64::MAX))?
            .map(|entry| entry.map(|(_, value)| value))
            .collect()
    }

    fn save<T: Record>(
        &self,
        table: &TableSpec<(&str, u64), T>,
        id: u64,
        row: &T,
    ) -> Result<(), StoreError> {
        let write = self.store.write()?;

        write.open(table)?.insert((self.profile, id), row)?;
        write.commit()
    }

    fn remove<T: Record>(
        &self,
        table: &TableSpec<(&str, u64), T>,
        id: u64,
    ) -> Result<(), StoreError> {
        let write = self.store.write()?;

        write.open(table)?.remove((self.profile, id))?;
        write.commit()
    }
}
