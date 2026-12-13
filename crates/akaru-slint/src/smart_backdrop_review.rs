//! Exercise the real frame callback and software renderer without network artwork.
//! Set AKARU_REVIEW_SHOTS to keep the corresponding Home captures.
use super::{rail, review_window, save, wide};
use crate::{HomeData, Ids, PageKind, ShellLayout};
use slint::{ComponentHandle, Image, ModelRc, PhysicalSize, Rgba8Pixel, SharedPixelBuffer};
use std::{path::PathBuf, time::Duration};

#[derive(Clone, Copy, Debug)]
enum Scene {
    Group,
    Portrait,
    Lettering,
}

fn fixture(scene: Scene) -> Image {
    // All coordinates are in source pixels; color channels identify each subject
    // even after Slint has applied the text shade and bottom gradient.
    let (width, height) = match scene {
        Scene::Group => (960, 540),
        Scene::Portrait => (720, 480),
        Scene::Lettering => (1080, 480),
    };
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    let gray = |v| Rgba8Pixel::new(v, v, v, 255);
    let ink = [
        Rgba8Pixel::new(255, 45, 45, 255),
        Rgba8Pixel::new(45, 255, 45, 255),
        Rgba8Pixel::new(45, 45, 255, 255),
    ];
    for (i, p) in buffer.make_mut_slice().iter_mut().enumerate() {
        let x = (i % width as usize) as i32;
        let y = (i / width as usize) as i32;
        *p = gray(104);
        if matches!(scene, Scene::Lettering) {
            // Three large H glyphs near the lower-right of a panoramic image.
            if (612..900).contains(&x) && (282..354).contains(&y) {
                let col = (x - 612) % 96;
                if col < 14 || (58..72).contains(&col) || (col < 72 && (311..325).contains(&y)) {
                    *p = ink[1];
                }
            }
            continue;
        }
        let faces: &[(i32, i32, i32, usize)] = match scene {
            Scene::Group => &[(235, 157, 49, 0), (505, 290, 61, 1), (782, 148, 49, 2)],
            Scene::Portrait => &[(446, 244, 77, 1)],
            Scene::Lettering => unreachable!(),
        };
        for &(cx, cy, radius, channel) in faces {
            let dx = (x - cx) * 100 / radius;
            let dy = (y - cy) * 100 / radius;
            if dx * dx + dy * dy < 10000 {
                *p = if (dx.abs() - 34).abs() < 12 && (dy + 20).abs() < 12
                    || dx.abs() < 36 && (dy - 38).abs() < 7
                {
                    gray(14)
                } else if dy < -56 {
                    gray(240)
                } else {
                    ink[channel]
                };
            }
        }
    }
    Image::from_rgba8(buffer)
}

fn check(scene: Scene, width: u32, height: u32) {
    let (pump, ui, _platform) = review_window(width, height);
    crate::smart_backdrop::bind(&ui);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Home);
    let home = ui.global::<HomeData>();
    home.set_banner(fixture(scene));
    let resume = rail(
        1,
        ui.global::<Ids>().get_home_continue_row(),
        "Continue Watching",
        vec![wide(1, "Example", 1, 1, "Part One", 0.4)],
    );
    home.set_rails(ModelRc::from(&[resume][..]));
    pump.run_for(Duration::from_millis(650));
    if let Some(dir) = std::env::var_os("AKARU_REVIEW_SHOTS") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        save(
            &dir.join(format!("backdrop-{scene:?}-{width}x{height}.png")),
            &pump,
            PhysicalSize::new(width, height),
        )
        .unwrap();
    }
    let pixels = pump.pixels.borrow();
    // Count only above the Home header, a stricter cutoff than the first shelf.
    let end = (height * 43 / 100).clamp(320, 465) as usize;
    let mut visible = [0usize; 3];
    for line in pixels.chunks_exact(width as usize).take(end).skip(72) {
        for p in &line[100..] {
            for (index, (v, a, b)) in [(p.r, p.g, p.b), (p.g, p.b, p.r), (p.b, p.r, p.g)]
                .into_iter()
                .enumerate()
            {
                if v > a.max(b).saturating_add(21) {
                    visible[index] += 1;
                }
            }
        }
    }
    let expected: &[usize] = match scene {
        Scene::Group => &[0, 1, 2],
        _ => &[1],
    };
    for &index in expected {
        assert!(
            visible[index] > 600,
            "{scene:?}: subject {index} lost above shelves: {visible:?}"
        );
    }
    // A flat gray source ends in a feather, not an abrupt vertical seam.
    // Sample a blank scanline above the lettering, clear of navigation.
    if matches!(scene, Scene::Lettering) {
        let line = &pixels[100 * width as usize..101 * width as usize];
        let jump = line[120..]
            .windows(2)
            .map(|p| p[0].r.abs_diff(p[1].r))
            .max()
            .unwrap();
        assert!(
            jump < 18,
            "unexpected hard edge in the fitted background: {jump}"
        );
    }
}

#[test]
fn smart_backdrop_group_above_home_shelves() {
    check(Scene::Group, 2048, 1152);
}

#[test]
fn smart_backdrop_solo_portrait_in_compact_window() {
    check(Scene::Portrait, 1024, 640);
}

#[test]
fn smart_backdrop_title_in_ultrawide_window() {
    check(Scene::Lettering, 1920, 760);
}
