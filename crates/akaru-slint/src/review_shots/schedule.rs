use std::path::PathBuf;

use akaru_app::settings::{MotionPreference, ProfileSettings};
use slint::{ComponentHandle, ModelRc, PhysicalSize, SharedString};

use super::{Shots, browse::picture, review_window, still};
use crate::{
    AppWindow, CalendarCellEntry, CalendarDayCell, PageKind, ReminderData, ScheduleData,
    appearance, navigation::RAIL_SCHEDULE, styles,
};

pub(super) fn fill(ui: &AppWindow, part: i32) {
    let data = ui.global::<ScheduleData>();
    let sparse = part == 1;
    let popular = part == 2;
    let titles = [
        "The Apothecary Diaries",
        "Bleach",
        "Go for It, Nakamura",
        "Spirit Chronicle",
        "Skip and Loafer",
        "Attack on Titan",
        "Hunter × Hunter",
        "City Pop",
        "Frieren",
        "Black Clover",
        "Solo Leveling",
        "Garden of Words",
        "Steel Ball Run",
        "Night Train",
    ];
    let times = [
        "15:45", "16:00", "17:30", "18:00", "18:55", "19:00", "20:30", "21:00",
    ];
    let mut agenda = Vec::new();
    let mut days = Vec::new();
    let mut aired = Vec::new();
    let weekdays = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];

    for day in 0..35 {
        let n = match day {
            0 => 30,
            32.. => day - 31,
            _ => day,
        };
        let count = if sparse {
            match day {
                4 | 18 | 25 | 32 => 1,
                11 => 2,
                _ => 0,
            }
        } else {
            match day {
                23 => 3,
                24 => 2,
                25 => 23,
                _ => 1,
            }
        };

        days.push(CalendarDayCell {
            day_number: n.to_string().into(),
            date_label: format!("{}, Dec {n}", weekdays[day as usize % 7]).into(),
            in_month: (1..=31).contains(&day),
            is_today: day == 23,
            brief: weekdays[day as usize % 7][..3].into(),
            weekday: weekdays[day as usize % 7].into(),
            relative: match day {
                23 => "Today".into(),
                24 => "Tomorrow".into(),
                _ => format!("In {} days", day - 23).into(),
            },
            entry_count: count,
        });
        if !(23..=32).contains(&day) {
            continue;
        }
        for i in 0..count.min(8) {
            let id = agenda.len();
            let title = if sparse {
                "Firefly Wedding"
            } else if popular {
                [
                    "Glass Harbor",
                    "The Last Gate",
                    "The Crossing",
                    "A Northern Sky",
                    "Night Train",
                ][id % 5]
            } else {
                titles[id % titles.len()]
            };
            let clock = if popular && id == 0 {
                ""
            } else if sparse {
                "17:00"
            } else {
                times[id % 8]
            };
            let image = if sparse {
                "fw".to_string()
            } else {
                format!("p{}", id % 14)
            };

            agenda.push(CalendarCellEntry {
                id: id as i32,
                day,
                title: title.into(),
                first: i == 0,
                last: i == count - 1,
                episode_label: if popular {
                    if id == 0 {
                        "Movie".into()
                    } else {
                        "Season 1 · Episodes 1 to 8".into()
                    }
                } else {
                    format!("Episode {}", 10 + id).into()
                },
                time_label: clock.into(),
                time_digits: ModelRc::from(
                    clock
                        .chars()
                        .map(|c| SharedString::from(c.to_string()))
                        .collect::<Vec<_>>()
                        .as_slice(),
                ),
                tag: if popular {
                    ""
                } else if sparse || id == 3 {
                    "Dub"
                } else {
                    "Sub"
                }
                .into(),
                marks: if popular {
                    ["IMDb 8.4", "IMDb 7.9 · Premiere", "IMDb 6.8"][id % 3]
                } else if id == 4 {
                    "Following"
                } else if id == 5 {
                    "Finale"
                } else {
                    ""
                }
                .into(),
                artwork: picture(&image, || still((id * 17) as u8)),
                ..Default::default()
            });
        }
        if count > 8 {
            agenda.push(CalendarCellEntry {
                day,
                show_all: count,
                ..Default::default()
            });
        }
    }

    let mut next = agenda[if sparse || popular { 0 } else { 4 }].clone();

    next.artwork = picture(if sparse { "fw" } else { "h1" }, || still(132));
    next.detail = if sparse {
        "Episode 10 · Friday, 17:00"
    } else if popular {
        "Movie · Today"
    } else {
        "Episode 14 · Today, 18:55"
    }
    .into();

    for (i, day) in [18, 11, 11, 4].into_iter().enumerate() {
        let mut entry = next.clone();

        entry.day = day;
        entry.watched = i > 0;
        entry.detail = format!(
            "Episode {} · Fri {day}{}",
            9 - i,
            if i > 0 { " · Watched" } else { "" }
        )
        .into();
        aired.push(entry);
    }

    ui.set_page(PageKind::Schedule);
    ui.set_rail_current(RAIL_SCHEDULE);
    data.set_month_label("December 2026".into());
    data.set_part(part);
    data.set_status_line(
        if sparse {
            "201 shows you follow · 5 episodes this month"
        } else if popular {
            "26 releases this month"
        } else {
            "86 episodes this month"
        }
        .into(),
    );
    data.set_countdown(
        if sparse {
            "Next · in 2 days, 7 hours"
        } else if popular {
            "Next release"
        } else {
            "Next · in 42 minutes"
        }
        .into(),
    );
    data.set_quiet(
        if sparse {
            "Nothing airs today or tomorrow."
        } else {
            ""
        }
        .into(),
    );
    data.set_days(ModelRc::from(days.as_slice()));
    data.set_week_count(5);
    data.set_week(3);
    data.set_next(next);
    data.set_agenda(ModelRc::from(agenda.as_slice()));
    data.set_aired(ModelRc::from(aired.as_slice()));
    data.set_scroll(0.0);
}

