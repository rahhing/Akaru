use std::{
    collections::{HashMap, HashSet, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc, LazyLock,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use akaru_framing::{Part, Picture, Placement, Quiet, Room, Subject, analyze, place};
use parking_lot::Mutex;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, Weak};

use crate::{AppWindow, PictureFraming, PictureSpot, PictureWords};

type Pixels = SharedPixelBuffer<Rgba8Pixel>;

const SAMPLES: u32 = 16;
const KEPT: usize = 4096;
const TOGETHER: usize = 8;
const NEARLY_WHOLE: f32 = 1.06;

static SHELF: LazyLock<Mutex<Shelf>> = LazyLock::new(Mutex::default);

#[derive(Default)]
struct Shelf {
    subjects: HashMap<u64, Arc<Subject>>,
    order: VecDeque<u64>,
}

impl Shelf {
    fn keep(&mut self, key: u64, subject: Arc<Subject>) {
        if self.subjects.insert(key, subject).is_some() {
            return;
        }

        self.order.push_back(key);
        if self.order.len() > KEPT
            && let Some(oldest) = self.order.pop_front()
        {
            self.subjects.remove(&oldest);
        }
    }
}

pub fn key(pixels: &Pixels) -> u64 {
    let (width, height) = (pixels.width(), pixels.height());
    let cells = pixels.as_bytes().as_chunks::<4>().0;
    let mut hash = DefaultHasher::new();

    (width, height).hash(&mut hash);
    if !cells.is_empty() {
        for row in 0..SAMPLES {
            let y = (2 * row + 1) * height / (2 * SAMPLES);

            for column in 0..SAMPLES {
                let x = (2 * column + 1) * width / (2 * SAMPLES);

                hash.write_u32(u32::from_ne_bytes(cells[(y * width + x) as usize]));
            }
        }
    }
    hash.finish()
}

fn known(key: u64) -> Option<Arc<Subject>> {
    SHELF.lock().subjects.get(&key).cloned()
}

fn study(key: u64, pixels: &Pixels) -> Arc<Subject> {
    let subject = Picture::new(pixels.width(), pixels.height(), pixels.as_bytes())
        .map(analyze)
        .unwrap_or_default();
    let subject = Arc::new(subject);

    SHELF.lock().keep(key, subject.clone());
    subject
}

pub fn without_bars(pixels: Pixels) -> Pixels {
    let picture = Picture::new(pixels.width(), pixels.height(), pixels.as_bytes());

    match picture.and_then(|picture| picture.without_bars()) {
        Some(part) => cut(&pixels, part),
        None => pixels,
    }
}

fn cut(pixels: &Pixels, part: Part) -> Pixels {
    let across = pixels.width() as usize;
    let mut kept = Pixels::new(part.width as u32, part.height as u32);
    let lines = pixels.as_slice().chunks_exact(across).skip(part.top);

    for (to, from) in kept
        .make_mut_slice()
        .chunks_exact_mut(part.width)
        .zip(lines)
    {
        to.copy_from_slice(&from[part.left..part.left + part.width]);
    }
    kept
}

pub fn subject(pixels: &Pixels) -> Arc<Subject> {
    let key = key(pixels);

    known(key).unwrap_or_else(|| study(key, pixels))
}

struct Studio {
    asked: Arc<Mutex<HashSet<u64>>>,
    pictures: Sender<(u64, Pixels)>,
}

impl Studio {
    fn open(ui: &AppWindow) -> Option<Self> {
        let (pictures, waiting) = channel();
        let asked = Arc::<Mutex<HashSet<u64>>>::default();
        let ui = ui.as_weak();
        let open = asked.clone();

        thread::Builder::new()
            .name("framing".into())
            .spawn(move || work(&waiting, &open, &ui))
            .ok()?;

        Some(Self { asked, pictures })
    }

    fn ask(&self, key: u64, pixels: Pixels) {
        if self.asked.lock().insert(key) {
            let _ = self.pictures.send((key, pixels));
        }
    }
}

fn work(waiting: &Receiver<(u64, Pixels)>, asked: &Mutex<HashSet<u64>>, ui: &Weak<AppWindow>) {
    let answer = |(key, pixels): (u64, Pixels)| {
        study(key, &pixels);
        asked.lock().remove(&key);
    };

    while let Ok(first) = waiting.recv() {
        answer(first);
        waiting.try_iter().take(TOGETHER - 1).for_each(answer);

        let told = ui.upgrade_in_event_loop(|ui| {
            let framing = ui.global::<PictureFraming>();

            framing.set_found(framing.get_found().wrapping_add(1));
        });

        if told.is_err() {
            return;
        }
    }
}

fn spot(
    image: &Image,
    (width, height): (f32, f32),
    words: &PictureWords,
    studio: Option<&Studio>,
) -> PictureSpot {
    let size = image.size();
    let picture = size.width as f32 / size.height as f32;
    let aspect = width / height;

    if !(picture.is_finite() && picture > 0.0 && aspect.is_finite() && aspect > 0.0) {
        return PictureSpot::default();
    }

    let loss = (picture / aspect).max(aspect / picture);
    let subject = if loss < NEARLY_WHOLE {
        None
    } else {
        image.to_rgba8().and_then(|pixels| {
            let key = key(&pixels);

            known(key).or_else(|| match studio {
                Some(studio) => {
                    studio.ask(key, pixels);
                    None
                }
                None => Some(study(key, &pixels)),
            })
        })
    };
    let room = Room {
        aspect,
        quiet: Quiet {
            left: words.left,
            top: words.top,
            right: words.right,
            bottom: words.bottom,
        },
        seen: (words.seen > 0.0).then_some(words.seen),
    };

    let Placement {
        x,
        y,
        width,
        height,
    } = place(&subject.unwrap_or_default(), picture, room);

    PictureSpot {
        x,
        y,
        width,
        height,
    }
}

pub fn bind(ui: &AppWindow) {
    ui.global::<PictureFraming>()
        .on_place(|image, width, height, words, _| spot(&image, (width, height), &words, None));
}

pub fn bind_behind(ui: &AppWindow) {
    let studio = Studio::open(ui);

    ui.global::<PictureFraming>()
        .on_place(move |image, width, height, words, _| {
            spot(&image, (width, height), &words, studio.as_ref())
        });
}

#[cfg(test)]
mod tests {
    use slint::Rgba8Pixel;

    use super::{Pixels, Shelf, key, spot, subject, without_bars};
    use crate::PictureWords;

    fn painted(width: u32, height: u32, shade: u8) -> Pixels {
        let mut pixels = Pixels::new(width, height);

        pixels
            .make_mut_slice()
            .fill(Rgba8Pixel::new(shade, shade, shade, 255));
        pixels
    }

    #[test]
    fn a_picture_is_known_by_what_it_shows() {
        let first = painted(64, 36, 40);

        assert_eq!(key(&first), key(&painted(64, 36, 40)));
        assert_ne!(key(&first), key(&painted(64, 36, 41)));
        assert_ne!(key(&first), key(&painted(36, 64, 40)));
        assert_eq!(key(&Pixels::new(0, 0)), key(&Pixels::new(0, 0)));
        assert_eq!(subject(&first), subject(&painted(64, 36, 40)));
    }

    #[test]
    fn black_bars_are_cut_off_a_picture() {
        let mut film = painted(320, 180, 16);

        for (index, cell) in film.make_mut_slice().iter_mut().enumerate() {
            let (x, y) = (index % 320, index / 320);

            if (24..156).contains(&y) {
                *cell = Rgba8Pixel::new(x as u8, y as u8, 200, 255);
            }
        }

        let cut = without_bars(film);

        assert_eq!((cut.width(), cut.height()), (320, 130));
        assert_eq!(cut.as_slice()[7], Rgba8Pixel::new(7, 25, 200, 255));
        assert_eq!(
            cut.as_slice().last(),
            Some(&Rgba8Pixel::new(319_u32 as u8, 154, 200, 255))
        );

        let whole = painted(320, 180, 90);

        assert_eq!(without_bars(whole.clone()).as_bytes(), whole.as_bytes());
    }

    #[test]
    fn the_shelf_forgets_the_oldest_picture() {
        let mut shelf = Shelf::default();

        for key in 0..super::KEPT as u64 + 3 {
            shelf.keep(key, Default::default());
            shelf.keep(key, Default::default());
        }

        assert_eq!(shelf.subjects.len(), super::KEPT);
        assert!(!shelf.subjects.contains_key(&2));
        assert!(shelf.subjects.contains_key(&3));
    }

    #[test]
    fn a_picture_fills_its_frame_without_being_stretched() {
        let image = slint::Image::from_rgba8(painted(320, 180, 90));

        for (width, height) in [(320.0, 180.0), (900.0, 200.0), (120.0, 180.0)] {
            let at = spot(&image, (width, height), &PictureWords::default(), None);

            assert!(at.x <= 0.0 && at.x + at.width > 0.9999);
            assert!(at.y <= 0.0 && at.y + at.height > 0.9999);
            assert!((at.width * width / (at.height * height) - 16.0 / 9.0).abs() < 0.01);
        }

        for (width, height) in [(0.0, 10.0), (10.0, 0.0), (f32::NAN, 1.0)] {
            assert_eq!(
                spot(&image, (width, height), &PictureWords::default(), None).width,
                0.0
            );
        }
    }
}
