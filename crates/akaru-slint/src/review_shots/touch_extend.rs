use akaru_stage::{
    Service,
    words::{NOVEL_CHAPTER, NOVEL_LINES, NOVEL_PARTS, NOVELS},
};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{LAID_TABLET, Live, PHONE, TABLET, runs_alone};
use crate::{BookReaderData, ExtensionsData, PageKind, navigation::Page};

const ALONE: &str = "extend";

fn installs_and_reads(size: PhysicalSize) {
    let live = Live::new(size);
    let extensions = live.ui.global::<ExtensionsData>();
    let reader = live.ui.global::<BookReaderData>();

    live.stage.welcome(&[Service::Market]);
    live.start(Page::Home, PageKind::Home);

    assert!(live.reach("Extensions"));

    live.rest();
    live.press_named("Add repository");
    live.until("the sheet", || extensions.get_modal() == "repository");
    live.write(
        "Repository address",
        &format!("{}/lantern.json", Service::Market.address()),
    );
    live.wait(super::MOVEMENT);
    live.take("live", "extension-repository");

    let known = extensions.get_repositories().row_count();

    live.press(live.lowest("Add repository"));
    live.until("the new repository", || {
        extensions.get_repositories().row_count() > known
    });
    live.until("the closed sheet", || extensions.get_modal().is_empty());
    live.wait(super::MOVEMENT);
    live.press_named("Browse");
    live.write("Search extensions", NOVELS);
    live.until("the extension", || live.named("Install").is_some());
    live.wait(super::MOVEMENT);
    live.take("live", "extension-found");
    live.press_named("Install");
    live.until("the question", || {
        !extensions.get_busy() && !extensions.get_modal().is_empty()
    });
    live.wait(super::MOVEMENT);
    live.take("live", "extension-consent");
    live.press_named(&extensions.get_modal_action());
    live.until("the installed extension", || {
        live.app
            .extensions()
            .unwrap()
            .snapshot()
            .is_ok_and(|all| all.installed.iter().any(|one| one.entry.name == NOVELS))
    });
    live.until("the closed question", || extensions.get_modal().is_empty());
    live.wait(super::MOVEMENT);

    assert!(live.reach("Novels"));

    live.rest();
    live.press_named("Web novels");
    live.rest();
    live.take("live", "novels");
    live.press_named("Details");
    live.until("the novel", || live.named("Start reading").is_some());
    live.rest();
    live.take("live", "novel");

    for (part, chapter) in NOVEL_PARTS {
        live.press_named(part);
        live.rest();
        live.find_by_scrolling(chapter);
    }

    live.take("live", "novel-parts");
    live.press_named(NOVEL_CHAPTER);
    live.until("the chapter", || {
        live.ui.get_page() == PageKind::BookReader && reader.get_blocks().row_count() > 1
    });
    live.rest();
    live.take("live", "novel-reader");

    assert!(live.placed_text(NOVEL_LINES[0]).is_some());
}

#[test]
fn a_novel_is_read_from_a_new_extension_on_a_phone() {
    if runs_alone(ALONE, "a_novel_is_read_from_a_new_extension_on_a_phone") {
        installs_and_reads(PHONE);
    }
}

#[test]
fn a_novel_is_read_from_a_new_extension_on_a_tablet() {
    if runs_alone(ALONE, "a_novel_is_read_from_a_new_extension_on_a_tablet") {
        installs_and_reads(TABLET);
    }
}

#[test]
fn a_novel_is_read_from_a_new_extension_on_a_laid_tablet() {
    if runs_alone(
        ALONE,
        "a_novel_is_read_from_a_new_extension_on_a_laid_tablet",
    ) {
        installs_and_reads(LAID_TABLET);
    }
}
