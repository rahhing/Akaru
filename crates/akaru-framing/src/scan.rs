use crate::network::Planes;

const TILE: usize = 32;
const TILES: f32 = 28.0;
const FEWEST: usize = 18;
const MOST: usize = 36;
const LOOKS: usize = 4;

#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) pixels: &'a [[u8; 4]],
}

impl<'a> Picture<'a> {
    pub fn new(width: u32, height: u32, bytes: &'a [u8]) -> Option<Self> {
        let (width, height) = (width as usize, height as usize);
        let (pixels, rest) = bytes.as_chunks::<4>();

        (width > 0 && height > 0 && rest.is_empty() && pixels.len() == width * height).then_some(
            Self {
                width,
                height,
                pixels,
            },
        )
    }

    fn tiles(&self) -> (usize, usize) {
        let aspect = self.width as f32 / self.height as f32;
        let cost = |(across, down): (usize, usize)| {
            let stretch = (across as f32 / down as f32 / aspect).ln().abs();
            let size = ((across * down) as f32 / TILES).ln().abs();

            stretch + 0.15 * size
        };

        (1..=MOST)
            .flat_map(|across| (1..=MOST).map(move |down| (across, down)))
            .filter(|(across, down)| (FEWEST..=MOST).contains(&(across * down)))
            .min_by(|one, other| cost(*one).total_cmp(&cost(*other)))
            .unwrap_or((7, 4))
    }

    pub fn reduced(&self) -> Planes {
        let (across, down) = self.tiles();

        let (width, height) = (across * TILE, down * TILE);
        let columns = looks(self.width, width);
        let rows = looks(self.height, height);

        let mut planes = Planes::new(3, width, height);

        for (y, rows) in rows.iter().enumerate() {
            for (x, columns) in columns.iter().enumerate() {
                let mut sum = [0.0; 3];
                let mut count = 0.0;

                for row in rows.clone() {
                    for column in columns.clone() {
                        let [red, green, blue, alpha] = self.pixels[row * self.width + column];
                        let alpha = f32::from(alpha) / 255.0;

                        for (sum, value) in sum.iter_mut().zip([red, green, blue]) {
                            *sum += f32::from(value) * alpha;
                        }
                        count += 1.0;
                    }
                }
                for (channel, sum) in sum.iter().enumerate() {
                    planes.plane_mut(channel)[y * width + x] = sum / count / 127.5 - 1.0;
                }
            }
        }
        planes
    }
}

fn looks(source: usize, target: usize) -> Vec<impl Iterator<Item = usize> + Clone> {
    (0..target)
        .map(|place| {
            let start = place * source / target;
            let end = ((place + 1) * source / target).clamp(start + 1, source.max(start + 1));

            (start..end).step_by((end - start).div_ceil(LOOKS).max(1))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::Picture;

    #[test]
    fn a_picture_keeps_its_shape_and_its_colours() {
        for (width, height) in [
            (1920, 1080),
            (460, 690),
            (300, 300),
            (1900, 400),
            (40, 24),
            (1, 1),
        ] {
            let pixels = [255, 0, 128, 255].repeat((width * height) as usize);
            let picture = Picture::new(width, height, &pixels).unwrap();
            let planes = picture.reduced();
            let stretch =
                (planes.width as f32 / planes.height as f32) / (width as f32 / height as f32);

            assert!(
                (0.8..1.25).contains(&stretch),
                "{width}x{height}: {stretch}"
            );
            assert!((18_000..=37_000).contains(&(planes.width * planes.height)));
            assert!(planes.plane(0).iter().all(|value| *value == 1.0));
            assert!(planes.plane(1).iter().all(|value| *value == -1.0));
        }
    }

    #[test]
    fn only_whole_pictures_are_read() {
        assert!(Picture::new(2, 2, &[0; 16]).is_some());
        assert!(Picture::new(2, 2, &[0; 15]).is_none());
        assert!(Picture::new(2, 2, &[0; 12]).is_none());
        assert!(Picture::new(0, 2, &[]).is_none());
    }
}
