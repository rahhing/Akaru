use std::num::NonZeroUsize;

use akaru_focus::{
    Boundary, Direction, Flow, Focus, Item, ItemKey, Navigator, Outcome, Rect, Row, RowId, Section,
    SectionId, Target,
};

const RAIL: SectionId = SectionId(1);
const CONTENT: SectionId = SectionId(2);
const TOP_BAR: SectionId = SectionId(3);
const DETAIL: SectionId = SectionId(4);

fn keys(range: std::ops::Range<u64>) -> impl Iterator<Item = Item> {
    range.map(|key| Item::new(ItemKey(key)))
}

fn rail_row(id: u64, range: std::ops::Range<u64>) -> Row {
    Row::new(RowId(id), Flow::Horizontal, keys(range))
}

fn placed_row(id: u64, y: f32, first_x: f32, count: u64) -> Row {
    Row::new(
        RowId(id),
        Flow::Horizontal,
        (0..count).map(|index| {
            let x = first_x + index as f32 * 210.0;

            Item::at(ItemKey(id * 100 + index), Rect::new(x, y, 200.0, 300.0))
        }),
    )
}

fn focus(row: u64, item: u64) -> Focus {
    Focus {
        section: CONTENT,
        row: RowId(row),
        item: ItemKey(item),
    }
}

fn content(rows: impl IntoIterator<Item = Row>) -> Section {
    Section::new(CONTENT)
        .with_rows(rows)
        .on_boundary(Direction::Left, Boundary::Section(RAIL))
        .on_back(RAIL)
}

fn shell() -> Navigator {
    let mut navigator = Navigator::new();

    navigator.set_section(
        Section::new(RAIL)
            .with_row(Row::new(RowId(0), Flow::Vertical, keys(0..6)))
            .on_boundary(Direction::Right, Boundary::Section(CONTENT))
            .on_boundary(Direction::Down, Boundary::Hold),
    );
    navigator.set_section(content([
        rail_row(1, 10..20),
        rail_row(2, 20..30),
        rail_row(3, 30..40),
    ]));
    navigator.focus_on(Target::section(CONTENT));

    navigator
}

#[test]
fn nothing_focused_leaves_navigation_to_the_platform() {
    let mut navigator = Navigator::new();

    navigator.set_section(content([]));

    assert_eq!(navigator.navigate(Direction::Up), Outcome::Unhandled);
    assert_eq!(navigator.focus(), None);
}

#[test]
fn a_section_begins_at_its_first_filled_row_and_only_once() {
    let mut navigator = Navigator::new();

    navigator.set_section(content([]));

    assert!(!navigator.begin(CONTENT));

    navigator.set_section(content([rail_row(1, 0..0), rail_row(2, 20..30)]));

    assert!(navigator.begin(CONTENT));
    assert_eq!(navigator.focus(), Some(focus(2, 20)));

    navigator.navigate(Direction::Right);

    assert!(!navigator.begin(CONTENT));
    assert_eq!(navigator.focus(), Some(focus(2, 21)));
}

#[test]
fn vertical_movement_reaches_the_adjacent_row_and_consumes() {
    let mut navigator = shell();

    assert_eq!(
        navigator.navigate(Direction::Down),
        Outcome::Moved(focus(2, 20))
    );
}

#[test]
fn the_top_boundary_propagates_by_default() {
    let mut navigator = shell();

    assert_eq!(navigator.navigate(Direction::Up), Outcome::Unhandled);
    assert_eq!(navigator.focus(), Some(focus(1, 10)));
}

#[test]
fn an_explicit_top_handoff_consumes_and_enters_its_section() {
    let mut navigator = shell();

    navigator.set_section(Section::new(TOP_BAR).with_row(rail_row(9, 90..93)));
    navigator.set_section(
        content([rail_row(1, 10..20), rail_row(2, 20..30)])
            .on_boundary(Direction::Up, Boundary::Section(TOP_BAR)),
    );

    assert_eq!(
        navigator.navigate(Direction::Up),
        Outcome::Moved(Focus {
            section: TOP_BAR,
            row: RowId(9),
            item: ItemKey(90),
        })
    );
}

