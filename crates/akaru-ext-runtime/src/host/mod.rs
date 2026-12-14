mod codec;
mod fetch;
mod html;
mod json_ops;
mod misc;
mod store;
mod timers;
mod trace;
mod url;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Instant,
};

use boa_engine::{
    Context, JsArgs, JsNativeError, JsObject, JsResult, JsString, JsValue, NativeFunction,
    job::CancellationToken,
    js_string,
    object::{ObjectInitializer, builtins::JsPromise},
    property::Attribute,
};
use bytes::Bytes;
pub use json_ops::{JsonOp, JsonOpError, JsonOps};
pub use misc::{LogLevel, LogLine};
pub use store::{SharedStore, StoreLimit};
use tokio::task::AbortHandle;
pub use trace::{CallTrace, NetworkEvent, NetworkOutcome};

use crate::{
    engine::{Completion, Mailbox},
    limits::{FetchBudget, Limits},
    pool::HostServices,
};

pub(crate) struct PendingOp {
    resolvers: boa_engine::builtins::promise::ResolvingFunctions,
    abort: AbortHandle,
    method: String,
    url: String,
}

pub(crate) struct HostState {
    extension_id: String,
    services: HostServices,
    limits: Limits,
    mailbox: Mailbox,
    next_id: Cell<u64>,
    pending: RefCell<HashMap<u64, PendingOp>>,
    bodies: RefCell<HashMap<u64, Bytes>>,
    fetch_budget: RefCell<FetchBudget>,
    logs: RefCell<Vec<LogLine>>,
    dropped_logs: Cell<usize>,
    network: RefCell<Vec<NetworkEvent>>,
    deadline: Cell<Option<Instant>>,
    selection_prototype: RefCell<Option<JsObject>>,
    timers: RefCell<HashMap<u32, CancellationToken>>,
}

impl HostState {
    pub(crate) fn new(
        extension_id: String,
        services: HostServices,
        limits: Limits,
        mailbox: Mailbox,
    ) -> Rc<Self> {
        Rc::new(Self {
            extension_id,
            services,
            limits,
            mailbox,
            next_id: Cell::new(1),
            pending: RefCell::new(HashMap::new()),
            bodies: RefCell::new(HashMap::new()),
            fetch_budget: RefCell::default(),
            logs: RefCell::new(Vec::new()),
            dropped_logs: Cell::new(0),
            network: RefCell::new(Vec::new()),
            deadline: Cell::new(None),
            selection_prototype: RefCell::new(None),
            timers: RefCell::new(HashMap::new()),
        })
    }

    pub(crate) fn begin_call(&self, deadline: Instant) {
        self.deadline.set(Some(deadline));
    }

    pub(crate) fn end_call(&self, context: &mut Context) -> CallTrace {
        self.deadline.set(None);

        for (_, pending) in self.pending.borrow_mut().drain() {
            pending.abort.abort();
        }
        self.bodies.borrow_mut().clear();
        *self.fetch_budget.borrow_mut() = FetchBudget::default();

        let tokens: Vec<CancellationToken> = self
            .timers
            .borrow_mut()
            .drain()
            .map(|(_, token)| token)
            .collect();

        for token in tokens {
            token.cancel(context);
        }

        let dropped = self.dropped_logs.replace(0);
        let mut logs = std::mem::take(&mut *self.logs.borrow_mut());

        if dropped > 0 {
            logs.push(LogLine {
                level: LogLevel::Warn,
                message: format!("{dropped} further log lines were dropped"),
            });
        }
        CallTrace {
            logs,
            network: std::mem::take(&mut *self.network.borrow_mut()),
        }
    }

    fn record_network(&self, event: NetworkEvent) {
        let mut network = self.network.borrow_mut();
        if network.len() < self.limits.max_traced_requests {
            network.push(event);
        }
    }

    pub(crate) fn has_pending_ops(&self) -> bool {
        !self.pending.borrow().is_empty()
    }

    pub(crate) fn complete(&self, completion: Completion, context: &mut Context) -> JsResult<()> {
        let Some(pending) = self.pending.borrow_mut().remove(&completion.op) else {
            return Ok(());
        };

        let (settled, outcome) = fetch::settle(self, completion.outcome, context);

        self.record_network(NetworkEvent {
            method: pending.method,
            url: pending.url,
            outcome,
        });
        match settled {
            Ok(value) => {
                pending
                    .resolvers
                    .resolve
                    .call(&JsValue::undefined(), &[value], context)?;
            }
            Err(reason) => {
                pending
                    .resolvers
                    .reject
                    .call(&JsValue::undefined(), &[reason], context)?;
            }
        }
        Ok(())
    }

