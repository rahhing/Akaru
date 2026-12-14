use std::{collections::HashMap, fmt, io, sync::Arc};

use boa_engine::{
    Context, JsArgs, JsNativeError, JsResult, JsString, JsValue, object::builtins::JsArray,
};
use parking_lot::Mutex;

use super::{host, string_arg};

const MAX_KEYS: usize = 4096;
const MAX_KEY_BYTES: usize = 2048;
const MAX_VALUE_BYTES: usize = 2 * 1024 * 1024;
const MAX_STORED_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Default)]
pub struct SharedStore(Arc<Mutex<StoreState>>);

#[derive(Default)]
struct StoreState {
    entries: HashMap<String, (serde_json::Value, usize)>,
    bytes: usize,
}

impl fmt::Debug for SharedStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedStore").finish_non_exhaustive()
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("extension storage limit exceeded")]
pub struct StoreLimit;

struct ByteCounter(usize);

impl io::Write for ByteCounter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_add(data.len())
            .filter(|&size| size <= MAX_VALUE_BYTES)
            .ok_or_else(|| io::Error::other(StoreLimit))?;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SharedStore {
    pub fn get(&self, key: &str) -> Option<serde_json::Value> {
        self.0
            .lock()
            .entries
            .get(key)
            .map(|(value, _)| value.clone())
    }

    pub fn set(&self, key: String, value: serde_json::Value) -> Result<(), StoreLimit> {
        if key.len() > MAX_KEY_BYTES {
            return Err(StoreLimit);
        }
        let mut count = ByteCounter(0);
        serde_json::to_writer(&mut count, &value).map_err(|_| StoreLimit)?;
        let bytes = key.len() + count.0;

        let mut state = self.0.lock();
        let old = state.entries.get(&key).map(|(_, size)| *size);
        let total = state.bytes - old.unwrap_or(0) + bytes;
        if total > MAX_STORED_BYTES || (old.is_none() && state.entries.len() >= MAX_KEYS) {
            return Err(StoreLimit);
        }
        state.entries.insert(key, (value, bytes));
        state.bytes = total;
        Ok(())
    }

    pub fn contains(&self, key: &str) -> bool {
        self.0.lock().entries.contains_key(key)
    }

    pub fn remove(&self, key: &str) -> Option<serde_json::Value> {
        let mut state = self.0.lock();
        let (value, bytes) = state.entries.remove(key)?;
        state.bytes -= bytes;
        Some(value)
    }

    pub fn keys(&self) -> Vec<String> {
        self.0.lock().entries.keys().cloned().collect()
    }

    pub fn clear(&self) {
        let mut state = self.0.lock();
        state.entries.clear();
        state.bytes = 0;
    }
}

pub(super) fn op_get(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let state = host(context)?;
    let key = string_arg(args, 0, context)?;
    match state.services.store.get(&key) {
        Some(value) => JsValue::from_json(&value, context),
        None => Ok(JsValue::undefined()),
    }
}

pub(super) fn op_set(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let state = host(context)?;
    let key = string_arg(args, 0, context)?;
    let value = args
        .get_or_undefined(1)
        .to_json(context)?
        .unwrap_or(serde_json::Value::Null);

    state
        .services
        .store
        .set(key, value)
        .map_err(|error| JsNativeError::range().with_message(error.to_string()))?;
    Ok(JsValue::undefined())
}

pub(super) fn op_has(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let state = host(context)?;
    let key = string_arg(args, 0, context)?;
    Ok(state.services.store.contains(&key).into())
}

pub(super) fn op_remove(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let state = host(context)?;
    let key = string_arg(args, 0, context)?;

    state.services.store.remove(&key);
    Ok(JsValue::undefined())
}

pub(super) fn op_keys(_: &JsValue, _: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let state = host(context)?;
    let keys = state
        .services
        .store
        .keys()
        .into_iter()
        .map(|key| JsValue::from(JsString::from(key.as_str())));
    Ok(JsArray::from_iter(keys, context).into())
}

pub(super) fn op_clear(_: &JsValue, _: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let state = host(context)?;

    state.services.store.clear();
    Ok(JsValue::undefined())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{MAX_KEY_BYTES, SharedStore, StoreLimit};

    #[test]
    fn stored_values_fit_the_budget_and_replacement_counts_once() {
        let store = SharedStore::default();
        store.set("sample".into(), json!("small")).unwrap();
        let previous = store.0.lock().bytes;
        assert_eq!(
            store.set("x".repeat(MAX_KEY_BYTES + 1), json!(1)),
            Err(StoreLimit)
        );
        assert_eq!(store.0.lock().bytes, previous);
        store.set("sample".into(), json!("smaller text")).unwrap();
        assert_eq!(store.0.lock().entries.len(), 1);
        assert!(store.0.lock().bytes > previous);
        assert_eq!(store.remove("sample"), Some(json!("smaller text")));
        assert_eq!(store.0.lock().bytes, 0);
        store.set("new".into(), json!(true)).unwrap();
        store.clear();
        assert_eq!(store.0.lock().bytes, 0);
    }
}
