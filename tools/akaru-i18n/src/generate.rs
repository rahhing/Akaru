use std::{collections::BTreeMap, fmt::Write, path::Path};

use serde_json::{Value, json};

use crate::{
    Error,
    catalog::{
        Catalog, Catalogs, Message, SOURCE_LOCALE, argument_names, load, source, template_parts,
        validate, write, write_json,
    },
    plurals::{Category, rule},
};

pub(crate) fn generate(input: &Path, output: &Path) -> Result<(), Error> {
    let catalogs = load(input)?;

    validate(&catalogs)?;

    let source = source(&catalogs)?;

    for (locale, catalog) in &catalogs {
        let path = output
            .join("slint")
            .join(locale)
            .join("LC_MESSAGES/akaru-slint.po");

        write(&path, po(locale, source, catalog)?)?;
    }

    write_json(
        &output.join("apple/Localizable.xcstrings"),
        &xcstrings(source, &catalogs),
    )
}

fn po(locale: &str, source: &Catalog, catalog: &Catalog) -> Result<String, Error> {
    let rule = rule(locale)?;
    let mut output = String::new();

    output.push_str("msgid \"\"\nmsgstr \"\"\n");
    po_line(&mut output, "", &format!("Language: {locale}\n"));
    po_line(&mut output, "", "MIME-Version: 1.0\n");
    po_line(&mut output, "", "Content-Type: text/plain; charset=UTF-8\n");
    po_line(&mut output, "", "Content-Transfer-Encoding: 8bit\n");
    po_line(
        &mut output,
        "",
        &format!(
            "Plural-Forms: nplurals={}; plural={};\n",
            rule.categories.len(),
            rule.expression
        ),
    );

    for (key, message) in &catalog.messages {
        output.push('\n');

        if let Some(comment) = source.comments.get(key) {
            for line in comment.lines() {
                writeln!(output, "#. {line}").unwrap();
            }
        }

        po_line(&mut output, "msgctxt ", key);

        match (&source.messages[key], message) {
            (Message::Text(original), Message::Text(text)) => {
                let names = argument_names(original, false);

                po_line(&mut output, "msgid ", &slint(original, &names, false));
                po_line(&mut output, "msgstr ", &slint(text, &names, false));
            }
            (Message::Plural(original), Message::Plural(forms)) => {
                let other = original[&Category::Other].text();
                let names = argument_names(other, true);

                po_line(
                    &mut output,
                    "msgid ",
                    &slint(original[&Category::One].text(), &names, true),
                );
                po_line(&mut output, "msgid_plural ", &slint(other, &names, true));

                for (index, category) in rule.categories.iter().enumerate() {
                    let form = forms.get(category).unwrap_or(&forms[&Category::Other]);

                    po_line(
                        &mut output,
                        &format!("msgstr[{index}] "),
                        &slint(form.text(), &names, true),
                    );
                }
            }
            _ => unreachable!("validated message kinds"),
        }
    }

    Ok(output)
}

fn po_line(output: &mut String, prefix: &str, text: &str) {
    output.push_str(prefix);
    output.push('"');

    for character in text.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character => output.push(character),
        }
    }

    output.push_str("\"\n");
}

fn slint(template: &str, names: &[&str], plural: bool) -> String {
    let mut output = String::new();

    for (text, name) in template_parts(template) {
        output.push_str(&text.replace('{', "{{").replace('}', "}}"));

        match name {
            Some("n") if plural => output.push_str("{n}"),
            Some(name) => write!(output, "{{{}}}", names.binary_search(&name).unwrap()).unwrap(),
            None => (),
        }
    }

    output
}

fn xcstrings(source: &Catalog, catalogs: &Catalogs) -> Value {
    let strings = source
        .messages
        .iter()
        .map(|(key, message)| {
            let (names, plural) = match message {
                Message::Text(text) => (argument_names(text, false), false),
                Message::Plural(forms) => {
                    (argument_names(forms[&Category::Other].text(), true), true)
                }
            };

            let localizations = catalogs
                .iter()
                .filter_map(|(locale, catalog)| {
                    let local = catalog.messages.get(key)?;
                    let localization = match local {
                        Message::Text(text) => string_unit(apple(text, &names, plural)),
                        Message::Plural(forms) => {
                            let forms: BTreeMap<_, _> = forms
                                .iter()
                                .map(|(category, form)| {
                                    (
                                        category.name(),
                                        string_unit(apple(form.text(), &names, plural)),
                                    )
                                })
                                .collect();

                            json!({ "variations": { "plural": forms } })
                        }
                    };

                    Some((locale, localization))
                })
                .collect::<BTreeMap<_, _>>();

            let comment = source
                .comments
                .get(key)
                .map(|text| ("comment", json!(text)));

            let entry = [
                ("extractionState", json!("manual")),
                ("localizations", json!(localizations)),
            ]
            .into_iter()
            .chain(comment)
            .collect::<BTreeMap<_, _>>();

            (key, entry)
        })
        .collect::<BTreeMap<_, _>>();

    json!({ "sourceLanguage": SOURCE_LOCALE, "strings": strings, "version": "1.0" })
}

fn string_unit(value: String) -> Value {
    json!({ "stringUnit": { "state": "translated", "value": value } })
}

fn apple(template: &str, names: &[&str], plural: bool) -> String {
    let mut output = String::new();

    for (text, name) in template_parts(template) {
        if plural || !names.is_empty() {
            output.push_str(&text.replace('%', "%%"));
        } else {
            output.push_str(text);
        }

        match name {
            Some("n") if plural => output.push_str("%1$lld"),
            Some(name) => {
                let position = names.binary_search(&name).unwrap() + if plural { 2 } else { 1 };

                write!(output, "%{position}$@").unwrap();
            }
            None => (),
        }
    }

    output
}
