use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

type Place<'a> = (usize, &'a str);

struct Element<'a> {
    component: Option<&'a str>,
    base: Option<&'a str>,
    line: usize,
    own: String,
}

impl Element<'_> {
    fn binds(&self, wanted: impl Fn(&str) -> bool) -> bool {
        self.own
            .split([';', '\n'])
            .filter_map(|part| part.split_once(':'))
            .any(|(name, _)| wanted(name.trim()))
    }

    fn rounded(&self) -> bool {
        self.binds(|name| name.starts_with("border-") && name.ends_with("radius"))
    }

    fn clips(&self) -> bool {
        self.binds(|name| name == "clip")
    }
}

fn own_bindings(body: &str) -> String {
    let mut depth = 0_usize;
    let mut own = String::new();

    for character in body.chars() {
        match character {
            '{' => depth += 1,
            '}' if depth == 0 => break,
            '}' => {
                depth -= 1;
                own.push(';');
            }
            _ if depth == 0 => own.push(character),
            _ => {}
        }
    }
    own
}

fn elements(source: &str) -> Vec<Element<'_>> {
    source
        .match_indices('{')
        .map(|(open, _)| {
            let head = source[..open]
                .rsplit(['{', '}', ';'])
                .next()
                .unwrap_or_default();
            let words = head.split_whitespace().collect::<Vec<_>>();
            let after = |word| {
                let at = words.iter().position(|found| *found == word)?;
                words.get(at + 1).copied()
            };
            let component = after("component");

            Element {
                component,
                base: match component {
                    Some(_) => after("inherits"),
                    None => words.last().copied(),
                },
                line: source[..open].matches('\n').count() + 1,
                own: own_bindings(&source[open + 1..]),
            }
        })
        .collect()
}

fn lost_corners(sources: &[&str]) -> Vec<(usize, usize)> {
    let files = sources
        .iter()
        .map(|source| elements(source))
        .collect::<Vec<_>>();
    let every = || {
        files
            .iter()
            .enumerate()
            .flat_map(|(file, elements)| elements.iter().map(move |element| (file, element)))
    };
    let declared = every()
        .filter_map(|(file, element)| Some((file, element.component?)))
        .collect::<HashSet<Place>>();
    let square = |file, element: &Element, found: &HashSet<Place>| {
        element.base.is_some_and(|base| {
            if declared.contains(&(file, base)) {
                found.contains(&(file, base))
            } else {
                found.iter().any(|(_, name)| *name == base)
            }
        })
    };
    let mut found = HashSet::<Place>::new();

    loop {
        let next = every()
            .filter(|(file, element)| {
                !element.rounded() && (element.clips() || square(*file, element, &found))
            })
            .filter_map(|(file, element)| Some((file, element.component?)))
            .collect::<HashSet<_>>();

        if next == found {
            break;
        }
        found = next;
    }

    every()
        .filter(|(file, element)| element.rounded() && square(*file, element, &found))
        .map(|(file, element)| (file, element.line))
        .collect()
}

fn interface_files(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .flat_map(|path| {
            if path.is_dir() {
                interface_files(&path)
            } else {
                vec![path]
            }
        })
        .filter(|path| path.extension().is_some_and(|kind| kind == "slint"))
        .collect()
}

#[test]
fn a_radius_on_a_component_that_clips_square_is_found() {
    let shared = "export component Still inherits Rectangle {
        clip: true;
        Rectangle { border-radius: 4px; }
    }
    export component Cover inherits Still { }
    export component Round inherits Rectangle {
        in property <length> corner;
        clip: true;
        border-radius: root.corner;
    }
    component Cell { clip: true; }";
    let page = "component Cell { }
    component Page {
        if root.shown: Still {
            border-radius: 8px;
        }
        cover := Cover { width: 4px; border-top-left-radius: 8px; }
        Still { animate opacity { duration: 1ms; } }
        Round { border-radius: 8px; }
        Cell { border-radius: 8px; }
    }
    component Tile inherits Still { border-radius: 8px; }";

    assert_eq!(lost_corners(&[shared, page]), [(1, 3), (1, 6), (1, 11)]);
}

#[test]
fn no_radius_is_lost_on_a_component_that_clips_square() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../akaru-ui/ui");
    let paths = interface_files(&root);
    let texts = paths
        .iter()
        .map(|path| fs::read_to_string(path).unwrap())
        .collect::<Vec<_>>();
    let sources = texts.iter().map(String::as_str).collect::<Vec<_>>();

    let lost = lost_corners(&sources)
        .into_iter()
        .map(|(file, line)| {
            let path = paths[file].strip_prefix(&root).unwrap();

            format!("{}:{line}", path.display())
        })
        .collect::<Vec<_>>();

    assert!(sources.len() > 50, "{}", sources.len());
    assert!(
        lost.is_empty(),
        "a component with clip but no border-radius of its own ignores the radius set here, \
         give it a corner property instead:\n{}",
        lost.join("\n"),
    );
}