#[test]
fn a_held_bottom_boundary_consumes_without_moving() {
    let mut navigator = shell();

    navigator
        .set_section(content([rail_row(1, 10..20)]).on_boundary(Direction::Down, Boundary::Hold));

    assert_eq!(navigator.navigate(Direction::Down), Outcome::Held);
    assert_eq!(navigator.focus(), Some(focus(1, 10)));
}

#[test]
fn each_row_restores_its_own_item_instead_of_the_current_column() {
    let mut navigator = shell();

    navigator.navigate(Direction::Right);
    navigator.navigate(Direction::Right);
    navigator.navigate(Direction::Down);

    for _ in 0..5 {
        navigator.navigate(Direction::Right);
    }

    assert_eq!(navigator.focus(), Some(focus(2, 27)));
    assert_eq!(
        navigator.navigate(Direction::Up),
        Outcome::Moved(focus(1, 12))
    );
    assert_eq!(
        navigator.navigate(Direction::Down),
        Outcome::Moved(focus(2, 27))
    );
}

#[test]
fn a_row_can_be_told_where_to_enter_without_moving_there() {
    let mut navigator = shell();

    assert!(navigator.remember(Target::item(CONTENT, RowId(2), ItemKey(27))));
    assert!(!navigator.remember(Target::item(CONTENT, RowId(9), ItemKey(27))));
    assert!(!navigator.remember(Target::section(CONTENT)));
    assert_eq!(navigator.focus(), Some(focus(1, 10)));

    navigator.navigate(Direction::Down);

    assert_eq!(navigator.focus(), Some(focus(2, 27)));
}

#[test]
fn an_unvisited_row_is_entered_at_the_visually_nearest_item() {
    let mut navigator = Navigator::new();

    navigator.set_section(content([
        placed_row(1, 0.0, 0.0, 8),
        placed_row(2, 320.0, -630.0, 8),
    ]));
    navigator.focus_on(Target::item(CONTENT, RowId(1), ItemKey(102)));

    assert_eq!(
        navigator.navigate(Direction::Down),
        Outcome::Moved(focus(2, 205))
    );
}

#[test]
fn empty_rows_are_skipped() {
    let mut navigator = shell();

    navigator.set_section(content([
        rail_row(1, 10..20),
        rail_row(2, 0..0),
        rail_row(3, 30..40),
    ]));

    assert_eq!(
        navigator.navigate(Direction::Down),
        Outcome::Moved(focus(3, 30))
    );
}

#[test]
fn leaving_content_enters_the_rail_and_returning_restores_the_content_focus() {
    let mut navigator = shell();

    navigator.focus_on(Target::section(RAIL));
    navigator.navigate(Direction::Down);
    navigator.navigate(Direction::Down);
    navigator.navigate(Direction::Right);
    navigator.navigate(Direction::Down);
    navigator.navigate(Direction::Right);

    assert_eq!(navigator.focus(), Some(focus(2, 21)));

    navigator.navigate(Direction::Left);

    assert_eq!(
        navigator.navigate(Direction::Left),
        Outcome::Moved(Focus {
            section: RAIL,
            row: RowId(0),
            item: ItemKey(2),
        })
    );
    assert_eq!(
        navigator.navigate(Direction::Right),
        Outcome::Moved(focus(2, 20))
    );
}

#[test]
fn back_walks_from_the_content_to_the_rail_and_then_to_the_app() {
    let mut navigator = shell();

    assert!(matches!(navigator.back(), Outcome::Moved(focus) if focus.section == RAIL));
    assert_eq!(navigator.back(), Outcome::Unhandled);
}

#[test]
fn a_vanished_trailing_item_clamps_focus_to_the_new_last_item() {
    let mut navigator = shell();

    for _ in 0..9 {
        navigator.navigate(Direction::Right);
    }

    let changed = navigator.set_section(content([
        rail_row(1, 10..18),
        rail_row(2, 20..30),
        rail_row(3, 30..40),
    ]));

    assert!(changed);
    assert_eq!(navigator.focus(), Some(focus(1, 17)));
}

