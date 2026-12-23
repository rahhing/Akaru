use akaru_types::ProfileId;

use super::{DownloadEngine, META, META_KEY, SYNC_RULE_LINKS, SYNC_RULES};
use crate::{
    error::DownloadEngineError,
    model::{SyncRuleLink, SyncRuleRecord},
};

impl DownloadEngine {
    pub fn list_sync_rules(
        &self,
        profile_id: &ProfileId,
    ) -> Result<Vec<SyncRuleRecord>, DownloadEngineError> {
        let read = self.inner.store.read()?;
        let Some(table) = read.open_if_exists(&SYNC_RULES)? else {
            return Ok(Vec::new());
        };
        let prefix = profile_id.as_str();
        let mut rules = Vec::new();

        for row in table.range((prefix, 0)..)? {
            let (key, rule) = row?;

            if key.value().0 != prefix {
                break;
            }

            rules.push(rule);
        }

        Ok(rules)
    }

    pub fn upsert_sync_rule(
        &self,
        mut rule: SyncRuleRecord,
    ) -> Result<SyncRuleRecord, DownloadEngineError> {
        let write = self.inner.store.write()?;
        let mut meta_table = write.open(&META)?;
        let mut rules_table = write.open(&SYNC_RULES)?;

        if rule.id == 0 {
            let mut meta = self.inner.meta.write();

            rule.id = meta.next_rule_id;
            meta.next_rule_id = meta.next_rule_id.saturating_add(1);
            meta_table.insert(META_KEY, &*meta)?;
        }

        rules_table.insert((rule.profile_id.as_str(), rule.id), &rule)?;
        drop(rules_table);
        drop(meta_table);
        write.commit()?;

        Ok(rule)
    }

    pub fn delete_sync_rule(
        &self,
        profile_id: &ProfileId,
        rule_id: u64,
    ) -> Result<(), DownloadEngineError> {
        let write = self.inner.store.write()?;
        let mut rules_table = write.open(&SYNC_RULES)?;
        let mut links_table = write.open(&SYNC_RULE_LINKS)?;

        if !rules_table.remove((profile_id.as_str(), rule_id))? {
            return Err(DownloadEngineError::SyncRuleNotFound(rule_id));
        }

        let link_keys: Vec<_> = links_table
            .range((rule_id, "", "")..)?
            .take_while(|row| row.as_ref().is_ok_and(|(key, _)| key.value().0 == rule_id))
            .filter_map(|row| {
                let (key, _) = row.ok()?;
                let (id, prof, item) = key.value();

                Some((id, prof.to_owned(), item.to_owned()))
            })
            .collect();

        for (id, prof, item) in link_keys {
            links_table.remove((id, prof.as_str(), item.as_str()))?;
        }

        drop(links_table);
        drop(rules_table);
        write.commit()?;

        Ok(())
    }

    pub fn link_sync_rule_download(
        &self,
        rule_id: u64,
        profile_id: &ProfileId,
        download_global_key: &str,
    ) -> Result<(), DownloadEngineError> {
        let write = self.inner.store.write()?;
        let mut links = write.open(&SYNC_RULE_LINKS)?;

        links.insert(
            (rule_id, profile_id.as_str(), download_global_key),
            &SyncRuleLink {
                sync_rule_id: rule_id,
                profile_id: profile_id.clone(),
                download_global_key: download_global_key.to_owned(),
            },
        )?;
        drop(links);
        write.commit()?;

        Ok(())
    }

    pub fn sync_rule_downloads(
        &self,
        rule_id: u64,
        profile_id: &ProfileId,
    ) -> Result<Vec<String>, DownloadEngineError> {
        let read = self.inner.store.read()?;
        let Some(table) = read.open_if_exists(&SYNC_RULE_LINKS)? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();

        for row in table.range((rule_id, profile_id.as_str(), "")..)? {
            let (key, link) = row?;

            if key.value().0 != rule_id || key.value().1 != profile_id.as_str() {
                break;
            }

            out.push(link.download_global_key);
        }

        Ok(out)
    }

    pub fn unlink_sync_rule_download(
        &self,
        rule_id: u64,
        profile_id: &ProfileId,
        download_global_key: &str,
    ) -> Result<(), DownloadEngineError> {
        let write = self.inner.store.write()?;
        let mut links = write.open(&SYNC_RULE_LINKS)?;

        links.remove((rule_id, profile_id.as_str(), download_global_key))?;
        drop(links);
        write.commit()?;

        Ok(())
    }
}
