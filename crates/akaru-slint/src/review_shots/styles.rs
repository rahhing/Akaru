use std::collections::BTreeSet;

use slint::{ComponentHandle, Model};

use super::review_window;
use crate::{MountedStyles, styles::STYLES};

#[test]
fn every_listed_style_has_its_folder_and_every_folder_is_listed() {
    let (_pump, ui, _context) = review_window(1024, 640);

    let folders: BTreeSet<_> = ui
        .global::<MountedStyles>()
        .get_keys()
        .iter()
        .map(|key| key.to_string())
        .collect();
    let listed: BTreeSet<_> = STYLES.iter().map(|style| style.key.to_owned()).collect();
    let names: BTreeSet<_> = STYLES.iter().map(|style| style.name).collect();

    assert_eq!(folders, listed);
    assert_eq!(listed.len(), STYLES.len());
    assert_eq!(names.len(), STYLES.len());
    assert!(
        STYLES
            .iter()
            .all(|style| !style.line.is_empty() && !style.preview.is_empty())
    );
}
