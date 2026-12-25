use akaru_ui::EdgeGrip;
use slint::ComponentHandle;

use super::java::with_akaru;
use crate::{AppWindow, small_window::Area};

pub fn connect(ui: &AppWindow) {
    let grip = ui.global::<EdgeGrip>();
    let window = ui.as_weak();

    grip.on_hold(move |x, y, width, height| {
        if let Some(ui) = window.upgrade() {
            let scale = ui.window().scale_factor();

            hold(Area {
                left: (x * scale).floor() as i32,
                top: (y * scale).floor() as i32,
                right: ((x + width) * scale).ceil() as i32,
                bottom: ((y + height) * scale).ceil() as i32,
            });
        }
    });
    grip.on_let_go(|| hold(Area::default()));
}

fn hold(place: Area) {
    let told = with_akaru(|env, activity| {
        let sides = [place.left, place.top, place.right, place.bottom];
        let place = env.new_int_array(sides.len())?;

        place.set_region(env, 0, &sides)?;
        activity.hold_the_edge(env, &place)
    });

    if let Err(error) = told {
        eprintln!("akaru-slint: Android may take a swipe from a line at the edge: {error}");
    }
}
