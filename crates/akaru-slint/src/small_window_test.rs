use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::channel,
    time::Duration,
};

use akaru_app::Device;
use slint::{
    ComponentHandle, PhysicalSize, Rgb8Pixel,
    platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    private_unstable_api::re_exports::SlintContext,
};

use crate::{
    AppWindow, Form, Motion, VideoData, form,
    screenshot::{CapturePlatform, Pump},
    small_window::{Audience, Interface, News},
};

pub(super) fn software_window() -> (Pump, AppWindow) {
    let (sender, events) = channel();
    let (width, height) = (400, 240);
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let clock = Rc::new(Cell::new(Duration::ZERO));

    let _context = SlintContext::new(Box::new(CapturePlatform {
        window: window.clone(),
        clock: clock.clone(),
        events: sender,
    }));
    let pump = Pump {
        clock,
        events,
        window: window.clone(),
        pixels: RefCell::new(vec![Rgb8Pixel::default(); width * height]),
        width,
    };
    let ui = AppWindow::new().unwrap();

    window.set_size(PhysicalSize::new(width as u32, height as u32));
    ui.show().unwrap();

    (pump, ui)
}

#[test]
fn a_film_in_a_small_window_goes_on_while_akaru_is_out_of_sight() {
    let (_pump, ui) = software_window();

    let device = Device::handheld();
    let audience = Audience::default();
    let pauses = Rc::new(Cell::new(0));
    let heard = Rc::new(RefCell::new(Vec::new()));

    let form = ui.global::<Form>();
    let motion = ui.global::<Motion>();
    let video = ui.global::<VideoData>();

    form.set_touch(true);
    form.on_shown({
        let device = device.clone();

        move |shown| device.show(shown)
    });
    video.on_pause({
        let pauses = pauses.clone();

        move || pauses.set(pauses.get() + 1)
    });
    audience.seat(&ui, &device);
    audience.listen(Some(Rc::new({
        let heard = heard.clone();

        move |news| heard.borrow_mut().push(news)
    })));

    audience.tell(News::Opened, Interface::GivesWay);

    assert!(video.get_small_window() && !motion.get_seen());
    assert!(device.condition().is_watched() && !device.condition().away);

    let back = News::Returned { in_one_move: false };

    audience.tell(back, Interface::GivesWay);

    assert!(!video.get_small_window() && motion.get_seen());
    assert!(device.condition().is_watched());

    audience.tell(News::Opened, Interface::StaysBehind);

    assert!(video.get_small_window() && motion.get_seen());

    form::show_seen(&ui, false);

    assert_eq!(pauses.get(), 0);

    audience.tell(News::Closed, Interface::StaysBehind);

    assert!(!video.get_small_window() && !motion.get_seen());
    assert!(!device.condition().is_watched());

    form::show_seen(&ui, true);
    form::show_seen(&ui, false);

    assert_eq!(pauses.get(), 1);
    assert_eq!(
        *heard.borrow(),
        [News::Opened, back, News::Opened, News::Closed]
    );
}

#[test]
fn the_page_behind_hears_where_the_film_is() {
    let (_pump, ui) = software_window();

    let audience = Audience::default();
    let video = ui.global::<VideoData>();

    audience.say_where_the_film_is(true);

    assert!(!video.get_pip_active());

    audience.seat(&ui, &Device::handheld());
    audience.say_where_the_film_is(true);

    assert!(video.get_pip_active());

    audience.say_where_the_film_is(false);

    assert!(!video.get_pip_active());
}
