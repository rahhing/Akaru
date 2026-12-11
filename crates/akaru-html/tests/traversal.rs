use akaru_html::{Document, Selection};

const PAGE: &str = r#"<!DOCTYPE html>
<html><head><title>T</title></head><body>
<div id="outer" class="box">
  <ul id="list">
    <li id="a" class="item">Alpha</li>
    <li id="b" class="item special">Beta <span id="b-span">inner</span></li>
    <!-- note -->
    <li id="c" class="item">Gamma</li>
    <li id="d" class="item last">Delta</li>
  </ul>
  <p id="para">Text <em id="em">emphasis</em> tail</p>
</div>
</body></html>"#;

fn page() -> Selection {
    Document::parse(PAGE).root()
}

fn ids(selection: &Selection) -> Vec<String> {
    selection
        .iter()
        .map(|node| node.attr("id").unwrap_or_else(|| "?".to_owned()))
        .collect()
}

#[test]
fn find_returns_descendants_in_document_order() {
    let root = page();

    let items = root.find("li");
    let grouped = root.find("span, li");

    assert_eq!(ids(&items), ["a", "b", "c", "d"]);
    assert_eq!(ids(&grouped), ["a", "b", "b-span", "c", "d"]);
}

#[test]
fn find_from_several_nodes_removes_duplicates() {
    let root = page();

    let containers = root.find("ul, div");
    let items = containers.find("li");

    assert_eq!(ids(&containers), ["outer", "list"]);
    assert_eq!(ids(&items), ["a", "b", "c", "d"]);
}

#[test]
fn find_excludes_the_starting_node() {
    let root = page();

    let list = root.find("#list");

    assert!(list.find("ul").is_empty());
    assert_eq!(list.find("*").len(), 5);
    assert_eq!(root.find("html").len(), 1);
}

#[test]
fn children_return_element_children() {
    let root = page();

    let list = root.find("#list");

    assert_eq!(ids(&list.children()), ["a", "b", "c", "d"]);
    assert_eq!(ids(&list.children_filtered(".special, .last")), ["b", "d"]);
    assert!(list.children_filtered("li[").is_empty());
    assert_eq!(root.children().len(), 1);
    assert!(root.children().is("html"));
}

#[test]
fn contents_include_text_and_comment_nodes() {
    let root = page();

    let list = root.find("#list");
    let beta = root.find("#b").contents();

    assert_eq!(list.contents().len(), 11);
    assert_eq!(list.contents_filtered("").len(), 11);
    assert_eq!(ids(&list.contents_filtered("li")), ["a", "b", "c", "d"]);
    assert_eq!(beta.len(), 2);
    assert_eq!(beta.first().text(), "Beta ");
    assert_eq!(beta.last().text(), "inner");
    assert_eq!(list.contents().text(), list.text());
    assert_eq!(root.contents().len(), 2);
}

#[test]
fn parent_skips_the_document_node_and_deduplicates() {
    let root = page();

    let items = root.find("li");

    assert_eq!(ids(&items.parent()), ["list"]);
    assert_eq!(ids(&items.parent_filtered("ul")), ["list"]);
    assert!(items.parent_filtered("div").is_empty());
    assert!(root.find("html").parent().is_empty());
    assert!(root.parent().is_empty());
}

#[test]
fn parents_walk_up_to_html_in_first_seen_order() {
    let root = page();

    let from_span = root.find("#b-span").parents();
    let from_items = root.find("li").parents();

    assert_eq!(from_span.len(), 5);
    assert!(from_span.first().is("#b"));
    assert!(from_span.eq(1).is("#list"));
    assert!(from_span.eq(2).is("#outer"));
    assert!(from_span.eq(3).is("body"));
    assert!(from_span.eq(4).is("html"));
    assert_eq!(from_items.len(), 4);
    assert!(from_items.first().is("#list"));
    assert!(from_items.last().is("html"));
    assert_eq!(
        ids(&root.find("#b-span").parents_filtered("li, ul")),
        ["b", "list"]
    );
}

#[test]
fn parents_until_stops_before_the_match() {
    let root = page();

    let span = root.find("#b-span");

    assert_eq!(ids(&span.parents_until("#outer")), ["b", "list"]);
    assert_eq!(ids(&span.parents_filtered_until("li", "#outer")), ["b"]);
    assert_eq!(
        ids(&span.parents_filtered_until("ul", "li")),
        Vec::<String>::new()
    );
    assert_eq!(span.parents_until("[").len(), 5);
    assert!(span.parents_filtered_until("[", "#outer").is_empty());
}