#[test]
#[ignore = "renders schedule styles into AKARU_REVIEW_SHOTS"]
fn review_agenda_styles() {
    let size = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "2000x1125".into());
    let (w, h) = size.split_once('x').unwrap();

    let size = PhysicalSize::new(w.parse().unwrap(), h.parse().unwrap());
    let (pump, ui, _context) = review_window(size.width, size.height);
    let output =
        PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap()).join(size.width.to_string());

    std::fs::create_dir_all(&output).unwrap();

    let shots = Shots {
        pump,
        ui,
        output,
        size,
    };
    let only = std::env::var("AKARU_REVIEW_STYLE").unwrap_or_default();

    styles::offer(&shots.ui);
    for (name, part, is_offered) in [
        ("all", 0, false),
        ("following", 1, false),
        ("popular", 2, false),
        ("reminders", 0, true),
    ] {
        fill(&shots.ui, part);
        shots.ui.global::<ReminderData>().set_offered(is_offered);
        for style in styles::STYLES
            .iter()
            .filter(|style| only.is_empty() || only == style.key)
        {
            let mut settings = ProfileSettings::default();

            settings.appearance.style = style.key.into();
            settings.interface.accessibility.motion = MotionPreference::Reduce;
            appearance::apply(&shots.ui, &settings, &[]);
            shots.take(&format!("{}-{name}.png", style.key));
        }
    }
}

#[test]
fn schedule_selected_day_reveals_its_rows_without_moving_the_feature() {
    let (pump, ui, _context) = review_window(1440, 900);
    let data = ui.global::<ScheduleData>();

    fill(&ui, 0);

    let weak = ui.as_weak();

    data.on_open_day(move |day| {
        let ui = weak.unwrap();
        let data = ui.global::<ScheduleData>();

        data.set_selected_day(day);
        data.set_jump(data.get_jump() + 1);
    });

    let rest = || pump.run_for(std::time::Duration::from_millis(650));
    let feature = || super::find::starting_with(&ui, "Skip and Loafer, Episode 14 · Today");

    rest();

    let before = feature();

    super::find::click_labelled(&pump, &ui, "Friday, Dec 25, 23 releases");
    rest();

    assert_eq!(data.get_selected_day(), 25);
    assert!(data.get_scroll() < -500.0, "{}", data.get_scroll());
    assert_eq!(before, feature());

    let row = super::find::starting_with(&ui, "Attack on Titan, Episode");

    assert!((180.0..260.0).contains(&row.origin.y), "{row:?}");
}
