use std::{path::PathBuf, time::Duration};

use slint::{
    ComponentHandle, LogicalPosition, Model, ModelRc, PhysicalSize, platform::WindowEvent,
};

use super::{
    Shots, motion::motion_shots, review_schedule, review_window, seed_lists, stats_sections,
};
use crate::{
    ListEdit, MyListsData, PageKind, ScheduleData, ShellLayout, StatsData, StatsMetric, StatsSource,
};

const SIZES: [(u32, u32); 3] = [(1024, 640), (1440, 900), (1920, 1080)];

fn shots(page: &str) -> Shots {
    let index = std::env::var("AKARU_REVIEW_INDEX")
        .ok()
        .and_then(|index| index.parse::<usize>().ok())
        .unwrap_or(1);
    let (width, height) = SIZES[index];

    let shots = motion_shots(&format!("{page}-{width}"), PhysicalSize::new(width, height)).unwrap();

    if std::env::var_os("AKARU_REVIEW_STILL").is_some() {
        shots.ui.global::<ShellLayout>().set_reduced_motion(true);
    }
    shots
}

fn rest(shots: &Shots) {
    for _ in 0..60 {
        shots.advance(Duration::from_millis(20));
    }
}

fn settled(shots: &Shots, name: &str) {
    rest(shots);
    shots.take(name);
}

fn wheel(shots: &Shots, distance: f32) {
    let position = LogicalPosition::new(
        shots.size.width as f32 * 0.6,
        shots.size.height as f32 * 0.6,
    );

    shots
        .ui
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position,
            delta_x: 0.0,
            delta_y: -distance,
        });
}

#[test]
#[ignore = "renders the schedule into AKARU_REVIEW_SHOTS"]
fn review_schedule_page() {
    let mut shots = shots("schedule");

    let output = shots.output.clone();

    shots.output = output.join("seeded");
    std::fs::create_dir_all(&shots.output).unwrap();
    review_schedule(&shots);
    shots.output = output;

    let data = shots.ui.global::<ScheduleData>();

    data.set_scroll(0.0);
    data.set_grid_start(10);
    settled(&shots, "month.png");

    data.set_grid_start(45);
    shots.strip("next-month", 12);
    data.set_grid_start(10);
    shots.strip("previous-month", 12);

    data.set_day_modal_open(true);
    shots.strip("day-open", 12);
    settled(&shots, "day.png");
    data.set_day_modal_open(false);
    shots.strip("day-close", 5);

    data.set_settings_open(true);
    settled(&shots, "settings.png");
    data.set_settings_open(false);

    let recent = data.get_upcoming().iter().take(3).collect::<Vec<_>>();

    data.set_recent(ModelRc::from(recent.as_slice()));
    data.set_scroll(-760.0);
    settled(&shots, "releases.png");
}

#[test]
#[ignore = "renders the lists into AKARU_REVIEW_SHOTS"]
fn review_lists_page() {
    let shots = shots("lists");
    let data = shots.ui.global::<MyListsData>();

    seed_lists(&shots.ui);
    data.set_active_filters(3);
    data.set_has_entries(true);
    settled(&shots, "grid.png");

    data.set_filters_open(true);
    shots.strip("filters-open", 12);
    settled(&shots, "filters.png");
    data.set_filters_open(false);
    shots.strip("filters-close", 5);

    data.set_edit(ListEdit {
        title: "Agents of the Four Seasons: Dance of Spring".into(),
        progress: "7".into(),
        score: "88".into(),
        repeat: "0".into(),
        started: "2026-03-04".into(),
        ..Default::default()
    });
    data.set_editing(true);
    shots.strip("editor-open", 12);
    settled(&shots, "editor.png");
    data.set_editing(false);
    shots.strip("editor-close", 5);

    let section = data.get_sections().row_data(0).unwrap();
    let entries = section
        .entries
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != 1)
        .map(|(previous, mut entry)| {
            entry.previous_slot = previous as i32;
            entry
        })
        .collect::<Vec<_>>();

    data.set_sections(ModelRc::from(
        [crate::ListSection {
            entries: ModelRc::from(entries.as_slice()),
            ..section
        }]
        .as_slice(),
    ));
    data.set_move_revision(data.get_move_revision() + 1);
    shots.strip("removed", 12);
    settled(&shots, "after-removal.png");

    data.set_sections(ModelRc::default());
    data.set_page_notice(crate::pages::notice::note(
        crate::NoticeKind::NoMatch,
        "No titles match these filters",
        "Clear the filters to see the whole list.",
        "Clear filters",
        crate::NoticeAct::Filters,
    ));
    settled(&shots, "empty.png");
}