#[test]
fn a_removed_row_hands_focus_to_the_row_that_takes_its_place() {
    let mut navigator = shell();

    navigator.navigate(Direction::Down);
    navigator.set_section(content([rail_row(1, 10..20), rail_row(3, 30..40)]));

    assert_eq!(navigator.focus(), Some(focus(3, 30)));
}

#[test]
fn a_preferred_row_is_selected_once_it_arrives() {
    let mut navigator = Navigator::new();

    navigator.set_section(content([rail_row(1, 10..20)]));
    navigator.prefer(Target::row(CONTENT, RowId(3)));

    assert_eq!(navigator.focus(), None);

    navigator.set_section(content([rail_row(1, 10..20), rail_row(2, 20..30)]));

    assert_eq!(navigator.focus(), None);

    navigator.set_section(content([
        rail_row(1, 10..20),
        rail_row(2, 20..30),
        rail_row(3, 30..40),
    ]));

    assert_eq!(navigator.focus(), Some(focus(3, 30)));
}

#[test]
fn user_navigation_wins_over_a_late_preference() {
    let mut navigator = Navigator::new();

    navigator.set_section(content([rail_row(1, 10..20)]));
    navigator.prefer(Target::row(CONTENT, RowId(1)));
    navigator.navigate(Direction::Right);
    navigator.prefer(Target::row(CONTENT, RowId(3)));
    navigator.set_section(content([rail_row(1, 10..20), rail_row(3, 30..40)]));

    assert_eq!(navigator.focus(), Some(focus(1, 11)));
}

#[test]
fn a_preferred_item_is_selected_when_its_row_fills_in() {
    let mut navigator = Navigator::new();

    navigator.set_section(content([rail_row(1, 0..0)]));
    navigator.prefer(Target::item(CONTENT, RowId(1), ItemKey(15)));

    assert_eq!(navigator.focus(), None);

    navigator.set_section(content([rail_row(1, 10..13)]));

    assert_eq!(navigator.focus(), Some(focus(1, 10)));

    navigator.set_section(content([rail_row(1, 10..20)]));

    assert_eq!(navigator.focus(), Some(focus(1, 15)));
}

#[test]
fn rows_sharing_an_id_remember_focus_per_section() {
    let mut navigator = shell();

    navigator.set_section(Section::new(DETAIL).with_row(rail_row(1, 10..20)));
    navigator.navigate(Direction::Right);
    navigator.navigate(Direction::Right);
    navigator.focus_on(Target::row(DETAIL, RowId(1)));

    assert_eq!(navigator.remembered(CONTENT, RowId(1)), Some(ItemKey(12)));
    assert_eq!(navigator.focus().map(|focus| focus.item), Some(ItemKey(10)));
}

#[test]
fn a_grid_keeps_its_column_and_hands_over_to_rows_around_it() {
    let mut navigator = Navigator::new();
    let grid = Row::new(
        RowId(2),
        Flow::Grid {
            columns: NonZeroUsize::new(4).unwrap(),
        },
        keys(100..110),
    );

    navigator.set_section(content([rail_row(1, 10..20), grid, rail_row(3, 30..40)]));
    navigator.focus_on(Target::item(CONTENT, RowId(1), ItemKey(12)));

    assert_eq!(
        navigator.navigate(Direction::Down),
        Outcome::Moved(focus(2, 102))
    );
    assert_eq!(
        navigator.navigate(Direction::Down),
        Outcome::Moved(focus(2, 106))
    );
    assert_eq!(
        navigator.navigate(Direction::Down),
        Outcome::Moved(focus(2, 109))
    );
    assert_eq!(
        navigator.navigate(Direction::Down),
        Outcome::Moved(focus(3, 31))
    );
    assert_eq!(
        navigator.navigate(Direction::Up),
        Outcome::Moved(focus(2, 109))
    );
}

