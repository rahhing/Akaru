use super::*;
use crate::{HomeData, HomeRail, PageBackdrop, SettingsData};
use slint::platform::{PointerEventButton, WindowEvent};

#[test]
fn spoiler_protection_survives_hover_and_episode_reuse() {
    let (pump, ui, _context) = review_window(1024, 640);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Home);
    let settings = ui.global::<SettingsData>();
    let home = ui.global::<HomeData>();
    home.set_managed_layout(true);
    home.set_backdrop_enabled(false);
    let rows = Rc::new(VecModel::default());
    home.set_rails(ModelRc::new(VecModel::from(vec![HomeRail {
        row: 1,
        kind: 1,
        title: "Continue watching".into(),
        episodes: ModelRc::from(rows.clone()),
        ..Default::default()
    }])));
    let card = |id, unseen, name: &str| Episode {
        unseen,
        backdrop_url: "private-still".into(),
        ..wide(id, "Glass Harbor", 1, 4, name, 0.45)
    };
    rows.set_vec(vec![
        card(1, true, "Spoiler"),
        card(2, false, "Already watched"),
    ]);
    let frame = |name| {
        pump.run_for(Duration::from_millis(340));
        if let Some(dir) = std::env::var_os("AKARU_REVIEW_SHOTS") {
            save(
                &PathBuf::from(dir).join(format!("spoiler-{name}.png")),
                &pump,
                PhysicalSize::new(1024, 640),
            )
            .unwrap();
        }
        pump.pixels.borrow().clone()
    };
    let reference = frame("off");
    settings.set_hide_spoiler_titles(true);
    settings.set_hide_spoiler_thumbnails(true);
    settings.set_hide_spoiler_descriptions(true);
    let masked = frame("on");
    let spot = reference
        .iter()
        .zip(&masked)
        .enumerate()
        .find(|(i, (a, b))| i % 1024 > 150 && i % 1024 < 280 && a != b)
        .map(|(i, _)| i)
        .expect("image must differ");
    let position = LogicalPosition::new((spot % 1024) as f32 + 10., (spot / 1024) as f32 + 25.);
    let clicked = Rc::new(std::cell::Cell::new(0));
    let clicks = clicked.clone();
    home.on_open_episode(move |id| clicks.set(id));
    ui.global::<PageBackdrop>()
        .on_hover(|url| assert_ne!(url.as_str(), "private-still"));
    let button = PointerEventButton::Left;
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    let hover = frame("hover");
    rows.set_row_data(0, card(3, true, "A completely different ending"));
    let replaced = frame("replaced");
    assert!(
        hover == replaced,
        "new private art or text leaked during reuse"
    );
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    pump.step();
    assert_eq!(clicked.get(), 3);
    settings.set_hide_spoiler_titles(false);
    settings.set_hide_spoiler_thumbnails(false);
    settings.set_hide_spoiler_descriptions(false);
    assert!(frame("disabled") != replaced);
}