    fn next_id(&self) -> u64 {
        let id = self.next_id.get();

        self.next_id.set(id + 1);
        id
    }

    fn register_pending(&self, id: u64, resolvers: PendingOp) {
        self.pending.borrow_mut().insert(id, resolvers);
    }

    fn remaining_time(&self) -> Option<std::time::Duration> {
        self.deadline
            .get()
            .map(|deadline| deadline.saturating_duration_since(Instant::now()))
    }
}

pub(crate) fn host(context: &Context) -> JsResult<Rc<HostState>> {
    context.get_data::<Rc<HostState>>().cloned().ok_or_else(|| {
        JsNativeError::error()
            .with_message("extension host is not installed")
            .into()
    })
}

pub(crate) fn install(state: Rc<HostState>, context: &mut Context) -> JsResult<()> {
    let extension_id = JsString::from(state.extension_id.as_str());

    context.insert_data(Rc::clone(&state));

    let selection_prototype = html::selection_prototype(context);

    *state.selection_prototype.borrow_mut() = Some(selection_prototype);

    let mut host_object = ObjectInitializer::new(context);

    host_object.property(js_string!("extensionId"), extension_id, Attribute::READONLY);
    for (name, function, length) in host_functions() {
        host_object.function(
            NativeFunction::from_fn_ptr(function),
            JsString::from(name),
            length,
        );
    }

    let host_object = host_object.build();

    context.register_global_property(
        js_string!("__akaru"),
        host_object,
        Attribute::WRITABLE | Attribute::CONFIGURABLE,
    )?;

    timers::install(context)
}

type HostFunction = fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>;

fn host_functions() -> Vec<(&'static str, HostFunction, usize)> {
    vec![
        ("fetch", fetch::op_fetch, 1),
        ("responseBytes", fetch::op_response_bytes, 1),
        ("htmlParse", html::op_parse, 1),
        ("sleep", misc::op_sleep, 1),
        ("log", misc::op_log, 2),
        ("preference", misc::op_preference, 1),
        ("now", misc::op_now, 0),
        ("op", json_ops::op_call, 1),
        ("storeGet", store::op_get, 1),
        ("storeSet", store::op_set, 2),
        ("storeHas", store::op_has, 1),
        ("storeRemove", store::op_remove, 1),
        ("storeKeys", store::op_keys, 0),
        ("storeClear", store::op_clear, 0),
        ("utf8Encode", codec::op_utf8_encode, 1),
        ("utf8Decode", codec::op_utf8_decode, 1),
        ("latin1Encode", codec::op_latin1_encode, 1),
        ("latin1Decode", codec::op_latin1_decode, 1),
        ("utf16Encode", codec::op_utf16_encode, 2),
        ("utf16Decode", codec::op_utf16_decode, 2),
        ("base64Encode", codec::op_base64_encode, 2),
        ("base64Decode", codec::op_base64_decode, 2),
        ("hexEncode", codec::op_hex_encode, 1),
        ("hexDecode", codec::op_hex_decode, 1),
        ("aesCbc", codec::op_aes_cbc, 4),
        ("digest", codec::op_digest, 2),
        ("randomBytes", codec::op_random_bytes, 1),
        ("urlParse", url::op_parse, 2),
        ("urlSet", url::op_set, 3),
    ]
}

pub(crate) fn string_arg(
    args: &[JsValue],
    index: usize,
    context: &mut Context,
) -> JsResult<String> {
    Ok(args
        .get_or_undefined(index)
        .to_string(context)?
        .to_std_string_escaped())
}

pub(crate) fn strict_string_arg(args: &[JsValue], index: usize) -> JsResult<String> {
    args.get_or_undefined(index)
        .as_string()
        .map(|text| text.to_std_string_escaped())
        .ok_or_else(|| {
            JsNativeError::typ()
                .with_message("argument is not a string")
                .into()
        })
}

pub(crate) fn optional_strict_string_arg(
    args: &[JsValue],
    index: usize,
) -> JsResult<Option<String>> {
    if args.get_or_undefined(index).is_null_or_undefined() {
        return Ok(None);
    }
    strict_string_arg(args, index).map(Some)
}

pub(crate) fn error_value(message: impl Into<String>, context: &mut Context) -> JsValue {
    JsNativeError::error()
        .with_message(message.into())
        .into_opaque(context)
        .into()
}

pub(crate) fn new_pending_promise(
    context: &mut Context,
) -> (JsPromise, boa_engine::builtins::promise::ResolvingFunctions) {
    JsPromise::new_pending(context)
}