#[test]
fn reported_rects_drive_the_geometric_fallback() {
    let mut navigator = Navigator::new();

    navigator.set_section(content([rail_row(1, 10..20), rail_row(2, 20..30)]));
    navigator.set_rects(
        CONTENT,
        RowId(1),
        (10..20).map(|key| {
            let x = (key - 10) as f32 * 100.0;

            (ItemKey(key), Rect::new(x, 0.0, 90.0, 100.0))
        }),
    );
    navigator.set_rects(
        CONTENT,
        RowId(2),
        (20..30).map(|key| {
            let x = (key as f32 - 24.0) * 100.0;

            (ItemKey(key), Rect::new(x, 120.0, 90.0, 100.0))
        }),
    );
    navigator.focus_on(Target::item(CONTENT, RowId(1), ItemKey(11)));

    assert_eq!(
        navigator.navigate(Direction::Down),
        Outcome::Moved(focus(2, 25))
    );
}

fn lanes(id: u64, count: u64) -> Row {
    Row::new(
        RowId(id),
        Flow::Lanes {
            lanes: NonZeroUsize::new(2).unwrap(),
        },
        keys(0..count),
    )
}

fn walk(navigator: &mut Navigator, steps: &[(Direction, u64, u64)]) {
    for (step, (direction, row, item)) in steps.iter().enumerate() {
        assert_eq!(
            navigator.navigate(*direction),
            Outcome::Moved(focus(*row, *item)),
            "step {step}, {direction:?}"
        );
    }
}

#[test]
fn a_shelf_in_two_lines_moves_as_it_looks() {
    use Direction::{Down, Left, Right, Up};

    let mut navigator = Navigator::new();

    navigator.set_section(content([rail_row(1, 0..9), lanes(2, 5), rail_row(3, 0..9)]));
    navigator.focus_on(Target::item(CONTENT, RowId(1), ItemKey(1)));

    walk(
        &mut navigator,
        &[
            (Down, 2, 2),
            (Down, 2, 3),
            (Right, 2, 4),
            (Left, 2, 2),
            (Left, 2, 0),
            (Down, 2, 1),
            (Down, 3, 0),
            (Up, 2, 1),
            (Up, 2, 0),
            (Up, 1, 1),
        ],
    );
}

#[test]
fn a_shelf_in_two_lines_is_entered_from_below_on_its_lower_line() {
    let mut navigator = Navigator::new();

    navigator.set_section(content([lanes(2, 6), rail_row(3, 0..9)]));
    navigator.focus_on(Target::item(CONTENT, RowId(3), ItemKey(1)));

    walk(&mut navigator, &[(Direction::Up, 2, 3)]);
}

#[test]
fn rows_beside_each_other_share_one_place_from_above_and_below() {
    use Direction::{Down, Left, Right, Up};

    let mut navigator = Navigator::new();

    navigator.set_section(content([
        rail_row(1, 0..2),
        rail_row(2, 0..3),
        rail_row(3, 0..4).beside_previous(),
        rail_row(4, 0..7),
    ]));
    navigator.focus_on(Target::item(CONTENT, RowId(4), ItemKey(0)));

    walk(
        &mut navigator,
        &[
            (Up, 2, 0),
            (Right, 2, 1),
            (Right, 2, 2),
            (Right, 3, 0),
            (Down, 4, 0),
            (Up, 3, 0),
            (Left, 2, 2),
            (Up, 1, 1),
            (Down, 2, 2),
        ],
    );
}

#[test]
fn an_empty_row_leaves_its_neighbour_reachable() {
    let mut navigator = Navigator::new();

    navigator.set_section(content([
        rail_row(1, 0..2),
        rail_row(2, 0..0),
        rail_row(3, 0..4).beside_previous(),
        rail_row(4, 0..7),
    ]));
    navigator.focus_on(Target::item(CONTENT, RowId(1), ItemKey(0)));

    walk(
        &mut navigator,
        &[(Direction::Down, 3, 0), (Direction::Down, 4, 0)],
    );
}

#[test]
fn leaving_crosses_the_boundary_past_the_rows_in_between() {
    let mut navigator = shell();

    navigator.focus_on(Target::row(CONTENT, RowId(1)));

    assert_eq!(navigator.leave(Direction::Down), Outcome::Unhandled);
    assert_eq!(navigator.focus().map(|focus| focus.row), Some(RowId(1)));
    assert!(matches!(
        navigator.leave(Direction::Left),
        Outcome::Moved(Focus { section: RAIL, .. })
    ));
}
