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
    if matches!(scene, Scene::Group) {
        let row = &pixels[90 * width as usize..91 * width as usize];
        // The fitted image must read as one full-width surface: there is
        // visible artwork color on both sides, not bare black canvas.
        assert!(
            row[width as usize * 13 / 100].r >= 6,
            "left gutter is black"
        );
        assert!(
            row[width as usize * 98 / 100].r >= 30,
            "right gutter is black"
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

#[test]
#[ignore = "requires AKARU_BACKDROP_QA_ART and AKARU_REVIEW_SHOTS"]
fn smart_backdrop_review_local_artwork_wide() {
    review_local_artwork(PhysicalSize::new(2048, 1152));
}

#[test]
#[ignore = "requires AKARU_BACKDROP_QA_ART and AKARU_REVIEW_SHOTS"]
fn smart_backdrop_review_local_artwork_compact() {
    review_local_artwork(PhysicalSize::new(1024, 640));
}

fn review_local_artwork(size: PhysicalSize) {
    let source = std::env::var_os("AKARU_BACKDROP_QA_ART").unwrap();
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap());
    let title =
        std::env::var("AKARU_BACKDROP_QA_TITLE").unwrap_or_else(|_| "Featured title".into());
    let rgba = image::open(source).unwrap().into_rgba8();
    let image = Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
        rgba.as_raw(),
        rgba.width(),
        rgba.height(),
    ));
    let (pump, ui, _platform) = review_window(size.width, size.height);
    crate::smart_backdrop::bind(&ui);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Home);
    let spotlight = ui.global::<crate::BackdropSpotlightData>();
    spotlight.set_count(1);
    spotlight.set_index(0);
    spotlight.set_item(crate::Slide {
        id: 1,
        title: title.clone().into(),
        synopsis: "Spotlight text should stay readable against the artwork.".into(),
        cover: image.clone(),
        banner: image.clone(),
        has_banner: true,
        ..Default::default()
    });
    let home = ui.global::<HomeData>();
    home.set_banner(image.clone());
    home.set_rails(ModelRc::from(
        &[rail(
            1,
            ui.global::<Ids>().get_home_continue_row(),
            "Continue Watching",
            vec![wide(1, &title, 1, 1, "Example episode", 0.4)],
        )][..],
    ));
    pump.run_for(Duration::from_millis(650));
    assert!(
        pump.pixels
            .borrow()
            .chunks_exact(size.width as usize)
            .skip(65)
            .take(100)
            .any(|row| row[size.width as usize / 2..size.width as usize - 30]
                .iter()
                .any(|p| p.r.max(p.g).max(p.b) > 24)),
        "no backdrop pixels were rendered"
    );
    save(
        &output.join(format!("local-backdrop-{}x{}.png", size.width, size.height)),
        &pump,
        size,
    )
    .unwrap();
}

#[test]
fn smart_backdrop_softens_only_the_ambient_extension() {
    let (pump, ui, _platform) = review_window(1920, 1080);
    crate::smart_backdrop::bind(&ui);
    // Hold the composition fixed so that neither a change to the saliency
    // heuristic nor a full-cover crop can mask a missing ambient layer.
    ui.global::<crate::BackdropFraming>().on_frame(|_, w, h, _, _| {
        if w <= 0.0 || h <= 0.0 {
            return crate::BackdropFrame::default();
        }
        let width = h * 16.0 / (w * 9.0);
        crate::BackdropFrame {
            x: (1.0 - width) / 2.0,
            width,
            height: 1.0,
            ..Default::default()
        }
    });
    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Home);
    // Broad red/blue bands must survive the blur. Thin green stripes should
    // only survive in the foreground, not in a second full-bleed sharp copy.
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(960, 540);
    for (i, p) in buffer.make_mut_slice().iter_mut().enumerate() {
        let green = if i % 16 < 8 { 240 } else { 12 };
        *p = if i / 960 < 205 {
            Rgba8Pixel::new(246, green, 28, 255)
        } else {
            Rgba8Pixel::new(28, green, 246, 255)
        };
    }
    ui.global::<HomeData>()
        .set_banner(Image::from_rgba8(buffer));
    pump.run_for(Duration::from_millis(650));
    let pixels = pump.pixels.borrow();
    let row = |y: usize| &pixels[y * 1920..(y + 1) * 1920];
    // x=1740..1880 is outside the foreground and clear of window controls.
    // Two different hues rule out both black gutters and a flat edge tint.
    for (y, sign) in [(132, 1), (420, -1)] {
        let tint: i32 = row(y)[1740..1880]
            .iter()
            .map(|p| i32::from(p.r) - i32::from(p.b))
            .sum();
        assert!(
            sign * tint > 140 * 12,
            "ambient band at y={y} lost its hue: {}",
            tint / 140
        );
    }
    let variation = |patch: &[slint::Rgb8Pixel]| {
        patch
            .windows(2)
            .map(|p| u32::from(p[0].g.abs_diff(p[1].g)))
            .sum::<u32>()
    };
    let sharp = variation(&row(180)[1250..1390]);
    let soft = variation(&row(180)[1740..1880]);
    assert!(sharp > 900, "foreground stripes blurred: {sharp}");
    assert!(
        soft < sharp / 4,
        "ambient still contains sharp stripes: {soft} vs {sharp}"
    );
}
