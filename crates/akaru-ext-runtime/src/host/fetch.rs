use std::time::Duration;

use akaru_net::{FetchError, FetchRequest, FetchResponse, RedirectMode};
use boa_engine::{Context, JsArgs, JsNativeError, JsObject, JsResult, JsValue, js_string};
use serde_json::json;

use super::{HostState, PendingOp, error_value, host, new_pending_promise, trace::NetworkOutcome};
use crate::{
    bytes::{bytes_from_js_limited, uint8_array},
    engine::{Completion, Message, OpOutcome},
};

pub(super) fn op_fetch(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let state = host(context)?;
    let request_object = args
        .get_or_undefined(0)
        .as_object()
        .ok_or_else(|| JsNativeError::typ().with_message("fetch request must be an object"))?;
    let request = read_request(&request_object, &state.limits, context)?;
    state
        .fetch_budget
        .borrow_mut()
        .begin(state.pending.borrow().len(), &state.limits)
        .map_err(|message| JsNativeError::range().with_message(message))?;
    let method = request.method.clone();
    let url = super::trace::diagnostic_origin(&request.url);

    let (promise, resolvers) = new_pending_promise(context);
    let id = state.next_id();
    let client = state.services.http.clone();
    let mailbox = state.mailbox.clone();

    let task = state.services.runtime.spawn(async move {
        let outcome = client.fetch(request).await;
        let _receiver_gone = mailbox.send(Message::Completion(Completion {
            op: id,
            outcome: OpOutcome::Fetch(Box::new(outcome)),
        }));
    });

    state.register_pending(
        id,
        PendingOp {
            resolvers,
            abort: task.abort_handle(),
            method,
            url,
        },
    );
    Ok(promise.into())
}

pub(super) fn op_response_bytes(
    _: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let state = host(context)?;
    let id = args.get_or_undefined(0).to_number(context)? as u64;

    let body = state.bodies.borrow().get(&id).cloned();

    match body {
        Some(body) => uint8_array(&body, context),
        None => Ok(JsValue::undefined()),
    }
}

fn read_request(
    object: &JsObject,
    limits: &crate::limits::Limits,
    context: &mut Context,
) -> JsResult<FetchRequest> {
    let url = object
        .get(js_string!("url"), context)?
        .to_string(context)?
        .to_std_string_escaped();

    let method_value = object.get(js_string!("method"), context)?;
    let method = if method_value.is_null_or_undefined() {
        "GET".to_owned()
    } else {
        method_value.to_string(context)?.to_std_string_escaped()
    };

    let headers = read_header_pairs(
        &object.get(js_string!("headers"), context)?,
        limits.max_request_headers,
        context,
    )?;

    let body_value = object.get(js_string!("body"), context)?;
    let body = if body_value.is_null_or_undefined() {
        None
    } else {
        Some(bytes_from_js_limited(
            &body_value,
            context,
            limits.max_request_body_bytes,
        )?)
    };

    let timeout_value = object.get(js_string!("timeoutMs"), context)?;
    let timeout = if timeout_value.is_null_or_undefined() {
        None
    } else {
        let millis = timeout_value.to_number(context)?;
        (millis.is_finite() && millis > 0.0).then(|| Duration::from_millis(millis as u64))
    };

    let redirect_value = object.get(js_string!("redirect"), context)?;
    let redirect = if redirect_value.is_null_or_undefined() {
        RedirectMode::Follow
    } else {
        match redirect_value
            .to_string(context)?
            .to_std_string_escaped()
            .as_str()
        {
            "follow" => RedirectMode::Follow,
            "manual" => RedirectMode::Manual,
            "error" => RedirectMode::Error,
            other => {
                return Err(JsNativeError::typ()
                    .with_message(format!("invalid redirect option: {other}"))
                    .into());
            }
        }
    };

    Ok(FetchRequest {
        url,
        method,
        headers,
        body,
        timeout,
        redirect,
    })
}

fn read_header_pairs(
    value: &JsValue,
    max_headers: usize,
    context: &mut Context,
) -> JsResult<Vec<(String, String)>> {
    let Some(list) = value.as_object() else {
        return Ok(Vec::new());
    };

    let length = list
        .get(js_string!("length"), context)?
        .to_length(context)?;
    let capacity = usize::try_from(length).unwrap_or(usize::MAX);
    if capacity > max_headers {
        return Err(JsNativeError::range()
            .with_message("extension request header limit exceeded")
            .into());
    }
    let mut pairs = Vec::with_capacity(capacity);

    for index in 0..length {
        let Some(pair) = list.get(index, context)?.as_object() else {
            continue;
        };
        let name = pair
            .get(0, context)?
            .to_string(context)?
            .to_std_string_escaped();
        let value = pair
            .get(1, context)?
            .to_string(context)?
            .to_std_string_escaped();

        pairs.push((name, value));
    }
    Ok(pairs)
}

pub(super) fn settle(
    state: &HostState,
    outcome: OpOutcome,
    context: &mut Context,
) -> (Result<JsValue, JsValue>, NetworkOutcome) {
    match outcome {
        OpOutcome::Fetch(result) => {
            let traced = NetworkOutcome::of(&result, describe);
            let settled = match *result {
                Ok(response) => response_value(state, response, context)
                    .map_err(|error| error_value(error.to_string(), context)),
                Err(error) => Err(error_value(describe(&error), context)),
            };
            (settled, traced)
        }
    }
}

fn response_value(
    state: &HostState,
    response: FetchResponse,
    context: &mut Context,
) -> JsResult<JsValue> {
    state
        .fetch_budget
        .borrow_mut()
        .retain(response.body.len(), &state.limits)
        .map_err(|message| JsNativeError::range().with_message(message))?;
    let body_id = state.next_id();
    let text = String::from_utf8_lossy(&response.body).into_owned();
    let headers: Vec<serde_json::Value> = response
        .headers
        .iter()
        .map(|(name, value)| json!([name, value]))
        .collect();

    let description = json!({
        "bodyId": body_id,
        "status": response.status,
        "statusText": response.status_text,
        "url": response.url,
        "redirected": response.redirected,
        "headers": headers,
        "text": text,
    });

    state.bodies.borrow_mut().insert(body_id, response.body);

    JsValue::from_json(&description, context)
}

fn describe(error: &FetchError) -> String {
    let mut message = error.to_string();
    let mut source = std::error::Error::source(error);

    while let Some(cause) = source {
        let cause_text = cause.to_string();

        if !message.contains(&cause_text) {
            message.push_str(": ");
            message.push_str(&cause_text);
        }
        source = cause.source();
    }
    message
}
