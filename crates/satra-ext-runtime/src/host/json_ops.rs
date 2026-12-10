use std::{collections::BTreeMap, sync::Arc};

use boa_engine::{Context, JsNativeError, JsResult, JsValue};

use super::{host, string_arg};

pub type JsonOpError = Box<dyn std::error::Error + Send + Sync>;
pub type JsonOp =
    Arc<dyn Fn(&[serde_json::Value]) -> Result<serde_json::Value, JsonOpError> + Send + Sync>;

#[derive(Clone, Default)]
pub struct JsonOps {
    ops: Arc<BTreeMap<String, JsonOp>>,
}

impl JsonOps {
    pub fn new(ops: BTreeMap<String, JsonOp>) -> Self {
        Self { ops: Arc::new(ops) }
    }

    pub fn get(&self, name: &str) -> Option<&JsonOp> {
        self.ops.get(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.ops.keys().map(String::as_str)
    }
}

impl std::fmt::Debug for JsonOps {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_list().entries(self.names()).finish()
    }
}

pub(super) fn op_call(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let state = host(context)?;
    let name = string_arg(args, 0, context)?;

    let op = state.services.json_ops.get(&name).cloned().ok_or_else(|| {
        JsNativeError::reference().with_message(format!("host operation {name} is not available"))
    })?;

    let mut json_args = Vec::with_capacity(args.len().saturating_sub(1));

    for argument in args.iter().skip(1) {
        json_args.push(
            argument
                .to_json(context)?
                .unwrap_or(serde_json::Value::Null),
        );
    }

    let result = op(&json_args)
        .map_err(|error| JsNativeError::error().with_message(format!("{name}: {error}")))?;
    JsValue::from_json(&result, context)
}
