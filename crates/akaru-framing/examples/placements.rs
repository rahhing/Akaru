use std::{env, error::Error, fs, io::Cursor, time::Instant};

use akaru_framing::{Picture, Quiet, Room, analyze, place};
use image::ImageReader;
use serde_json::json;

fn main() -> Result<(), Box<dyn Error>> {
    for path in env::args().skip(1) {
        let bytes = fs::read(&path)?;
        let Ok(picture) = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()?
            .decode()
        else {
            continue;
        };
        let pixels = picture.to_rgba8();
        let (width, height) = pixels.dimensions();

        let Some(view) = Picture::new(width, height, pixels.as_raw()) else {
            continue;
        };

        let begin = Instant::now();
        let subject = analyze(view);
        let spent = begin.elapsed();

        let words = Quiet {
            left: 0.0,
            top: 0.45,
            right: 0.55,
            bottom: 1.0,
        };
        let frames = [0.67, 1.0, 1.78, 2.4, 3.2]
            .map(|aspect| (aspect, Quiet::default()))
            .into_iter()
            .chain([(2.4, words), (3.2, words)])
            .map(|(aspect, quiet)| {
                let at = place(
                    &subject,
                    width as f32 / height as f32,
                    Room {
                        aspect,
                        quiet,
                        seen: None,
                    },
                );

                json!({
                    "aspect": aspect,
                    "words": quiet != Quiet::default(),
                    "at": [at.x, at.y, at.width, at.height],
                })
            })
            .collect::<Vec<_>>();
        let heads = subject
            .heads
            .iter()
            .map(|head| [head.x, head.y, head.width, head.height, head.weight])
            .collect::<Vec<_>>();

        println!(
            "{}",
            json!({
                "path": path,
                "size": [width, height],
                "milliseconds": spent.as_secs_f64() * 1000.0,
                "heads": heads,
                "mass": [subject.across().to_vec(), subject.down().to_vec()],
                "frames": frames,
            })
        );
    }
    Ok(())
}
