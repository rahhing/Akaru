use std::time::Duration;

use slint::{ComponentHandle, ModelRc, Rgb8Pixel, SharedString};

use super::review_window;
use crate::{LibraryData, PageKind, Poster, ShellLayout};

#[test]
fn a_poster_shows_an_icon_only_when_it_has_no_picture_to_wait_for() {
    let (pump, ui, _context) = review_window(1024, 640);

    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Library);

    let picture = |cover_url: &str| -> Vec<Rgb8Pixel> {
        ui.global::<LibraryData>().set_posters(ModelRc::from(
            &[Poster {
                id: 1,
                title: SharedString::from("Untitled"),
                cover_url: cover_url.into(),
                ..Default::default()
            }][..],
        ));
        pump.run_for(Duration::from_millis(400));
        pump.pixels.borrow().clone()
    };

    let waiting = picture("https://example.org/cover.png");
    let bare = picture("");
    let changed = waiting
        .iter()
        .zip(&bare)
        .filter(|(before, after)| before != after)
        .count();

    assert!((40..3_000).contains(&changed), "{changed} pixels");
}
