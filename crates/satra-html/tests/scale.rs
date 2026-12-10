use std::{fmt::Write, thread};

use satra_html::{Document, Selection, SelectorError, validate_selector};

const SMALL_STACK_BYTES: usize = 512 * 1024;
const LISTING_ITEMS: usize = 20_000;
const NESTING_DEPTH: usize = 4_000;
const CHAIN_LENGTH: usize = 100_000;

fn on_small_stack(work: impl FnOnce() + Send + 'static) {
    thread::Builder::new()
        .stack_size(SMALL_STACK_BYTES)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap();
}

fn listing_html(items: usize) -> String {
    let mut html = String::from(r#"<html><body><div id="list">"#);

    for index in 0..items {
        write!(
            html,
            r#"<div class="item" data-id="{index}"><a href="/watch/{index}">Episode {index}</a><span class="meta">{index} views</span></div>"#
        )
        .unwrap();
    }
    html.push_str("</div></body></html>");
    html
}

fn nested_html(depth: usize) -> String {
    let mut html = String::from("<html><body>");

    for _ in 1..depth {
        html.push_str("<div>");
    }
    html.push_str(r#"<div id="deepest">core"#);
    for _ in 0..depth {
        html.push_str("</div>");
    }
    html.push_str("</body></html>");
    html
}

fn data_ids(selection: &Selection) -> Vec<String> {
    selection
        .iter()
        .filter_map(|node| node.data("id"))
        .collect()
}

#[test]
fn multi_megabyte_listing() {
    on_small_stack(|| {
        let html = listing_html(LISTING_ITEMS);
        let root = Document::parse(&html).root();

        let items = root.find("div.item");
        let links = root.find(".item a[href^='/watch/']");
        let ids = data_ids(&items);

        assert!(html.len() > 2_000_000);
        assert_eq!(items.len(), LISTING_ITEMS);
        assert_eq!(links.len(), LISTING_ITEMS);
        assert_eq!(ids.len(), LISTING_ITEMS);
        assert_eq!(ids.last().map(String::as_str), Some("19999"));
        assert_eq!(links.parents().len(), LISTING_ITEMS + 3);
        assert_eq!(links.closest(".item").len(), LISTING_ITEMS);
        assert_eq!(items.has("span.meta").len(), LISTING_ITEMS);
        assert_eq!(items.last().prev_all().len(), LISTING_ITEMS - 1);
        assert_eq!(items.eq(10_000).siblings().len(), LISTING_ITEMS - 1);
        assert_eq!(items.children_filtered("a").len(), LISTING_ITEMS);
        assert_eq!(root.find(":contains('Episode 19999')").len(), 6);
        assert!(root.text().contains("Episode 19999"));
        assert!(root.html().is_some_and(|rendered| {
            rendered.ends_with("19999 views</span></div></div></body></html>")
        }));
    });
}

#[test]
fn deeply_nested_document() {
    on_small_stack(|| {
        let html = nested_html(NESTING_DEPTH);
        let root = Document::parse(&html).root();

        let divs = root.find("div");
        let deepest = root.find("#deepest");
        let rendered = root.html().unwrap_or_default();

        assert_eq!(divs.len(), NESTING_DEPTH);
        assert_eq!(deepest.parents().len(), NESTING_DEPTH + 1);
        assert_eq!(deepest.closest("body").len(), 1);
        assert_eq!(deepest.parents_until("body").len(), NESTING_DEPTH - 1);
        assert_eq!(root.find("body > div").find("#deepest").len(), 1);
        assert_eq!(root.find("div:has(#deepest)").len(), NESTING_DEPTH - 1);
        assert_eq!(root.find("body > div").has("#deepest").len(), 1);
        assert_eq!(root.find("div div div #deepest").len(), 1);
        assert_eq!(root.text(), "core");
        assert_eq!(rendered.matches("</div>").count(), NESTING_DEPTH);
        assert!(rendered.contains(r#"<div id="deepest">core</div>"#));
    });
}

#[test]
fn largest_accepted_selectors_match_on_a_small_stack() {
    on_small_stack(|| {
        let root = Document::parse(&nested_html(NESTING_DEPTH)).root();

        let longest_chain = format!("{}#deepest", "div ".repeat(127));
        let too_long_chain = format!("{}#deepest", "div ".repeat(128));
        let deepest_nesting = format!("{}#deepest{}", ":not(".repeat(15), ")".repeat(15));
        let too_deep_nesting = format!("{}#deepest{}", ":not(".repeat(16), ")".repeat(16));

        assert_eq!(root.find(&longest_chain).len(), 1);
        assert!(matches!(
            validate_selector(&too_long_chain),
            Err(SelectorError::TooManyCompoundSelectors { limit: 128 })
        ));
        assert_eq!(root.find(&deepest_nesting).len(), NESTING_DEPTH + 2);
        assert!(matches!(
            validate_selector(&too_deep_nesting),
            Err(SelectorError::NestingTooDeep { limit: 16 })
        ));
    });
}

#[test]
fn long_chains_of_previous_selections() {
    on_small_stack(|| {
        let html = listing_html(2_000);
        let root = Document::parse(&html).root();

        let mut current = root.find("div.item").first();

        for _ in 1..2_000 {
            current = current.next();
        }

        let last_id = current.data("id");
        let before_last = current.end().data("id");

        let mut filtered = root.find("div.item");

        for _ in 0..CHAIN_LENGTH {
            filtered = filtered.filter("div");
        }

        let filtered_len = filtered.len();

        drop(filtered);

        assert_eq!(last_id.as_deref(), Some("1999"));
        assert_eq!(before_last.as_deref(), Some("1998"));
        assert_eq!(filtered_len, 2_000);
    });
}

#[test]
fn shared_history_survives_dropping_a_branch() {
    let root = Document::parse(&listing_html(3)).root();

    let items = root.find("div.item");
    let first = items.first();
    let last = items.last();

    drop(first);

    assert_eq!(last.end().len(), 3);
    assert_eq!(last.end().end().len(), 1);
}
