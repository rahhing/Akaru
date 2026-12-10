use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    Error,
    plurals::{Category, rule},
};

pub(crate) const SOURCE_LOCALE: &str = "en";

pub(crate) type Catalogs = BTreeMap<String, Catalog>;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Catalog {
    pub(crate) messages: BTreeMap<String, Message>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) comments: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
pub(crate) enum Message {
    Text(String),
    Plural(BTreeMap<Category, PluralForm>),
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
pub(crate) enum PluralForm {
    Text(String),
    Implicit(ImplicitCount),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImplicitCount {
    implicit_count: String,
}

impl PluralForm {
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Text(text) => text,
            Self::Implicit(form) => &form.implicit_count,
        }
    }

    pub(crate) fn implicit(text: String) -> Self {
        Self::Implicit(ImplicitCount {
            implicit_count: text,
        })
    }
}

pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, Error> {
    let bytes = fs::read(path).map_err(|source| Error::Read {
        path: path.into(),
        source,
    })?;

    serde_json::from_slice(&bytes).map_err(|source| Error::Decode {
        path: path.into(),
        source,
    })
}

pub(crate) fn write(path: &Path, contents: impl AsRef<[u8]>) -> Result<(), Error> {
    fs::create_dir_all(path.parent().unwrap_or_else(|| Path::new(".")))
        .and_then(|()| fs::write(path, contents))
        .map_err(|source| Error::Write {
            path: path.into(),
            source,
        })
}

pub(crate) fn write_json(path: &Path, data: &impl Serialize) -> Result<(), Error> {
    let mut bytes = serde_json::to_vec_pretty(data).map_err(|source| Error::Encode {
        path: path.into(),
        source,
    })?;

    bytes.push(b'\n');

    write(path, bytes)
}

pub(crate) fn locale_files(
    directory: &Path,
    suffix: &str,
) -> Result<BTreeMap<String, PathBuf>, Error> {
    let read_error = |source| Error::Read {
        path: directory.into(),
        source,
    };
    let mut paths = BTreeMap::new();

    for entry in fs::read_dir(directory).map_err(read_error)? {
        let path = entry.map_err(read_error)?.path();

        if let Some(locale) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix(suffix))
        {
            rule(locale)?;
            paths.insert(locale.to_owned(), path);
        }
    }

    Ok(paths)
}

pub(crate) fn load(directory: &Path) -> Result<Catalogs, Error> {
    locale_files(directory, ".json")?
        .into_iter()
        .map(|(locale, path)| Ok((locale, read_json(&path)?)))
        .collect()
}

pub(crate) fn template_parts(template: &str) -> impl Iterator<Item = (&str, Option<&str>)> {
    let mut remaining = Some(template);

    std::iter::from_fn(move || {
        let text = remaining.take()?;

        match text.split_once("${") {
            Some((literal, rest)) => {
                let (name, tail) = rest.split_once('}').unwrap_or(("", ""));

                remaining = Some(tail);
                Some((literal, Some(name)))
            }
            None => Some((text, None)),
        }
    })
}

fn placeholders<'a>(locale: &str, key: &str, text: &'a str) -> Result<BTreeSet<&'a str>, Error> {
    if text.trim().is_empty()
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(Error::InvalidText {
            locale: locale.into(),
            key: key.into(),
        });
    }

    template_parts(text)
        .filter_map(|(_, name)| name)
        .map(|name| {
            let mut bytes = name.bytes();

            let valid = bytes
                .next()
                .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
                && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');

            valid
                .then_some(name)
                .ok_or_else(|| Error::InvalidPlaceholder {
                    locale: locale.into(),
                    key: key.into(),
                    name: name.into(),
                })
        })
        .collect()
}

fn match_placeholders(
    locale: &str,
    key: &str,
    category: Option<Category>,
    expected: BTreeSet<&str>,
    received: BTreeSet<&str>,
) -> Result<(), Error> {
    if expected != received {
        return Err(Error::PlaceholderMismatch {
            locale: locale.into(),
            key: key.into(),
            category,
            missing: expected
                .difference(&received)
                .map(|name| (*name).into())
                .collect(),
            unexpected: received
                .difference(&expected)
                .map(|name| (*name).into())
                .collect(),
        });
    }

    Ok(())
}

pub(crate) fn source(catalogs: &Catalogs) -> Result<&Catalog, Error> {
    catalogs.get(SOURCE_LOCALE).ok_or(Error::MissingSource)
}

pub(crate) fn validate(catalogs: &Catalogs) -> Result<(), Error> {
    let english = source(catalogs)?;

    for (locale, catalog) in catalogs {
        if let Some(key) = catalog
            .comments
            .keys()
            .find(|key| locale != SOURCE_LOCALE || !english.messages.contains_key(*key))
        {
            return Err(Error::InvalidComment {
                locale: locale.clone(),
                key: key.clone(),
            });
        }

        for (key, message) in &catalog.messages {
            let original = english.messages.get(key).ok_or_else(|| Error::UnknownKey {
                locale: locale.clone(),
                key: key.clone(),
            })?;

            if key.is_empty()
                || !key.split('.').all(|segment| {
                    !segment.is_empty()
                        && segment
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                })
            {
                return Err(Error::InvalidKey(key.clone()));
            }

            match (original, message) {
                (Message::Text(original), Message::Text(text)) => match_placeholders(
                    locale,
                    key,
                    None,
                    placeholders(SOURCE_LOCALE, key, original)?,
                    placeholders(locale, key, text)?,
                )?,
                (Message::Plural(original), Message::Plural(forms)) => {
                    validate_plural(locale, key, original, forms)?
                }
                _ => {
                    return Err(Error::MessageKind {
                        locale: locale.clone(),
                        key: key.clone(),
                    });
                }
            }
        }
    }

    Ok(())
}

fn validate_plural(
    locale: &str,
    key: &str,
    original: &BTreeMap<Category, PluralForm>,
    forms: &BTreeMap<Category, PluralForm>,
) -> Result<(), Error> {
    let source_form = |category| {
        original.get(&category).ok_or_else(|| Error::MissingForm {
            locale: SOURCE_LOCALE.into(),
            key: key.into(),
            category,
        })
    };
    let other = placeholders(SOURCE_LOCALE, key, source_form(Category::Other)?.text())?;
    let one = placeholders(SOURCE_LOCALE, key, source_form(Category::One)?.text())?;

    if !other.contains("n") {
        return Err(Error::MissingCount(key.into()));
    }

    match_placeholders(SOURCE_LOCALE, key, Some(Category::One), other.clone(), one)?;

    if !forms.contains_key(&Category::Other) {
        return Err(Error::MissingForm {
            locale: locale.into(),
            key: key.into(),
            category: Category::Other,
        });
    }

    let rules = rule(locale)?;

    for (&category, form) in forms {
        let mut expected = other.clone();

        if matches!(form, PluralForm::Implicit(_)) {
            if locale == SOURCE_LOCALE || !rules.fixed_count(category) {
                return Err(Error::InvalidImplicitCount {
                    locale: locale.into(),
                    key: key.into(),
                    category,
                });
            }

            expected.remove("n");
        }

        match_placeholders(
            locale,
            key,
            Some(category),
            expected,
            placeholders(locale, key, form.text())?,
        )?;
    }

    Ok(())
}

pub(crate) fn argument_names(template: &str, is_plural: bool) -> Vec<&str> {
    template_parts(template)
        .filter_map(|(_, name)| name)
        .filter(|name| !is_plural || *name != "n")
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
