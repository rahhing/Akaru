pub trait FrameCapture {
    fn frame_size(&mut self) -> Option<(u32, u32)>;

    fn deliver(&mut self, width: u32, height: u32, fill: &mut dyn FnMut(&mut [u8], usize) -> bool);
}

pub fn fit_frame(video: (u32, u32), bounds: (u32, u32)) -> Option<(u32, u32)> {
    let (width, height) = video;
    let (max_width, max_height) = bounds;

    if width == 0 || height == 0 || max_width < 2 || max_height < 2 {
        return None;
    }

    let scale = (f64::from(max_width) / f64::from(width))
        .min(f64::from(max_height) / f64::from(height))
        .min(1.0);
    // Round to the nearest even pixel, but never round past an odd
    // capture bound (or multiply a rounded u32::MAX / 2 past u32::MAX).
    let even = |value: f64, bound: u32| ((value / 2.0).round() as u32).clamp(1, bound / 2) * 2;

    Some((
        even(f64::from(width) * scale, max_width),
        even(f64::from(height) * scale, max_height),
    ))
}

pub(crate) fn make_opaque(pixels: &mut [u8], width: u32, height: u32, stride: usize) {
    let row = width as usize * 4;

    for line in pixels.chunks_mut(stride).take(height as usize) {
        let visible = row.min(line.len());

        for pixel in line[..visible].as_chunks_mut::<4>().0 {
            pixel[3] = u8::MAX;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fit_frame, make_opaque};

    #[test]
    fn frames_keep_the_aspect_ratio_without_upscaling() {
        assert_eq!(fit_frame((1920, 1080), (960, 540)), Some((960, 540)));
        assert_eq!(fit_frame((1920, 800), (960, 540)), Some((960, 400)));
        assert_eq!(fit_frame((1080, 1920), (960, 540)), Some((304, 540)));
        assert_eq!(fit_frame((640, 360), (960, 540)), Some((640, 360)));
        assert_eq!(fit_frame((721, 405), (960, 540)), Some((722, 406)));
        assert_eq!(fit_frame((0, 1080), (960, 540)), None);
        assert_eq!(fit_frame((1920, 1080), (0, 540)), None);
    }

    #[test]
    fn even_capture_sizes_do_not_exceed_odd_bounds() {
        assert_eq!(fit_frame((1920, 1080), (959, 541)), Some((958, 540)));
        assert_eq!(fit_frame((721, 405), (721, 405)), Some((720, 404)));
        let max = (u32::MAX, u32::MAX);
        assert_eq!(fit_frame(max, max), Some((u32::MAX - 1, u32::MAX - 1)));
    }

    #[test]
    fn opaque_frames_only_touch_the_visible_row() {
        let mut pixels = vec![0u8; 2 * 12];

        make_opaque(&mut pixels, 2, 2, 12);

        assert_eq!(
            pixels,
            [
                0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 0, //
                0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 0,
            ]
        );
    }
}
