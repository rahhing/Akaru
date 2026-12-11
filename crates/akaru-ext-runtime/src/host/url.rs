use boa_engine::{Context, JsArgs, JsNativeError, JsResult, JsValue};
use serde_json::json;
use url::Url;

use super::string_arg;

fn parts(url: &Url, context: &mut Context) -> JsResult<JsValue> {
    let port = url.port().map(|port| port.to_string()).unwrap_or_default();
    let host = match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_owned(),
        (None, _) => String::new(),
    };
    let search = url
        .query()
        .filter(|query| !query.is_empty())
        .map(|query| format!("?{query}"));
    let hash = url
        .fragment()
        .filter(|fragment| !fragment.is_empty())
        .map(|fragment| format!("#{fragment}"));

    let description = json!({
        "href": url.as_str(),
        "origin": url.origin().ascii_serialization(),
        "protocol": format!("{}:", url.scheme()),
        "username": url.username(),
        "password": url.password().unwrap_or_default(),
        "host": host,
        "hostname": url.host_str().unwrap_or_default(),
        "port": port,
        "pathname": url.path(),
        "search": search.unwrap_or_default(),
        "hash": hash.unwrap_or_default(),
    });
    JsValue::from_json(&description, context)
}

fn invalid_url(input: &str) -> JsNativeError {
    JsNativeError::typ().with_message(format!("Invalid URL: {input}"))
}

pub(super) fn op_parse(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let input = string_arg(args, 0, context)?;
    let base = args.get_or_undefined(1);

    let parsed = if base.is_null_or_undefined() {
        Url::parse(&input)
    } else {
        let base_text = base.to_string(context)?.to_std_string_escaped();
        Url::parse(&base_text).and_then(|base| base.join(&input))
    };

    let url = parsed.map_err(|_| invalid_url(&input))?;
    parts(&url, context)
}

pub(super) fn op_set(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let href = string_arg(args, 0, context)?;
    let component = string_arg(args, 1, context)?;
    let value = string_arg(args, 2, context)?;
    let mut url = Url::parse(&href).map_err(|_| invalid_url(&href))?;

    let trimmed_hash = value.strip_prefix('#').unwrap_or(&value);
    let trimmed_search = value.strip_prefix('?').unwrap_or(&value);

    match component.as_str() {
        "href" => url = Url::parse(&value).map_err(|_| invalid_url(&value))?,
        "protocol" => {
            let _rejected = url.set_scheme(value.trim_end_matches(':'));
        }
        "username" => {
            let _rejected = url.set_username(&value);
        }
        "password" => {
            let _rejected = url.set_password(
                Some(&value)
                    .filter(|text| !text.is_empty())
                    .map(|text| text.as_str()),
            );
        }
        "host" => {
            let (host, port) = match value.rsplit_once(':') {
                Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => {
                    (host.to_owned(), port.parse::<u16>().ok())
                }
                _ => (value.clone(), None),
            };
            let _rejected = url.set_host(Some(&host));
            let _rejected = url.set_port(port);
        }
        "hostname" => {
            let _rejected = url.set_host(Some(&value));
        }
        "port" => {
            let _rejected = url.set_port(value.parse::<u16>().ok());
        }
        "pathname" => url.set_path(&value),
        "search" => url.set_query(Some(trimmed_search).filter(|query| !query.is_empty())),
        "hash" => url.set_fragment(Some(trimmed_hash).filter(|fragment| !fragment.is_empty())),
        _ => {}
    }
    parts(&url, context)
}
