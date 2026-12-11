use akaru_html::{Document, Selection};
use boa_engine::{
    Context, Finalize, JsArgs, JsData, JsNativeError, JsObject, JsResult, JsString, JsValue,
    NativeFunction, Trace,
    object::{ObjectInitializer, builtins::JsArray},
};

use super::{host, optional_strict_string_arg, strict_string_arg, string_arg};

#[derive(Finalize, JsData, Trace)]
struct SelectionData {
    #[unsafe_ignore_trace]
    selection: Selection,
}

type Method = fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>;

pub(super) fn selection_prototype(context: &mut Context) -> JsObject {
    let methods: [(&str, Method, usize); 34] = [
        ("length", length, 0),
        ("html", html, 0),
        ("text", text, 0),
        ("attr", attr, 1),
        ("attrs", attrs, 0),
        ("data", data, 1),
        ("find", find, 1),
        ("children", children, 1),
        ("parent", parent, 1),
        ("parents", parents, 1),
        ("parentsUntil", parents_until, 2),
        ("end", end, 0),
        ("closest", closest, 1),
        ("map", map, 1),
        ("each", each, 1),
        ("first", first, 0),
        ("last", last, 0),
        ("eq", eq, 1),
        ("contents", contents, 0),
        ("contentsFiltered", contents_filtered, 1),
        ("filter", filter, 1),
        ("not", not, 1),
        ("is", is, 1),
        ("has", has, 1),
        ("next", next, 1),
        ("nextAll", next_all, 1),
        ("nextUntil", next_until, 2),
        ("prev", prev, 1),
        ("prevAll", prev_all, 1),
        ("prevUntil", prev_until, 2),
        ("siblings", siblings, 1),
        ("toString", describe, 0),
        ("get", get_node, 1),
        ("size", length, 0),
    ];

    let mut prototype = ObjectInitializer::new(context);

    for (name, method, arity) in methods {
        prototype.function(
            NativeFunction::from_fn_ptr(method),
            JsString::from(name),
            arity,
        );
    }
    prototype.build()
}

pub(super) fn op_parse(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let markup = string_arg(args, 0, context)?;
    let document = Document::parse(&markup);
    wrap(document.root(), context)
}

fn wrap(selection: Selection, context: &mut Context) -> JsResult<JsValue> {
    let prototype = host(context)?.selection_prototype.borrow().clone();
    Ok(JsObject::from_proto_and_data(prototype, SelectionData { selection }).into())
}

fn this_selection(this: &JsValue) -> JsResult<Selection> {
    this.as_object()
        .and_then(|object| {
            object
                .downcast_ref::<SelectionData>()
                .map(|data| data.selection.clone())
        })
        .ok_or_else(|| JsNativeError::typ().with_message("selection is nil").into())
}

fn text_value(text: String) -> JsValue {
    JsString::from(text.as_str()).into()
}

fn optional_text_value(text: Option<String>) -> JsValue {
    text.map(text_value).unwrap_or_default()
}

fn pairs_object(pairs: Vec<(String, String)>, context: &mut Context) -> JsResult<JsValue> {
    let object = JsObject::with_object_proto(context.intrinsics());

    for (key, value) in pairs {
        object.set(
            JsString::from(key.as_str()),
            JsString::from(value.as_str()),
            false,
            context,
        )?;
    }
    Ok(object.into())
}

fn length(this: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    Ok((this_selection(this)?.len() as f64).into())
}

fn html(this: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    Ok(this_selection(this)?
        .html()
        .map(text_value)
        .unwrap_or_else(JsValue::null))
}

fn text(this: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    Ok(text_value(this_selection(this)?.text()))
}

fn describe(this: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    Ok(text_value(format!(
        "[Selection length={}]",
        selection.len()
    )))
}

fn attr(this: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let name = strict_string_arg(args, 0)?;
    Ok(optional_text_value(selection.attr(&name)))
}

fn attrs(this: &JsValue, _: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    pairs_object(selection.attrs(), context)
}

fn data(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let name = args.get_or_undefined(0);

    if name.is_null_or_undefined() {
        return match selection.data_all() {
            Some(pairs) if !pairs.is_empty() => pairs_object(pairs, context),
            Some(_) => Ok(JsValue::null()),
            None => Ok(JsValue::undefined()),
        };
    }

    let key = name.to_string(context)?.to_std_string_escaped();
    Ok(optional_text_value(selection.data(&key)))
}

fn get_node(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let index = args.get_or_undefined(0).to_number(context)?;

    if !index.is_finite() {
        return Ok(JsValue::undefined());
    }

    let picked = selection.eq(index as i64);

    if picked.is_empty() {
        return Ok(JsValue::undefined());
    }
    wrap(picked, context)
}

fn find(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let selector = strict_string_arg(args, 0)?;
    wrap(selection.find(&selector), context)
}

macro_rules! optionally_filtered {
    ($name:ident, $plain:ident, $filtered:ident) => {
        fn $name(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
            let selection = this_selection(this)?;
            let result = match optional_strict_string_arg(args, 0)? {
                Some(selector) => selection.$filtered(&selector),
                None => selection.$plain(),
            };
            wrap(result, context)
        }
    };
}

