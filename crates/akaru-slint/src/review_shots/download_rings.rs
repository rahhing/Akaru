use std::{path::PathBuf, time::Duration};

use slint::{ComponentHandle, Model, ModelRc, PhysicalSize, VecModel};

use super::{Shots, music_art, reading_shots, review_window, still};
use crate::{
    DownloadPhase, DownloadStatus, EpisodeRow, MangaChapterRow, MangaData, NovelsData, PageKind,
    ShellLayout, TitleData, TitleHeader,
};

fn status(index: usize) -> DownloadStatus {
    let (phase, fraction) = match index % 5 {
        0 => (DownloadPhase::Idle, 0.0),
        1 => (DownloadPhase::Queued, 0.0),
        2 => (DownloadPhase::Running, 0.35),
        3 => (DownloadPhase::Failed, 0.12),
        _ => (DownloadPhase::Done, 1.0),
    };

    DownloadStatus {
        phase,
        fraction,
        ..Default::default()
    }
}

#[test]
#[ignore = "Renders offline download controls into AKARU_REVIEW_SHOTS"]
fn review_download_rings() {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap());
    let dimensions = std::env::var("AKARU_REVIEW_SIZE").unwrap_or_else(|_| "1440x900".into());
    let (width, height) = dimensions.split_once('x').unwrap();

    let size = PhysicalSize::new(width.parse().unwrap(), height.parse().unwrap());
    let (pump, ui, _context) = review_window(size.width, size.height);

    let shots = Shots {
        pump,
        ui,
        output,
        size,
    };
    let ui = &shots.ui;
    let narrow = size.width < 1200;
    let novel = ui.global::<NovelsData>();
    let names = [
        "Departure",
        "A Letter at Dawn",
        "The Crossing",
        "Windward",
        "Last Light",
    ];
    let rows = names
        .iter()
        .enumerate()
        .map(|(index, name)| MangaChapterRow {
            name: (*name).into(),
            number: (index + 1).to_string().into(),
            transfer: status(index),
            ..Default::default()
        })
        .collect::<Vec<_>>();

    ui.global::<ShellLayout>().set_reduced_motion(narrow);
    ui.set_rail_current(crate::navigation::Page::Novels.rail_key());
    ui.set_menu_current(crate::navigation::Page::Novels.menu_index());
    ui.set_page(PageKind::Novels);
    novel.set_entry(true);
    novel.set_title("The Midnight Atlas".into());
    novel.set_byline("Lighthouse Editions".into());
    novel.set_genres("Adventure · Fantasy".into());
    novel.set_description(
        "A young cartographer follows an unfinished map to the edge of the sea.".into(),
    );
    novel.set_banner(still(126));
    novel.set_cover(music_art(4, false));
    novel.set_read_label("Continue reading".into());
    novel.set_total(5);
    novel.set_states(ModelRc::new(VecModel::from(vec![
        "Read".into(),
        "In progress".into(),
        "Unread".into(),
        "Unread".into(),
        "Unread".into(),
    ])));
    novel.set_chapters(ModelRc::new(VecModel::from(rows)));
    shots.advance(Duration::from_millis(500));
    if narrow {
        novel.set_scroll(-64.0);
    }
    shots.take(&format!("novel-{dimensions}.png"));

    ui.set_rail_current(crate::navigation::Page::Manga.rail_key());
    ui.set_menu_current(crate::navigation::Page::Manga.menu_index());
    reading_shots::manga_entry(
        &shots,
        "The Star Cartographer",
        reading_shots::reading_art(100),
    );

    let manga = ui.global::<MangaData>();
    let rows = manga.get_chapter_rows();

    manga.set_selected_count(0);
    for (index, mut row) in rows.iter().enumerate() {
        row.transfer = status(index);
        row.selectable = index == 0;
        row.selected = false;
        rows.set_row_data(index, row);
    }
    shots.advance(Duration::from_millis(500));
    manga.set_scroll(if narrow { -380.0 } else { -325.0 });
    shots.take(&format!("manga-{dimensions}.png"));

    ui.set_rail_current(0);
    ui.set_menu_current(0);
    if narrow {
        ui.global::<ShellLayout>()
            .set_edge(crate::NavigationEdge::Top);
    }
    ui.set_page(PageKind::Title);

    let data = ui.global::<TitleData>();
    let episodes = names
        .iter()
        .enumerate()
        .map(|(index, name)| EpisodeRow {
            key: index as i32 + 1,
            number: index as i32 + 1,
            title: (*name).into(),
            label: format!("Episode {}", index + 1).into(),
            playable: true,
            length: "24m".into(),
            thumbnail: still((index * 40 + 60) as u8),
            sources: ModelRc::new(VecModel::from(vec!["Home server".into()])),
            summary: "The crew charts a path across unfamiliar waters.".into(),
            transfer: status(index),
            ..Default::default()
        })
        .collect::<Vec<_>>();

    data.set_header(TitleHeader {
        title: "The Midnight Atlas".into(),
        cover: music_art(4, false),
        banner: still(150),
        kind: "Show".into(),
        playable: true,
        ..Default::default()
    });
    data.set_episodes(ModelRc::new(VecModel::from(episodes)));
    shots.advance(Duration::from_millis(500));
    data.set_scroll(if narrow { -420.0 } else { -220.0 });
    shots.take(&format!("title-{dimensions}.png"));
}
