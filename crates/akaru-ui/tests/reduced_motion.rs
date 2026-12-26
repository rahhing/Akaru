use std::{
    fs,
    path::{Path, PathBuf},
};

const TIMES: [&str; 2] = ["duration", "delay"];
const SET_FROM_MOTION_BY_ITS_FUNCTIONS: [(&str, &str); 2] = [
    ("components/carousel.slint", "root.travel-time"),
    (
        "components/finger.slint",
        "root.runs ? root.lasts * 1ms : 0ms",
    ),
];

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

fn animations(source: &str) -> impl Iterator<Item = &str> {
    source
        .match_indices("animate ")
        .filter(|(start, _)| source[..*start].ends_with([' ', '\n', '{', ';', '}']))
        .map(|(start, _)| {
            let rest = &source[start..];

            &rest[..rest.find('}').expect("an animation ends") + 1]
        })
}

fn times(animation: &str) -> impl Iterator<Item = (&'static str, String)> {
    TIMES.into_iter().filter_map(|name| {
        let (_, rest) = animation.split_once(&format!("{name}:"))?;
        let (value, _) = rest.split_once(';')?;

        Some((name, value.trim().to_owned()))
    })
}

fn kept_in_a_property<'a>(source: &'a str, value: &str) -> Option<&'a str> {
    let name = value.strip_prefix("root.")?;
    let (_, rest) = source.split_once(&format!("property <duration> {name}:"))?;
    let (kept, _) = rest.split_once(';')?;

    Some(kept.trim())
}

fn branches(value: &str) -> Option<(&str, &str, &str)> {
    let (condition, rest) = value.split_once('?')?;
    let mut open = 0;

    let end = rest.char_indices().find_map(|(index, letter)| {
        match letter {
            '?' => open += 1,
            ':' if open == 0 => return Some(index),
            ':' => open -= 1,
            _ => {}
        }
        None
    })?;

    Some((condition, &rest[..end], &rest[end + 1..]))
}

fn stops_with_motion(value: &str) -> bool {
    match branches(value) {
        Some((condition, moving, still)) => {
            stops_with_motion(still)
                && (condition.contains("Motion.on") || stops_with_motion(moving))
        }
        None => value.trim().starts_with("Motion.") || value.trim() == "0ms",
    }
}

#[test]
fn every_animation_takes_its_time_from_the_motion_setting() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();
    let mut seen = 0;
    let mut stray = Vec::new();

    slint_files(&root, &mut files);

    for file in files {
        let source = fs::read_to_string(&file).unwrap();
        let name = file.strip_prefix(&root).unwrap().to_str().unwrap();

        for animation in animations(&source) {
            seen += 1;

            for (time, value) in times(animation) {
                let excused = SET_FROM_MOTION_BY_ITS_FUNCTIONS
                    .iter()
                    .any(|&(file, kept)| file == name && kept == value);

                let followed = kept_in_a_property(&source, &value).unwrap_or(&value);

                if !excused && !stops_with_motion(followed) {
                    stray.push(format!("{name}: {time}: {value}"));
                }
            }
        }
    }

    assert!(seen > 200, "only {seen} animations were found");
    assert!(
        stray.is_empty(),
        "these animations keep moving with reduced motion:\n{}",
        stray.join("\n")
    );
}

#[test]
fn a_time_of_its_own_is_found() {
    assert!(stops_with_motion("Motion.base"));
    assert!(stops_with_motion(
        "root.lit ? Motion.base : root.near ? Motion.quick : 0ms"
    ));
    assert!(stops_with_motion("root.open && Motion.on ? 350ms : 0ms"));

    assert!(!stops_with_motion("200ms"));
    assert!(!stops_with_motion("root.lit ? Motion.base : 90ms"));
    assert!(!stops_with_motion("root.lit ? 90ms : Motion.base"));
}

#[test]
fn a_time_kept_in_a_property_is_followed_to_where_it_is_set() {
    let source = "out property <duration> change: root.lit ? Motion.base : 90ms;";

    assert_eq!(
        kept_in_a_property(source, "root.change"),
        Some("root.lit ? Motion.base : 90ms")
    );
    assert_eq!(kept_in_a_property(source, "root.travel-time"), None);
    assert_eq!(kept_in_a_property(source, "Motion.base"), None);
}
