use akaru_testkit::{Response, Server};
use serde_json::json;
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{Live, PHONE, TABLET, runs_alone};
use crate::{BookReaderData, ExtensionsData, PageKind, navigation::Page};

const ALONE: &str = "extend";
const NAME: &str = "Lantern Library";
const CHAPTER: &str = "Across the bay";
const LINE: &str = "The harbour lights went out one after the other.";
const PROVIDER: &str = r#"
class Provider {
    listNovels() {
        return [
            { id: "atlas", title: "The Midnight Atlas", synopsis: "A map of the islands that rise after sunset." },
            { id: "garden", title: "A Garden in Winter" }
        ];
    }

    search({ query }) {
        return this.listNovels().filter(book => book.title.toLowerCase().includes(query.toLowerCase()));
    }

    findNovel(id) {
        return {
            ...this.listNovels().find(book => book.id === id),
            author: "The Lantern Collective",
            categories: [
                { id: "port", order: 1, title: "Departure" },
                { id: "storm", order: 2, title: "The Storm Gate" }
            ]
        };
    }

    findChapters(id) {
        return [
            { id: id + "-1", number: 1, category: "port", title: "The compass" },
            { id: id + "-2", number: 2, category: "port", title: "Across the bay" },
            { id: id + "-3", number: 3, category: "storm", title: "Tidal charts" }
        ];
    }

    findChapterContent(id) {
        return { html: "<p>The harbour lights went out one after the other.</p><p>Nobody on the pier said a word.</p>" };
    }
}
"#;

fn installs_and_reads(size: PhysicalSize) {
    let live = Live::new(size);
    let extensions = live.ui.global::<ExtensionsData>();
    let reader = live.ui.global::<BookReaderData>();
    let manifest = json!({
        "id": "lantern-library",
        "name": NAME,
        "version": "1.0.0",
        "language": "javascript",
        "type": "novel-provider",
        "novelKind": "web-novel",
        "description": "Made-up novels for a test.",
        "payloadURI": "provider.js",
    });

    let library = live.session.runtime.block_on(Server::start(move |request| {
        match request.target.as_str() {
            "/lantern.json" => Response::new(200, manifest.to_string()),
            "/provider.js" => Response::new(200, PROVIDER),
            _ => Response::new(404, "{}"),
        }
    }));

    live.app
        .extensions()
        .unwrap()
        .allow_nearby_repositories()
        .unwrap();
    live.start(Page::Home, PageKind::Home);

    assert!(live.reach("Extensions"));

    live.rest();
    live.press_named("Add repository");
    live.until("the sheet", || extensions.get_modal() == "repository");
    live.write(
        "Repository address",
        &format!("{}/lantern.json", library.base.trim_end_matches('/')),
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
    live.write("Search extensions", NAME);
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
            .is_ok_and(|all| all.installed.iter().any(|one| one.entry.name == NAME))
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

    live.open_named(CHAPTER);
    live.until("the chapter", || {
        live.ui.get_page() == PageKind::BookReader && reader.get_blocks().row_count() > 1
    });
    live.rest();
    live.take("live", "novel-reader");

    assert!(live.placed_text(LINE).is_some());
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
