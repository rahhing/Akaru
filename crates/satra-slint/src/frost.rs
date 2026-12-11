use std::time::Duration;

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, Timer};

use crate::{AppWindow, Frost};

const SHRINK: usize = 8;
const BLUR_RADIUS: usize = 3;
const BLUR_PASSES: usize = 3;

pub fn connect(ui: &AppWindow) {
    let weak = ui.as_weak();

    ui.global::<Frost>().on_capture(move || {
        let weak = weak.clone();

        Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                capture(&ui);
            }
        });
    });
}

fn capture(ui: &AppWindow) {
    let frost = ui.global::<Frost>();

    frost.set_capturing(true);

    let snapshot = ui.window().take_snapshot();

    frost.set_capturing(false);

    let Ok(snapshot) = snapshot else {
        return;
    };
    let scale = ui.window().scale_factor();
    let width = snapshot.width() as usize;
    let height = snapshot.height() as usize;

    let Some(frosted) = frosted(snapshot.as_slice(), width, height) else {
        return;
    };

    frost.set_backdrop(Image::from_rgba8(frosted));
    frost.set_width(width as f32 / scale);
    frost.set_height(height as f32 / scale);
    frost.set_generation(frost.get_generation().wrapping_add(1));
}

pub fn frosted_image(image: &Image) -> Option<Image> {
    let pixels = image.to_rgba8()?;

    frosted(
        pixels.as_slice(),
        pixels.width() as usize,
        pixels.height() as usize,
    )
    .map(Image::from_rgba8)
}

fn frosted(
    pixels: &[Rgba8Pixel],
    width: usize,
    height: usize,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let (mut small, small_width, small_height) = shrink(pixels, width, height, SHRINK)?;

    for _ in 0..BLUR_PASSES {
        box_blur(&mut small, small_width, small_height, BLUR_RADIUS);
    }

    let mut buffer = SharedPixelBuffer::new(small_width as u32, small_height as u32);

    buffer.make_mut_slice().copy_from_slice(&small);

    Some(buffer)
}

fn shrink(
    pixels: &[Rgba8Pixel],
    width: usize,
    height: usize,
    factor: usize,
) -> Option<(Vec<Rgba8Pixel>, usize, usize)> {
    let small_width = width / factor;
    let small_height = height / factor;

    if small_width == 0 || small_height == 0 || pixels.len() < width * height {
        return None;
    }

    let block = (factor * factor) as u32;
    let mut small = Vec::with_capacity(small_width * small_height);

    for y in 0..small_height {
        for x in 0..small_width {
            let mut sum = [0u32; 4];

            for dy in 0..factor {
                let start = (y * factor + dy) * width + x * factor;

                for pixel in &pixels[start..start + factor] {
                    add(&mut sum, *pixel);
                }
            }

            small.push(average(sum, block));
        }
    }

    Some((small, small_width, small_height))
}

fn box_blur(pixels: &mut [Rgba8Pixel], width: usize, height: usize, radius: usize) {
    let mut scratch = pixels.to_vec();

    for y in 0..height {
        blur_line(pixels, &mut scratch, y * width, 1, width, radius);
    }

    for x in 0..width {
        blur_line(&scratch, pixels, x, width, height, radius);
    }
}

fn blur_line(
    source: &[Rgba8Pixel],
    target: &mut [Rgba8Pixel],
    start: usize,
    stride: usize,
    length: usize,
    radius: usize,
) {
    let at = |index: usize| source[start + index.min(length - 1) * stride];
    let window = 2 * radius as u32 + 1;
    let mut sum = [0u32; 4];

    for offset in 0..=2 * radius {
        let pixel = at(offset.saturating_sub(radius));

        add(&mut sum, pixel);
    }

    for index in 0..length {
        target[start + index * stride] = average(sum, window);

        let leaving = at(index.saturating_sub(radius));
        let entering = at(index + radius + 1);

        remove(&mut sum, leaving);
        add(&mut sum, entering);
    }
}

fn add(sum: &mut [u32; 4], pixel: Rgba8Pixel) {
    sum[0] += u32::from(pixel.r);
    sum[1] += u32::from(pixel.g);
    sum[2] += u32::from(pixel.b);
    sum[3] += u32::from(pixel.a);
}

fn remove(sum: &mut [u32; 4], pixel: Rgba8Pixel) {
    sum[0] -= u32::from(pixel.r);
    sum[1] -= u32::from(pixel.g);
    sum[2] -= u32::from(pixel.b);
    sum[3] -= u32::from(pixel.a);
}

fn average(sum: [u32; 4], count: u32) -> Rgba8Pixel {
    let channel = |value: u32| u8::try_from(value / count).unwrap_or(u8::MAX);

    Rgba8Pixel {
        r: channel(sum[0]),
        g: channel(sum[1]),
        b: channel(sum[2]),
        a: channel(sum[3]),
    }
}

#[cfg(test)]
mod tests {
    use slint::Rgba8Pixel;

    use super::{box_blur, frosted, shrink};

    fn pixel(value: u8) -> Rgba8Pixel {
        Rgba8Pixel {
            r: value,
            g: value,
            b: value,
            a: 255,
        }
    }

    #[test]
    fn a_flat_window_stays_flat() {
        let pixels = vec![pixel(90); 64 * 40];

        let buffer = frosted(&pixels, 64, 40).unwrap();

        assert_eq!((buffer.width(), buffer.height()), (8, 5));
        assert!(buffer.as_slice().iter().all(|value| *value == pixel(90)));
    }

    #[test]
    fn blurring_softens_an_edge() {
        let mut pixels: Vec<_> = (0..32)
            .map(|index| pixel(if index < 16 { 0 } else { 240 }))
            .collect();

        box_blur(&mut pixels, 32, 1, 3);

        assert!(pixels[15].r > 0 && pixels[16].r < 240);
        assert_eq!(pixels[0].r, 0);
        assert_eq!(pixels[31].r, 240);
    }

    #[test]
    fn a_window_smaller_than_one_cell_is_skipped() {
        assert!(shrink(&[pixel(1); 4], 2, 2, 8).is_none());
    }
}
