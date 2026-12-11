//! Off-window video frames for picture in picture.
//!
//! mpv allows a single render context per player, so a picture-in-picture
//! window cannot render video on its own. While a capture is installed the
//! presenter stops drawing into the app window and instead renders frames into
//! memory the capture hands it (for example a locked `CVPixelBuffer`).

/// Receives video frames rendered off-window.
///
/// Frames are opaque BGRA (blue, green, red, alpha in increasing address
/// order), top row first.
pub trait FrameCapture {
    /// The size the next frame should be rendered at, or `None` to skip it.
    fn frame_size(&mut self) -> Option<(u32, u32)>;

    /// Hands `fill` writable memory for one `width`×`height` frame along with
    /// its row stride in bytes. `fill` returns whether it rendered the frame;
    /// only then should the capture present it.
    fn deliver(&mut self, width: u32, height: u32, fill: &mut dyn FnMut(&mut [u8], usize) -> bool);
}

/// The largest size that keeps the video's aspect ratio, fits inside
/// `bounds` and never upscales. Dimensions are rounded to even numbers,
/// which video surfaces prefer.
pub fn fit_frame(video: (u32, u32), bounds: (u32, u32)) -> Option<(u32, u32)> {
    let (width, height) = video;
    let (max_width, max_height) = bounds;

    if width == 0 || height == 0 || max_width < 2 || max_height < 2 {
        return None;
    }

    let scale = (f64::from(max_width) / f64::from(width))
        .min(f64::from(max_height) / f64::from(height))
        .min(1.0);
    let even = |value: f64| ((value / 2.0).round() as u32 * 2).max(2);

    Some((
        even(f64::from(width) * scale),
        even(f64::from(height) * scale),
    ))
}

/// Makes every pixel's padding byte fully opaque. Software-rendered frames
/// leave it undefined, while video layers treat it as alpha.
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
