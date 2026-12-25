use akaru_player::VideoFit;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Film {
    pub(crate) pixels: [f64; 2],
    pub(crate) rotation: u32,
    pub(crate) glows: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fitting {
    pub(crate) bounds: [f64; 2],
    pub(crate) scale: f64,
    pub(crate) turn: f64,
}

impl Fitting {
    pub(crate) fn new(frame: [f64; 2], film: Option<Film>, fit: VideoFit, density: f64) -> Self {
        let film = film.unwrap_or_default();
        let [width, height] = frame;

        let bounds = if film.rotation % 180 == 90 {
            [height, width]
        } else {
            frame
        };

        Self {
            bounds,
            scale: match fit {
                VideoFit::Original => original_scale(bounds, film.pixels, density),
                VideoFit::Fit | VideoFit::Fill | VideoFit::Stretch => 1.0,
            },
            turn: f64::from(film.rotation).to_radians(),
        }
    }
}

fn original_scale(bounds: [f64; 2], pixels: [f64; 2], density: f64) -> f64 {
    let [width, height] = bounds;
    let [film_width, film_height] = pixels.map(|edge| edge / density);

    let fitted = (width / film_width).min(height / film_height);

    if fitted.is_normal() {
        fitted.recip()
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use akaru_player::VideoFit;

    use super::{Film, Fitting};

    const PHONE: [f64; 2] = [874.0, 402.0];

    fn film(width: f64, height: f64, rotation: u32) -> Option<Film> {
        Some(Film {
            pixels: [width, height],
            rotation,
            glows: false,
        })
    }

    #[test]
    fn the_layer_has_the_place_of_the_film_and_nothing_else() {
        for fit in [VideoFit::Fit, VideoFit::Fill, VideoFit::Stretch] {
            for film in [None, film(1920.0, 1080.0, 0), film(3840.0, 1608.0, 180)] {
                let fitting = Fitting::new(PHONE, film, fit, 3.0);

                assert_eq!(fitting.bounds, PHONE);
                assert_eq!(fitting.scale, 1.0);
            }
        }
    }

    #[test]
    fn a_film_turned_by_its_file_lies_in_a_turned_layer() {
        let fitting = Fitting::new(PHONE, film(1280.0, 720.0, 90), VideoFit::Fit, 3.0);

        assert_eq!(fitting.bounds, [402.0, 874.0]);
        assert_eq!(fitting.turn, std::f64::consts::FRAC_PI_2);
    }

    #[test]
    fn the_original_size_shows_each_pixel_of_the_film_once() {
        let film = film(1920.0, 1080.0, 0);
        let fitting = Fitting::new(PHONE, film, VideoFit::Original, 3.0);
        let shown = 402.0 / 1080.0 * fitting.scale;

        assert!((shown * 3.0 - 1.0).abs() < 1e-9, "{fitting:?}");
    }

    #[test]
    fn a_film_without_a_size_is_only_placed() {
        let fitting = Fitting::new(PHONE, None, VideoFit::Original, 3.0);

        assert_eq!(fitting.bounds, PHONE);
        assert_eq!(fitting.scale, 1.0);
    }
}
