use std::sync::LazyLock;

use percent_encoding::percent_decode_str;
use regex::{Captures, Regex};
use url::{Host, Url, form_urlencoded};

const HIDDEN: &str = "[redacted]";

static ESCAPED_QUOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\\+["']"#).expect("escaped quote pattern"));
static ESCAPED_SLASH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\+/").expect("escaped slash pattern"));
static URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)[a-z][a-z0-9+.-]*://[^\s<>"'\\]+"#).expect("URL pattern"));
static QUERY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\?[^\s<>"'\\]+"#).expect("query pattern"));
static FILE_URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(?:file:/|content://)[^\r\n<>"']+"#).expect("file URL pattern")
});
static BEARER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bbearer[	 ]+[a-z0-9._~+/-]+=*").expect("bearer credential pattern")
});
static HEADER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?ix)
        (?P<key>\b(?:x[-_]emby[-_]authorization|proxy[-_]authorization|authorization|set[-_]cookie|cookie)\b
            ["']?[\t\x20]*(?:[:=]|,)[\t\x20]*)
        (?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[^\r\n]*(?:\r?\n[\t\x20]+[^\r\n]*)*)
        "#,
    )
    .expect("sensitive header pattern")
});
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?ix)
        (?P<key>\b(?:[a-z0-9_-]*(?:token|secret|password|signature)|api[_-]?key|x[-_]api[-_]key|pw|pin|
                   sig|policy|key[-_]pair[-_]id|credentials?|pin[-_]code|quick[-_]connect[-_]code|hdnea|hdnts|x[-_](?:amz|goog)[a-z0-9_-]*)
                 \b["']?[\t\x20]*(?:[:=]|,)[\t\x20]*)
        (?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[^\s<>"',&}\])]+)
        "#,
    )
    .expect("credential assignment pattern")
});
static QUOTED_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""[^"\r\n]*[\\/][^"\r\n]*"|'[^'\r\n]*[\\/][^'\r\n]*'"#)
        .expect("quoted path pattern")
});
static PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:^|[\s=:(,\[>])(?:[a-zA-Z]:[\\/]|\.{1,2}[\\/]|~[\\/]|/|\\\\|[\w.-]+[\\/])[^\r\n"']+"#,
    )
    .expect("file path pattern")
});
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)\b(?:[a-z0-9-]+\.)+[a-z0-9-]{2,}(?::[0-9]{1,5})?\b
           |\b(?:[0-9]{1,3}\.){3}[0-9]{1,3}(?::[0-9]{1,5})?\b
           |\[?(?:(?:[0-9a-f]{1,4}:){2,}[0-9a-f:]*|::[0-9a-f:]+|[0-9a-f]{1,4}::[0-9a-f:]*)\]?(?::[0-9]{1,5})?
           |\blocalhost\b",
    )
    .expect("address pattern")
});

pub fn redact(text: &str, file_paths: bool) -> String {
    Redaction {
        file_paths,
        hide_addresses: false,
        hosts: None,
    }
    .text(text)
}

pub(super) struct Redaction<'a> {
    pub file_paths: bool,
    pub hide_addresses: bool,
    pub hosts: Option<&'a Regex>,
}

impl Redaction<'_> {
    pub fn field(&self, key: &str, value: &str) -> String {
        if secret_key(key)
            || (self.file_paths && is_path_field(key))
            || (self.hide_addresses && is_address_field(key))
        {
            return HIDDEN.to_owned();
        }

        self.text(value)
    }

    pub fn text(&self, text: &str) -> String {
        let text = HEADER.replace_all(text, "${key}[redacted]");
        let unquoted = ESCAPED_QUOTE.replace_all(&text, |matches: &Captures<'_>| {
            let quote = &matches[0];
            let slashes = (quote.len() - 1) / 2;

            quote[quote.len() - slashes - 1..].to_owned()
        });
        let slashes = ESCAPED_SLASH.replace_all(&unquoted, "/");
        let text = slashes.replace("&amp;", "&");
        let headers = HEADER.replace_all(&text, "${key}[redacted]");
        let headers = BEARER.replace_all(&headers, HIDDEN);
        let headers = if self.file_paths {
            FILE_URL.replace_all(&headers, HIDDEN)
        } else {
            headers
        };
        let mut clean = String::new();
        let mut offset = 0;

        for found in URL.find_iter(&headers) {
            clean.push_str(&self.plain(&headers[offset..found.start()]));
            clean.push_str(&self.url(found.as_str()));
            offset = found.end();
        }

        clean.push_str(&self.plain(&headers[offset..]));

        clean
            .chars()
            .map(|ch| {
                if ch.is_control() && ch != '\n' && ch != '\t' {
                    ' '
                } else {
                    ch
                }
            })
            .collect()
    }

    fn plain(&self, text: &str) -> String {
        let queries = QUERY.replace_all(text, |matches: &Captures<'_>| {
            let query = matches[0][1..].split('#').next().unwrap_or_default();
            let query = clean_query(query);

            if query.is_empty() {
                String::new()
            } else {
                format!("?{query}")
            }
        });
        let fields = SECRET.replace_all(&queries, "${key}[redacted]");
        let mut clean = if self.file_paths {
            let quoted = QUOTED_PATH.replace_all(&fields, HIDDEN);

            PATH.replace_all(&quoted, |matches: &Captures<'_>| {
                let separator = matches[0]
                    .chars()
                    .next()
                    .filter(|ch| ch.is_whitespace() || "=:([,>".contains(*ch));
                let separator = separator.map_or_else(String::new, |ch| ch.to_string());

                format!("{separator}{HIDDEN}")
            })
            .into_owned()
        } else {
            fields.into_owned()
        };

        if self.hide_addresses {
            clean = ADDRESS.replace_all(&clean, HIDDEN).into_owned();

            if let Some(hosts) = self.hosts {
                clean = hosts.replace_all(&clean, HIDDEN).into_owned();
            }
        }

        clean
    }

    fn url(&self, text: &str) -> String {
        let Ok(url) = Url::parse(text) else {
            return HIDDEN.to_owned();
        };

        if matches!(url.scheme(), "file" | "content") {
            return if self.file_paths {
                HIDDEN.to_owned()
            } else {
                sanitize_url(url).map_or_else(|| HIDDEN.to_owned(), |url| url.into())
            };
        }

        if self.hide_addresses || url.host().is_none() {
            return HIDDEN.to_owned();
        }

        sanitize_url(url).map_or_else(|| HIDDEN.to_owned(), |url| url.into())
    }
}

