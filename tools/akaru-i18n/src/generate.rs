use std::{fmt::Write, path::Path};

use crate::{
    Error,
    catalog::{Catalog, Message, argument_names, load, source, template_parts, validate, write},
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

    Ok(())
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
