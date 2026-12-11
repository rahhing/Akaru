use boa_engine::{
    Context, JsArgs, JsResult, JsValue, NativeFunction,
    job::{IntervalJob, NativeJob, NativeJobFn, TimeoutJob},
    js_string,
};

use super::host;

pub(super) fn install(context: &mut Context) -> JsResult<()> {
    context.register_global_callable(
        js_string!("setTimeout"),
        2,
        NativeFunction::from_fn_ptr(set_timeout),
    )?;
    context.register_global_callable(
        js_string!("setInterval"),
        2,
        NativeFunction::from_fn_ptr(set_interval),
    )?;
    context.register_global_callable(
        js_string!("clearTimeout"),
        1,
        NativeFunction::from_fn_ptr(clear_timer),
    )?;
    context.register_global_callable(
        js_string!("clearInterval"),
        1,
        NativeFunction::from_fn_ptr(clear_timer),
    )?;
    Ok(())
}

fn delay_millis(args: &[JsValue], context: &mut Context) -> JsResult<u64> {
    let delay = args.get_or_undefined(1).to_number(context)?;
    Ok(if delay.is_finite() && delay > 0.0 {
        delay as u64
    } else {
        0
    })
}

fn next_timer_id(context: &Context) -> JsResult<u32> {
    let state = host(context)?;
    let id = u32::try_from(state.next_id() % u64::from(u32::MAX))
        .unwrap_or(1)
        .max(1);
    Ok(id)
}

fn set_timeout(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let Some(callback) = args.get_or_undefined(0).as_callable() else {
        return Ok(0.into());
    };
    let delay = delay_millis(args, context)?;
    let rest = args.get(2..).unwrap_or_default().to_vec();
    let id = next_timer_id(context)?;

    let job = TimeoutJob::new(
        NativeJob::new(move |context| {
            if let Ok(state) = host(context) {
                state.timers.borrow_mut().remove(&id);
            }
            callback.call(&JsValue::undefined(), &rest, context)
        }),
        delay,
    );

    host(context)?
        .timers
        .borrow_mut()
        .insert(id, job.cancellation_token().clone());
    context.enqueue_job(job.into());
    Ok(id.into())
}

fn set_interval(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let Some(callback) = args.get_or_undefined(0).as_callable() else {
        return Ok(0.into());
    };
    let delay = delay_millis(args, context)?.max(1);
    let rest = args.get(2..).unwrap_or_default().to_vec();
    let id = next_timer_id(context)?;

    let job = IntervalJob::new(
        NativeJobFn::new(move |context| callback.call(&JsValue::undefined(), &rest, context)),
        delay,
    );

    host(context)?
        .timers
        .borrow_mut()
        .insert(id, job.cancellation_token().clone());
    context.enqueue_job(job.into());
    Ok(id.into())
}

fn clear_timer(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let id = args.get_or_undefined(0).to_number(context)?;

    if !id.is_finite() || id < 1.0 {
        return Ok(JsValue::undefined());
    }

    let token = host(context)?.timers.borrow_mut().remove(&(id as u32));

    if let Some(token) = token {
        token.cancel(context);
    }
    Ok(JsValue::undefined())
}
