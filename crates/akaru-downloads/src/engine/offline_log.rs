use akaru_types::ProfileId;

use super::{DownloadEngine, META, META_KEY, OFFLINE_OPS};
use crate::{
    error::DownloadEngineError,
    model::{NewOfflineOp, OfflineOpAction, OfflineProgressOp},
};

impl DownloadEngine {
    pub fn record_offline_op(
        &self,
        input: NewOfflineOp,
    ) -> Result<OfflineProgressOp, DownloadEngineError> {
        Ok(self.replace_offline_progress(input, None)?)
    }

    pub fn replace_offline_progress(
        &self,
        input: NewOfflineOp,
        previous: Option<u64>,
    ) -> Result<OfflineProgressOp, akaru_store::StoreError> {
        let write = self.inner.store.write()?;
        let mut meta_table = write.open(&META)?;
        let mut ops_table = write.open(&OFFLINE_OPS)?;
        let mut meta = self.inner.meta.write();

        let revision = meta.next_revision;

        meta.next_revision = meta.next_revision.saturating_add(1);

        let op = OfflineProgressOp {
            revision,
            profile_id: input.profile_id,
            item: input.item,
            server_id: input.server_id,
            server_item_id: input.server_item_id,
            scope: input.scope,
            action: input.action,
            occurred_at: input.occurred_at,
        };

        meta_table.insert(META_KEY, &*meta)?;
        if let Some(previous) = previous
            && let Some(old) = ops_table.get(previous)?
            && matches!(old.action, OfflineOpAction::Progress { .. })
            && old.profile_id == op.profile_id
            && old.server_id == op.server_id
            && old.server_item_id == op.server_item_id
            && old.item == op.item
            && old.scope == op.scope
        {
            ops_table.remove(previous)?;
        }
        ops_table.insert(revision, &op)?;
        drop(ops_table);
        drop(meta_table);
        write.commit()?;

        Ok(op)
    }

    pub fn pending_offline_ops(
        &self,
        profile_id: Option<&ProfileId>,
    ) -> Result<Vec<OfflineProgressOp>, DownloadEngineError> {
        let read = self.inner.store.read()?;
        let Some(table) = read.open_if_exists(&OFFLINE_OPS)? else {
            return Ok(Vec::new());
        };
        let mut ops = Vec::new();

        for row in table.range(..)? {
            let (_, op) = row?;

            if profile_id.is_none_or(|id| &op.profile_id == id) {
                ops.push(op);
            }
        }

        Ok(ops)
    }

    pub fn remove_offline_ops(&self, revisions: &[u64]) -> Result<(), DownloadEngineError> {
        if revisions.is_empty() {
            return Ok(());
        }

        let write = self.inner.store.write()?;
        let mut table = write.open(&OFFLINE_OPS)?;

        for &revision in revisions {
            table.remove(revision)?;
        }

        drop(table);
        write.commit()?;

        Ok(())
    }
}
