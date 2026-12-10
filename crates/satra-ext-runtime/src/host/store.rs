use std::{collections::HashMap, sync::Arc};

use boa_engine::{Context, JsArgs, JsResult, JsString, JsValue, object::builtins::JsArray};
use parking_lot::Mutex;

use super::{host, string_arg};

#[derive(Clone, Debug, Default)]
pub struct SharedStore {
    entries: Arc<Mutex<HashMap<String, serde_json::Value>>>,
}

impl SharedStore {
    pub fn get(&self, key: &str) -> Option<serde_json::Value> {
        self.entries.lock().get(key).cloned()
    }

    pub fn set(&self, key: String, value: serde_json::Value) {
        self.entries.lock().insert(key, value);
    }

    pub fn contains(&self, key: &str) -> bool {
        self.entries.lock().contains_key(key)
    }

    pub fn remove(&self, key: &str) -> Option<serde_json::Value> {
        self.entries.lock().remove(key)
    }

    pub fn keys(&self) -> Vec<String> {
        self.entries.lock().keys().cloned().collect()
    }

    pub fn clear(&self) {
        self.entries.lock().clear();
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

    state.services.store.set(key, value);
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
