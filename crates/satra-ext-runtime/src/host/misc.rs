use std::{thread, time::Duration};

use boa_engine::{Context, JsArgs, JsResult, JsString, JsValue};

use super::{host, string_arg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Debug,
    Info,
    Log,
    Warn,
    Error,
}

impl LogLevel {
    fn parse(name: &str) -> Self {
        match name {
            "debug" | "trace" => Self::Debug,
            "info" => Self::Info,
            "warn" => Self::Warn,
            "error" => Self::Error,
            _ => Self::Log,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Log => "log",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub level: LogLevel,
    pub message: String,
}

pub(super) fn op_sleep(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let state = host(context)?;
    let requested_millis = args.get_or_undefined(0).to_number(context)?;

    if !requested_millis.is_finite() || requested_millis <= 0.0 {
        return Ok(JsValue::undefined());
    }

    let requested = Duration::from_millis(requested_millis as u64);
    let remaining = state.remaining_time().unwrap_or(state.limits.max_sleep);

    thread::sleep(requested.min(state.limits.max_sleep).min(remaining));
    Ok(JsValue::undefined())
}

pub(super) fn op_log(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let state = host(context)?;
    let level = LogLevel::parse(&string_arg(args, 0, context)?);
    let message = string_arg(args, 1, context)?;

    match level {
        LogLevel::Error => tracing::warn!(extension = %state.extension_id, "{message}"),
        LogLevel::Warn => tracing::info!(extension = %state.extension_id, "{message}"),
        _ => tracing::debug!(extension = %state.extension_id, "{message}"),
    }

    let mut logs = state.logs.borrow_mut();

    if logs.len() < state.limits.max_log_lines {
        logs.push(LogLine { level, message });
    } else {
        state.dropped_logs.set(state.dropped_logs.get() + 1);
    }
    Ok(JsValue::undefined())
}

pub(super) fn op_preference(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let state = host(context)?;
    let key = string_arg(args, 0, context)?;
    Ok(state
        .services
        .preferences
        .get(&key)
        .map(|value| JsString::from(value.as_str()).into())
        .unwrap_or_default())
}

pub(super) fn op_now(_: &JsValue, _: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let millis = context.clock().now().nanos_since_epoch() as f64 / 1_000_000.0;
    Ok(millis.into())
}