optionally_filtered!(children, children, children_filtered);
optionally_filtered!(parent, parent, parent_filtered);
optionally_filtered!(parents, parents, parents_filtered);
optionally_filtered!(next, next, next_filtered);
optionally_filtered!(next_all, next_all, next_all_filtered);
optionally_filtered!(prev, prev, prev_filtered);
optionally_filtered!(prev_all, prev_all, prev_all_filtered);
optionally_filtered!(siblings, siblings, siblings_filtered);

macro_rules! until {
    ($name:ident, $until:ident, $filtered_until:ident) => {
        fn $name(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
            let selection = this_selection(this)?;
            let first = strict_string_arg(args, 0)?;
            let result = if args.len() < 2 {
                selection.$until(&first)
            } else {
                let second = string_arg(args, 1, context)?;
                selection.$filtered_until(&first, &second)
            };
            wrap(result, context)
        }
    };
}

until!(parents_until, parents_until, parents_filtered_until);
until!(next_until, next_until, next_filtered_until);
until!(prev_until, prev_until, prev_filtered_until);

macro_rules! unary {
    ($name:ident, $method:ident) => {
        fn $name(this: &JsValue, _: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
            let selection = this_selection(this)?;
            wrap(selection.$method(), context)
        }
    };
}

unary!(end, end);
unary!(first, first);
unary!(last, last);
unary!(contents, contents);

fn closest(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let selector = optional_strict_string_arg(args, 0)?.unwrap_or_default();
    wrap(selection.closest(&selector), context)
}

fn contents_filtered(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let selector = strict_string_arg(args, 0)?;
    wrap(selection.contents_filtered(&selector), context)
}

fn has(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let selector = strict_string_arg(args, 0)?;
    wrap(selection.has(&selector), context)
}

fn eq(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let index = args.get_or_undefined(0).to_number(context)?;

    if !index.is_finite() {
        return Err(JsNativeError::typ()
            .with_message("argument is not a number")
            .into());
    }
    wrap(selection.eq(index as i64), context)
}

enum Predicate {
    Selector(String),
    Callback(JsObject),
}

fn predicate(args: &[JsValue]) -> JsResult<Predicate> {
    let argument = args.get_or_undefined(0);

    if let Some(selector) = argument.as_string() {
        return Ok(Predicate::Selector(selector.to_std_string_escaped()));
    }
    if let Some(callback) = argument.as_callable() {
        return Ok(Predicate::Callback(callback));
    }
    if argument.is_null_or_undefined() {
        return Err(JsNativeError::typ().with_message("missing argument").into());
    }
    Err(JsNativeError::typ()
        .with_message("argument is not a string or function")
        .into())
}

fn call_predicate(
    callback: &JsObject,
    index: usize,
    item: &Selection,
    context: &mut Context,
) -> JsResult<bool> {
    let wrapped = wrap(item.clone(), context)?;
    let verdict = callback.call(
        &JsValue::undefined(),
        &[JsValue::from(index as f64), wrapped],
        context,
    )?;
    Ok(verdict.to_boolean())
}

fn filter(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let result = match predicate(args)? {
        Predicate::Selector(selector) => selection.filter(&selector),
        Predicate::Callback(callback) => {
            selection.filter_by(|index, item| call_predicate(&callback, index, item, context))?
        }
    };
    wrap(result, context)
}

fn not(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let result = match predicate(args)? {
        Predicate::Selector(selector) => selection.not(&selector),
        Predicate::Callback(callback) => {
            selection.not_by(|index, item| call_predicate(&callback, index, item, context))?
        }
    };
    wrap(result, context)
}

fn is(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let verdict = match predicate(args)? {
        Predicate::Selector(selector) => selection.is(&selector),
        Predicate::Callback(callback) => {
            selection.is_by(|index, item| call_predicate(&callback, index, item, context))?
        }
    };
    Ok(verdict.into())
}

fn callback_arg(args: &[JsValue]) -> JsResult<JsObject> {
    args.get_or_undefined(0).as_callable().ok_or_else(|| {
        JsNativeError::typ()
            .with_message("argument is not a function")
            .into()
    })
}

fn each(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let callback = callback_arg(args)?;

    for (index, item) in selection.iter().enumerate() {
        let wrapped = wrap(item, context)?;

        callback.call(
            &JsValue::undefined(),
            &[JsValue::from(index as f64), wrapped],
            context,
        )?;
    }
    Ok(JsValue::undefined())
}

fn map(this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let selection = this_selection(this)?;
    let callback = callback_arg(args)?;

    let mut values = Vec::with_capacity(selection.len());

    for (index, item) in selection.iter().enumerate() {
        let wrapped = wrap(item, context)?;

        values.push(callback.call(
            &JsValue::undefined(),
            &[JsValue::from(index as f64), wrapped],
            context,
        )?);
    }
    Ok(JsArray::from_iter(values, context).into())
}