#[test]
fn closest_tests_the_node_itself_first() {
    let root = page();

    let span = root.find("#b-span");
    let items = root.find("li");

    assert_eq!(ids(&span.closest("li")), ["b"]);
    assert_eq!(ids(&span.closest("span")), ["b-span"]);
    assert_eq!(ids(&span.closest(".box")), ["outer"]);
    assert_eq!(ids(&items.closest("ul")), ["list"]);
    assert_eq!(ids(&items.closest("li")), ["a", "b", "c", "d"]);
    assert!(span.closest("table").is_empty());
    assert!(span.closest("").is_empty());
}

#[test]
fn next_and_prev_skip_text_and_comment_nodes() {
    let root = page();

    let items = root.find("li");

    assert_eq!(ids(&root.find("#a").next()), ["b"]);
    assert_eq!(ids(&root.find("#b").next()), ["c"]);
    assert_eq!(ids(&root.find("#c").prev()), ["b"]);
    assert_eq!(ids(&items.next()), ["b", "c", "d"]);
    assert_eq!(ids(&items.prev()), ["a", "b", "c"]);
    assert_eq!(ids(&items.next_filtered(".last")), ["d"]);
    assert_eq!(ids(&items.prev_filtered(".special")), ["b"]);
    assert!(root.find("#d").next().is_empty());
    assert!(root.find("#a").prev().is_empty());
}

#[test]
fn next_all_and_prev_all_keep_traversal_order() {
    let root = page();

    let first = root.find("#a");
    let last = root.find("#d");

    assert_eq!(ids(&first.next_all()), ["b", "c", "d"]);
    assert_eq!(ids(&first.next_all_filtered(".special, .last")), ["b", "d"]);
    assert_eq!(ids(&last.prev_all()), ["c", "b", "a"]);
    assert_eq!(ids(&last.prev_all_filtered(":not(.special)")), ["c", "a"]);
}

#[test]
fn until_variants_follow_seanime_argument_order() {
    let root = page();

    let first = root.find("#a");
    let last = root.find("#d");

    assert_eq!(ids(&first.next_until("#d")), ["b", "c"]);
    assert_eq!(ids(&first.next_filtered_until(".special", "#d")), ["b"]);
    assert_eq!(ids(&first.next_until("nothing")), ["b", "c", "d"]);
    assert_eq!(ids(&last.prev_until("#a")), ["c", "b"]);
    assert_eq!(ids(&last.prev_filtered_until(".special", "#a")), ["b"]);
    assert_eq!(ids(&last.prev_until("li")), Vec::<String>::new());
}

#[test]
fn siblings_exclude_the_node_and_merge_in_first_seen_order() {
    let root = page();

    let beta = root.find("#b");
    let reversed = root.find("li").last().prev_all();

    assert_eq!(ids(&beta.siblings()), ["a", "c", "d"]);
    assert_eq!(ids(&beta.siblings_filtered(".last")), ["d"]);
    assert_eq!(ids(&reversed), ["c", "b", "a"]);
    assert_eq!(ids(&reversed.siblings()), ["a", "b", "d", "c"]);
}

#[test]
fn document_root_has_no_siblings() {
    let root = page();

    assert!(root.next().is_empty());
    assert!(root.prev().is_empty());
    assert!(root.siblings().is_empty());
    assert!(root.next_all().is_empty());
    assert!(root.prev_until("x").is_empty());
}

#[test]
fn traversal_of_text_nodes() {
    let root = page();

    let text = root.find("#b").contents().first();

    assert_eq!(ids(&text.next()), ["b-span"]);
    assert!(text.children().is_empty());
    assert!(text.find("*").is_empty());
    assert_eq!(ids(&text.parent()), ["b"]);
    assert_eq!(ids(&text.closest("li")), ["b"]);
    assert_eq!(ids(&text.siblings()), ["b-span"]);
}

#[test]
fn empty_selections_stay_empty() {
    let root = page();

    let nothing = root.find("table");

    assert!(nothing.is_empty());
    assert_eq!(nothing.len(), 0);
    assert!(nothing.find("td").is_empty());
    assert!(nothing.children().is_empty());
    assert!(nothing.contents().is_empty());
    assert!(nothing.parent().is_empty());
    assert!(nothing.parents().is_empty());
    assert!(nothing.closest("body").is_empty());
    assert!(nothing.next().is_empty());
    assert!(nothing.siblings().is_empty());
}

#[test]
fn iter_yields_single_node_selections_without_history() {
    let root = page();

    let items = root.find("li");
    let pieces: Vec<Selection> = items.iter().collect();

    assert_eq!(pieces.len(), 4);
    assert!(pieces.iter().all(|piece| piece.len() == 1));
    assert!(pieces.iter().all(|piece| piece.end().is_empty()));
    assert_eq!(pieces[2].text(), "Gamma");
}

#[test]
fn iterator_outlives_the_selection_it_came_from() {
    let items = page().find("li");

    let iterator = items.iter();

    drop(items);

    assert_eq!(iterator.count(), 4);
}
