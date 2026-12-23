use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

const COLOURS: [&str; 6] = [
    "background",
    "border-color",
    "color",
    "drop-shadow-color",
    "opacity",
    "tint",
];
const STATES: [&str; 13] = [
    "active",
    "checked",
    "chosen",
    "current",
    "expanded",
    "focused",
    "has-hover",
    "hot",
    "hovered",
    "lit",
    "open",
    "pressed",
    "selected",
];
const FADED_ELSEWHERE: [(&str, &str); 5] = [
    ("components/banner.slint", "active-accent"),
    ("components/nav-bar.slint", "ink"),
    ("components/step-card.slint", "tint"),
    ("read-aloud.slint", "accent"),
    ("title/cinema.slint", "background"),
];
const MAY_APPEAR_AT_ONCE: [&str; 1] = ["manga-reader.slint"];

#[derive(Default)]
struct Element {
    head: String,
    changing: Vec<String>,
    animated: HashSet<String>,
}

struct Abrupt {
    property: String,
    base: String,
}

#[derive(Default)]
struct Parts {
    animated: HashMap<String, (Option<String>, HashSet<String>)>,
}

impl Parts {
    fn animates(&self, component: &str, property: &str) -> bool {
        self.animated.get(component).is_some_and(|(base, own)| {
            own.contains(property)
                || base
                    .as_deref()
                    .is_some_and(|base| self.animates(base, property))
        })
    }
}

fn slint_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();

        if path.is_dir() {
            slint_files(&path, found);
        } else if path.extension().is_some_and(|kind| kind == "slint") {
            found.push(path);
        }
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '-')
        .filter(|word| !word.is_empty())
}

fn follows_a_state(value: &str) -> bool {
    value.contains('?') && words(value).any(|word| STATES.contains(&word))
}

fn changing_colour(statement: &str) -> Option<String> {
    let (left, value) = statement.split_once(':')?;
    let name = left.split_whitespace().last()?;
    let declared = left.contains("property <color>") || left.contains("property <brush>");

    ((declared || COLOURS.contains(&name)) && follows_a_state(value)).then(|| name.to_owned())
}

fn component(head: &str) -> Option<(String, Option<String>)> {
    let mut words = words(head).skip_while(|word| *word != "component").skip(1);

    let name = words.next()?.to_owned();
    let base = (words.next() == Some("inherits"))
        .then(|| words.next())
        .flatten();

    Some((name, base.map(str::to_owned)))
}

fn read(source: &str, parts: &mut Parts) -> Vec<Abrupt> {
    let mut open: Vec<Element> = Vec::new();
    let mut found = Vec::new();
    let mut text = String::new();

    for letter in source.chars() {
        match letter {
            '{' => {
                let head = text.trim().lines().last().unwrap_or_default().to_owned();

                if let (Some(names), Some(element)) =
                    (head.trim().strip_prefix("animate "), open.last_mut())
                {
                    element
                        .animated
                        .extend(names.split(',').map(|name| name.trim().to_owned()));
                }
                open.push(Element {
                    head,
                    ..Element::default()
                });
                text.clear();
            }
            '}' => {
                let element = open.pop().expect("an element is open");
                let named = component(&element.head);

                let base = match &named {
                    Some((_, base)) => base.clone().unwrap_or_default(),
                    None => words(&element.head).last().unwrap_or_default().to_owned(),
                };

                found.extend(
                    element
                        .changing
                        .into_iter()
                        .filter(|property| !element.animated.contains(property))
                        .map(|property| Abrupt {
                            property,
                            base: base.clone(),
                        }),
                );
                if let Some((name, base)) = named {
                    parts.animated.insert(name, (base, element.animated));
                }
                text.clear();
            }
            ';' => {
                if let (Some(property), Some(element)) =
                    (changing_colour(text.trim()), open.last_mut())
                {
                    element.changing.push(property);
                }
                text.clear();
            }
            _ => text.push(letter),
        }
    }

    found
}

fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();

    slint_files(&root, &mut files);
    files
        .into_iter()
        .map(|file| {
            let name = file.strip_prefix(&root).unwrap().to_str().unwrap();

            (name.to_owned(), fs::read_to_string(&file).unwrap())
        })
        .collect()
}

#[test]
fn every_colour_that_follows_a_state_fades() {
    let mut parts = Parts::default();

    let found: Vec<_> = sources()
        .into_iter()
        .map(|(name, source)| (name, read(&source, &mut parts)))
        .collect();
    let abrupt: Vec<_> = found
        .iter()
        .flat_map(|(name, found)| found.iter().map(move |abrupt| (name.as_str(), abrupt)))
        .filter(|(name, abrupt)| {
            !parts.animates(&abrupt.base, &abrupt.property)
                && !FADED_ELSEWHERE.contains(&(name, &abrupt.property))
        })
        .map(|(name, abrupt)| format!("{name}: {} of {}", abrupt.property, abrupt.base))
        .collect();

    assert!(parts.animated.len() > 200, "{}", parts.animated.len());
    assert!(
        abrupt.is_empty(),
        "these change at once, give them `animate … {{ duration: Motion.quick; easing: Tokens.ease-calm; }}`:\n{}",
        abrupt.join("\n")
    );
}

#[test]
fn nothing_pops_in_under_the_pointer() {
    let popping: Vec<_> = sources()
        .into_iter()
        .filter(|(name, _)| !MAY_APPEAR_AT_ONCE.contains(&name.as_str()))
        .flat_map(|(name, source)| {
            source
                .lines()
                .map(str::trim)
                .filter(|line| line.starts_with("if ") && line.ends_with('{'))
                .filter_map(|line| line.split_once(": "))
                .filter(|(condition, _)| {
                    words(condition).any(|word| word == "has-hover" || word == "hovered")
                })
                .map(|(condition, _)| format!("{name}: {condition}"))
                .collect::<Vec<_>>()
        })
        .collect();

    assert!(
        popping.is_empty(),
        "let these fade with a presence from 0 to 1:\n{}",
        popping.join("\n")
    );
}

#[test]
fn an_abrupt_colour_is_found_and_an_inherited_fade_is_accepted() {
    let mut parts = Parts::default();

    let base = read(
        "component Soft { background: root.hot ? red : blue; animate background { duration: Motion.quick; } }",
        &mut parts,
    );
    let user = read(
        "component User inherits Soft { background: root.hot ? green : blue; Text { color: root.lit ? red : blue; } }",
        &mut parts,
    );

    assert!(base.is_empty());
    assert_eq!(
        user.iter()
            .filter(|abrupt| !parts.animates(&abrupt.base, &abrupt.property))
            .map(|abrupt| (abrupt.base.as_str(), abrupt.property.as_str()))
            .collect::<Vec<_>>(),
        [("Text", "color")]
    );
}