#[test]
#[ignore = "renders the stats into AKARU_REVIEW_SHOTS"]
fn review_stats_page() {
    let shots = shots("stats");
    let data = shots.ui.global::<StatsData>();
    let recent = (0..9)
        .map(|index| StatsMetric {
            name: format!("Agents of the Four Seasons: Dance of Spring · Episode {index}").into(),
            count: "Dec 21 20:30".into(),
            detail: "Akaru · Plex".into(),
            ..Default::default()
        })
        .collect::<Vec<_>>();

    data.set_local_ready(false);
    data.set_connected_ready(false);
    data.set_busy(true);
    shots.ui.set_page(PageKind::Stats);
    settled(&shots, "loading.png");

    data.set_sections(ModelRc::from(stats_sections().as_slice()));
    data.set_recent(ModelRc::from(recent.as_slice()));
    data.set_busy(false);
    data.set_local_ready(true);
    data.set_connected_ready(true);
    shots.strip("arrive", 13);
    settled(&shots, "top.png");

    for part in 1..=5 {
        wheel(&shots, shots.size.height as f32 * 0.7);
        settled(&shots, &format!("part-{part}.png"));
    }
}

fn frame(shots: &Shots) -> Vec<slint::Rgb8Pixel> {
    shots.pump.step();
    shots.pump.pixels.borrow().clone()
}

fn stats_window(reduced: bool) -> Shots {
    let (pump, ui, _context) = review_window(1440, 900);

    ui.global::<crate::Motion>().set_live(true);
    ui.global::<ShellLayout>().set_reduced_motion(reduced);

    Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size: PhysicalSize::new(1440, 900),
    }
}

fn arrive(shots: &Shots) {
    let data = shots.ui.global::<StatsData>();
    let sections: [StatsSource; 4] = stats_sections();

    data.set_local_ready(false);
    data.set_connected_ready(false);
    data.set_sections(ModelRc::from(sections.as_slice()));
    shots.ui.set_page(PageKind::Stats);
    rest(shots);
    data.set_local_ready(true);
    data.set_connected_ready(true);
    shots.advance(Duration::from_millis(40));
}

#[test]
fn stats_count_up_once_and_stay_still_on_refresh() {
    let shots = stats_window(false);

    arrive(&shots);

    let first = frame(&shots);

    rest(&shots);

    let settled = frame(&shots);

    assert!(first != settled);

    shots
        .ui
        .global::<StatsData>()
        .set_sections(ModelRc::from(stats_sections().as_slice()));
    shots.advance(Duration::from_millis(40));

    let refreshed = frame(&shots);

    let changed = settled
        .iter()
        .zip(&refreshed)
        .enumerate()
        .filter(|(_, (before, after))| before != after)
        .map(|(index, _)| (index % 1440, index / 1440))
        .collect::<Vec<_>>();

    assert_eq!(changed.first(), None, "{} pixels changed", changed.len());
}

#[test]
fn stats_show_final_numbers_at_once_with_reduced_motion() {
    let shots = stats_window(true);

    arrive(&shots);

    let first = frame(&shots);

    rest(&shots);

    assert!(first == frame(&shots));
}