pub(super) fn sanitize_url(mut url: Url) -> Option<Url> {
    if !url.username().is_empty() {
        url.set_username("").ok()?;
    }

    if url.password().is_some() {
        url.set_password(None).ok()?;
    }
    url.set_fragment(None);

    if let Some(query) = url.query() {
        let query = clean_query(query);

        url.set_query((!query.is_empty()).then_some(&query));
    }

    Some(url)
}

pub(super) fn address_hosts(urls: &[Url]) -> Option<Regex> {
    let mut hosts = urls
        .iter()
        .filter_map(|url| match url.host()? {
            Host::Domain(host) => Some(regex::escape(host)),
            Host::Ipv4(_) | Host::Ipv6(_) => None,
        })
        .collect::<Vec<_>>();

    hosts.sort_unstable();
    hosts.dedup();

    if hosts.is_empty() {
        return None;
    }

    Regex::new(&format!(
        r"(?i)\b(?:{})(?::[0-9]{{1,5}})?\b",
        hosts.join("|")
    ))
    .ok()
}

fn clean_query(query: &str) -> String {
    query
        .split(['&', ';'])
        .filter(|pair| {
            let Some((key, value)) = form_urlencoded::parse(pair.as_bytes()).next() else {
                return false;
            };

            !(secret_key(&key) || key.eq_ignore_ascii_case("code") || nested_credential(&value))
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn nested_credential(value: &str) -> bool {
    let mut value = value.to_owned();

    loop {
        if value.contains("://") || HEADER.is_match(&value) || SECRET.is_match(&value) {
            return true;
        }

        let decoded = percent_decode_str(&value).decode_utf8_lossy();

        if decoded.len() >= value.len() {
            return false;
        }

        value = decoded.into_owned();
    }
}

fn normalized_key(key: &str) -> String {
    key.bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|byte| char::from(byte.to_ascii_lowercase()))
        .collect()
}

fn secret_key(key: &str) -> bool {
    let key = normalized_key(key);
    let key = key.as_str();

    key.ends_with("token")
        || key.ends_with("secret")
        || key.ends_with("password")
        || key.ends_with("signature")
        || key.starts_with("xamz")
        || key.starts_with("xgoog")
        || matches!(
            key,
            "apikey"
                | "xapikey"
                | "authorization"
                | "xembyauthorization"
                | "proxyauthorization"
                | "pw"
                | "pin"
                | "cookie"
                | "setcookie"
                | "sig"
                | "policy"
                | "keypairid"
                | "credential"
                | "credentials"
                | "pincode"
                | "quickconnectcode"
                | "hdnea"
                | "hdnts"
        )
}

fn is_address_field(key: &str) -> bool {
    let key = normalized_key(key);
    let key = key.as_str();

    [
        "address",
        "host",
        "hostname",
        "origin",
        "endpoint",
        "endpoints",
        "url",
        "uri",
        "server",
        "peer",
        "base",
    ]
    .iter()
    .any(|suffix| key.ends_with(suffix))
}

fn is_path_field(key: &str) -> bool {
    let key = normalized_key(key);
    let key = key.as_str();

    [
        "path",
        "paths",
        "file",
        "files",
        "filename",
        "dir",
        "directory",
        "root",
    ]
    .iter()
    .any(|suffix| key.ends_with(suffix))
}
