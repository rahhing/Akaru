use akaru_player::VideoFit;

const SAME_LENGTH: f64 = 0.5;
const SAME_SHAPE: f64 = 1.01;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fitting {
    pub(crate) scale: f64,
    pub(crate) fit: VideoFit,
    pub(crate) whole: bool,
}

impl Fitting {
    pub(crate) fn new(
        canvas: [f64; 2],
        aspect: Option<f64>,
        frame: [f64; 2],
        wanted: VideoFit,
    ) -> Self {
        let [width, height] = canvas;

        if (frame[0] - width).abs() < SAME_LENGTH && (frame[1] - height).abs() < SAME_LENGTH {
            return Self {
                scale: 1.0,
                fit: wanted,
                whole: true,
            };
        }

        let aspect = aspect.unwrap_or(width / height);
        let across = frame[0] / width.min(height * aspect);
        let down = frame[1] / height.min(width / aspect);
        let (inside, around) = (across.min(down), across.max(down));
        let fills = wanted == VideoFit::Fill || around < inside * SAME_SHAPE;

        Self {
            scale: if fills { around } else { inside },
            fit: VideoFit::Fit,
            whole: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use akaru_player::VideoFit;

    use super::Fitting;

    const PHONE: [f64; 2] = [874.0, 402.0];
    const TABLET: [f64; 2] = [1210.0, 834.0];
    const WIDE: f64 = 16.0 / 9.0;
    const CINEMA: f64 = 2.39;

    fn width(canvas: [f64; 2], aspect: f64, fitting: Fitting) -> f64 {
        canvas[0].min(canvas[1] * aspect) * fitting.scale
    }

    #[test]
    fn a_picture_over_the_whole_screen_is_left_to_the_player() {
        for fit in VideoFit::ALL {
            let fitting = Fitting::new(PHONE, Some(WIDE), PHONE, fit);

            assert_eq!(
                fitting,
                Fitting {
                    scale: 1.0,
                    fit,
                    whole: true
                }
            );
        }
    }

    #[test]
    fn an_upright_screen_shows_the_whole_picture_at_its_full_width() {
        let phone = Fitting::new(PHONE, Some(WIDE), [402.0, 226.0], VideoFit::Fit);
        let tablet = Fitting::new(TABLET, Some(WIDE), [834.0, 469.0], VideoFit::Fit);
        let cinema = Fitting::new(PHONE, Some(CINEMA), [402.0, 226.0], VideoFit::Fit);

        assert!((402.0..403.0).contains(&width(PHONE, WIDE, phone)));
        assert!((834.0..835.0).contains(&width(TABLET, WIDE, tablet)));
        assert!((width(PHONE, CINEMA, cinema) - 402.0).abs() < 0.001);
        assert!(!phone.whole && !tablet.whole && !cinema.whole);
    }

    #[test]
    fn a_filled_frame_has_no_bars_and_the_player_draws_the_whole_picture() {
        let frame = [402.0, 226.0];
        let fitting = Fitting::new(PHONE, Some(CINEMA), frame, VideoFit::Fill);
        let filled = width(PHONE, CINEMA, fitting);

        assert_eq!(fitting.fit, VideoFit::Fit);
        assert!((filled / CINEMA - frame[1]).abs() < 0.001);
        assert!(filled > frame[0]);
    }

    #[test]
    fn a_film_taken_upright_stands_inside_its_frame() {
        let fitting = Fitting::new(PHONE, Some(WIDE.recip()), [402.0, 226.0], VideoFit::Fit);

        assert!((width(PHONE, WIDE.recip(), fitting) - 226.0 / WIDE).abs() < 0.001);
    }
}
