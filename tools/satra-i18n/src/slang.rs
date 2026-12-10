use std::{collections::BTreeMap, path::Path};

use serde_json::Value;

use crate::{
    Error,
    catalog::{
        Catalog, Catalogs, Message, PluralForm, locale_files, read_json, validate, write_json,
    },
    plurals::Category,
};

pub(crate) fn import(input: &Path, output: &Path) -> Result<(), Error> {
    let catalogs = locale_files(input, ".i18n.json")?
        .into_iter()
        .map(|(locale, path)| {
            let root: BTreeMap<String, Value> = read_json(&path)?;
            let mut catalog = Catalog::default();

            flatten(&locale, "", root, &mut catalog.messages)?;

            Ok((locale, catalog))
        })
        .collect::<Result<Catalogs, Error>>()?;

    validate(&catalogs)?;

    for (locale, catalog) in &catalogs {
        write_json(&output.join(format!("{locale}.json")), catalog)?;
    }

    Ok(())
}

fn flatten(
    locale: &str,
    prefix: &str,
    children: impl IntoIterator<Item = (String, Value)>,
    messages: &mut BTreeMap<String, Message>,
) -> Result<(), Error> {
    for (name, value) in children {
        let key = format!("{prefix}{name}");
        let message = match value {
            Value::String(text) if text.is_empty() => continue,
            Value::String(text) => Message::Text(text),
            Value::Object(object)
                if object.contains_key("other")
                    && object.keys().all(|category| is_plural_category(category)) =>
            {
                let forms: BTreeMap<Category, String> =
                    serde_json::from_value(Value::Object(object)).map_err(|source| {
                        Error::SlangPlural {
                            locale: locale.into(),
                            key: key.clone(),
                            source,
                        }
                    })?;
                let forms = forms
                    .into_iter()
                    .filter(|(_, text)| !text.is_empty())
                    .map(|(category, text)| (category, import_form(locale, &key, category, text)))
                    .collect::<BTreeMap<_, _>>();

                if forms.is_empty() {
                    continue;
                }

                Message::Plural(forms)
            }
            Value::Object(object) => {
                flatten(locale, &format!("{key}."), object, messages)?;
                continue;
            }
            _ => {
                return Err(Error::SlangValue {
                    locale: locale.into(),
                    key,
                });
            }
        };

        if messages.insert(key.clone(), message).is_some() {
            return Err(Error::DuplicateSlangKey {
                locale: locale.into(),
                key,
            });
        }
    }

    Ok(())
}

fn is_plural_category(category: &str) -> bool {
    matches!(category, "zero" | "one" | "two" | "few" | "many" | "other")
}

fn import_form(locale: &str, key: &str, category: Category, text: String) -> PluralForm {
    if (locale, key, category, text.as_str())
        == (
            "es",
            "mediaMenu.deleteEpisodeCountWarning",
            Category::One,
            "Esto elimina el único episodio que contiene y su archivo.",
        )
    {
        PluralForm::implicit(text)
    } else {
        PluralForm::Text(text)
    }
}
