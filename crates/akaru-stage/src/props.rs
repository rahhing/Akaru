use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    process::Command,
};

use axum::body::Bytes;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};

use crate::StageError;

const PALETTES: [([u8; 3], [u8; 3]); 6] = [
    ([26, 63, 91], [236, 149, 85]),
    ([28, 44, 80], [95, 173, 206]),
    ([29, 86, 85], [240, 216, 144]),
    ([87, 38, 43], [241, 161, 98]),
    ([41, 66, 94], [205, 178, 232]),
    ([76, 52, 89], [225, 146, 174]),
];

pub(crate) const SONG_SECONDS: u64 = 60;

pub(crate) struct Film {
    pub(crate) bytes: Bytes,
    pub(crate) seconds: u64,
}

pub(crate) struct Props {
    pub(crate) broadcast: PathBuf,
    pub(crate) clip: Film,
    pub(crate) song: Film,
    pub(crate) art: Vec<Bytes>,
}

impl Props {
    pub(crate) fn in_folder(folder: &Path, seconds: u64) -> Result<Self, StageError> {
        let clip = folder.join(format!("clip-{seconds}.mkv"));
        let song = folder.join("song.wav");
        let broadcast = folder.join("broadcast");

        fs::create_dir_all(&broadcast)?;

        if !clip.exists() {
            make_clip(&clip, seconds)?;
        }
        if !song.exists() {
            make_song(&song)?;
        }
        if !broadcast.join("live.m3u8").exists() {
            make_broadcast(&broadcast)?;
        }

        Ok(Self {
            clip: Film {
                bytes: fs::read(&clip)?.into(),
                seconds,
            },
            song: Film {
                bytes: fs::read(&song)?.into(),
                seconds: SONG_SECONDS,
            },
            art: PALETTES
                .iter()
                .enumerate()
                .map(|(index, colours)| picture(540, 360, |x, y| shore(index, *colours, x, y)))
                .collect::<Result<_, _>>()?,
            broadcast,
        })
    }

    pub(crate) fn art(&self, index: usize) -> Bytes {
        self.art[index % self.art.len()].clone()
    }
}

fn make_clip(path: &Path, seconds: u64) -> Result<(), StageError> {
    let words = tempfile::Builder::new().suffix(".srt").tempfile()?;
    let length = seconds.to_string();
    let end = format!("{:02}:{:02}", (seconds - 1) / 60, (seconds - 1) % 60);
    let subtitles = words.path().to_string_lossy().into_owned();

    fs::write(
        words.path(),
        format!("1\n00:00:00,000 --> 00:{end},000\nThe signal comes from the old pier.\n"),
    )?;

    let sources = "-f lavfi -i testsrc2=size=1280x720:rate=24 -f lavfi -i sine=frequency=220 -i";
    let shape = "-map 0:v -map 1:a -map 1:a -map 2:s -map 2:s -c:v libx264 -threads 2 \
        -pix_fmt yuv420p -preset ultrafast -crf 34 -c:a flac -c:s srt \
        -metadata:s:a:0 language=jpn -metadata:s:a:1 language=eng \
        -metadata:s:s:0 language=eng -metadata:s:s:1 language=deu";

    let arguments: Vec<_> = sources
        .split_whitespace()
        .chain([subtitles.as_str(), "-t", &length])
        .chain(shape.split_whitespace())
        .collect();

    run_ffmpeg(&arguments, path)
}

fn make_song(path: &Path) -> Result<(), StageError> {
    let length = SONG_SECONDS.to_string();
    let arguments = "-f lavfi -i sine=frequency=220:sample_rate=8000 -c:a pcm_s16le -t";

    let arguments: Vec<_> = arguments
        .split_whitespace()
        .chain([length.as_str()])
        .collect();

    run_ffmpeg(&arguments, path)
}

fn make_broadcast(folder: &Path) -> Result<(), StageError> {
    let arguments = "-f lavfi -i testsrc2=size=640x360:rate=24 -f lavfi -i sine=frequency=220 \
        -t 40 -c:v libx264 -threads 2 -pix_fmt yuv420p -preset ultrafast -g 48 -c:a aac \
        -hls_time 4 -hls_list_size 0 -f hls";

    run_ffmpeg(
        &arguments.split_whitespace().collect::<Vec<_>>(),
        &folder.join("live.m3u8"),
    )
}

fn run_ffmpeg(arguments: &[&str], output: &Path) -> Result<(), StageError> {
    let done = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(arguments)
        .arg(output)
        .output()
        .map_err(StageError::Ffmpeg)?;

    if done.status.success() {
        Ok(())
    } else {
        Err(StageError::Clip {
            output: output.to_owned(),
            said: String::from_utf8_lossy(&done.stderr).into_owned(),
        })
    }
}

pub(crate) fn picture(
    width: u32,
    height: u32,
    colour: impl Fn(u32, u32) -> Rgb<u8>,
) -> Result<Bytes, StageError> {
    let mut bytes = Cursor::new(Vec::new());

    DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, colour))
        .write_to(&mut bytes, ImageFormat::Jpeg)?;

    Ok(bytes.into_inner().into())
}

fn shore(index: usize, (low, high): ([u8; 3], [u8; 3]), x: u32, y: u32) -> Rgb<u8> {
    let x = f64::from(x) / 540.0;
    let y = f64::from(y) / 360.0;

    let sun = (x - (0.36 + index as f64 * 0.045)).hypot((y - 0.40) * 0.67) < 0.105;
    let ridge = 0.60 + (x * 9.0 + index as f64).sin() * 0.07;

    let light = if sun {
        1.0
    } else if y > ridge {
        0.10 + (x * 2.3 + y * 18.0).sin().abs() * 0.21 + y * 0.12
    } else {
        0.18 + y * 0.62
    };

    Rgb(std::array::from_fn(|part| {
        (f64::from(low[part]) * (1.0 - light) + f64::from(high[part]) * light) as u8
    }))
}
