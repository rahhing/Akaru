use std::time::Duration;

use image::{ExtendedColorType, ImageFormat, RgbImage, codecs::jpeg::JpegEncoder, imageops};
use thiserror::Error;

use super::{JPEG_QUALITY, Plan, journal::word};

const BIF_MAGIC: [u8; 8] = [0x89, 0x42, 0x49, 0x46, 0x0d, 0x0a, 0x1a, 0x0a];
const BIF_HEADER: usize = 64;
const BIF_ENTRY: usize = 8;
const BIF_END: u32 = u32::MAX;
const DEFAULT_SEPARATION_MS: u32 = 1000;

#[derive(Debug, PartialEq, Eq, Error)]
pub enum IndexError {
    #[error("the preview index is not a BIF file")]
    NotBif,
    #[error("BIF version {0} is not supported")]
    UnsupportedBifVersion(u32),
    #[error("the BIF index needs {needed} bytes but the file has {length}")]
    TruncatedBif { needed: usize, length: usize },
    #[error("BIF frame {frame} points outside the file")]
    BifFrameOutOfRange { frame: usize },
    #[error("the tile layout has a zero dimension")]
    EmptyLayout,
    #[error("tile sheet {sheet} could not be decoded")]
    UndecodableSheet { sheet: usize },
    #[error("tile sheet {sheet} is {width}x{height}, too small for tile {tile}")]
    SheetTooSmall {
        sheet: usize,
        tile: u32,
        width: u32,
        height: u32,
    },
    #[error("tile {tile} could not be encoded")]
    UnencodableTile { tile: u32 },
    #[error("the preview index has no frames")]
    Empty,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerIndex {
    pub spacing: Duration,
    pub frames: Vec<(Duration, Vec<u8>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileLayout {
    pub interval: Duration,
    pub width: u32,
    pub height: u32,
    pub columns: u32,
    pub rows: u32,
    pub count: u32,
}

fn spacing_for(interval: Duration, span: Duration) -> Duration {
    Plan::new(span, interval).interval()
}

fn bucket(at: Duration, spacing: Duration) -> u128 {
    at.as_millis() / spacing.as_millis()
}

pub fn bif_index(bytes: &[u8]) -> Result<ServerIndex, IndexError> {
    if bytes.len() < BIF_HEADER || bytes[..BIF_MAGIC.len()] != BIF_MAGIC {
        return Err(IndexError::NotBif);
    }

    let version = word(bytes, 8);
    let count = word(bytes, 12) as usize;
    let separation = match word(bytes, 16) {
        0 => DEFAULT_SEPARATION_MS,
        separation => separation,
    };
    let needed = count
        .saturating_add(1)
        .saturating_mul(BIF_ENTRY)
        .saturating_add(BIF_HEADER);

    if version != 0 {
        return Err(IndexError::UnsupportedBifVersion(version));
    }
    if bytes.len() < needed {
        return Err(IndexError::TruncatedBif {
            needed,
            length: bytes.len(),
        });
    }

    let entry = |index: usize| {
        let offset = BIF_HEADER + index * BIF_ENTRY;

        (word(bytes, offset), word(bytes, offset + 4) as usize)
    };
    let mut frames = Vec::with_capacity(count);

    for frame in 0..count {
        let (timestamp, start) = entry(frame);
        let (_, end) = entry(frame + 1);

        if timestamp == BIF_END {
            break;
        }
        if start > end || end > bytes.len() {
            return Err(IndexError::BifFrameOutOfRange { frame });
        }
        if start < end {
            let at = Duration::from_millis(u64::from(timestamp) * u64::from(separation));

            frames.push((at, &bytes[start..end]));
        }
    }

    frames.sort_by_key(|(at, _)| *at);

    let (Some((first, _)), Some((last, _))) = (frames.first(), frames.last()) else {
        return Err(IndexError::Empty);
    };

    let interval = match u32::try_from(frames.len() - 1) {
        Ok(0) | Err(_) => Duration::from_millis(u64::from(separation)),
        Ok(gaps) => (*last - *first) / gaps,
    };
    let spacing = spacing_for(interval, *last + interval);
    let mut previous = None;

    let frames = frames
        .into_iter()
        .filter(|(at, _)| {
            let bucket = bucket(*at, spacing);

            previous.replace(bucket) != Some(bucket)
        })
        .map(|(at, jpeg)| (at, jpeg.to_vec()))
        .collect();

    Ok(ServerIndex { spacing, frames })
}

fn decode_sheet(sheets: &[Vec<u8>], sheet: usize) -> Result<Option<RgbImage>, IndexError> {
    let Some(bytes) = sheets.get(sheet) else {
        return Ok(None);
    };

    image::load_from_memory_with_format(bytes, ImageFormat::Jpeg)
        .map(|image| Some(image.into_rgb8()))
        .map_err(|_| IndexError::UndecodableSheet { sheet })
}

pub fn tile_index(sheets: &[Vec<u8>], layout: TileLayout) -> Result<ServerIndex, IndexError> {
    let TileLayout {
        interval,
        width,
        height,
        columns,
        rows,
        count,
    } = layout;

    if width == 0 || height == 0 || columns == 0 || rows == 0 || interval.is_zero() {
        return Err(IndexError::EmptyLayout);
    }

    let per_sheet = columns * rows;
    let spacing = spacing_for(interval, interval * count);
    let mut previous = None;
    let mut decoded: Option<(usize, RgbImage)> = None;
    let mut frames = Vec::new();

    for tile in 0..count {
        let at = interval * tile;
        let slot = bucket(at, spacing);

        if previous.replace(slot) == Some(slot) {
            continue;
        }

        let sheet = (tile / per_sheet) as usize;

        if decoded.as_ref().is_none_or(|(index, _)| *index != sheet) {
            let Some(image) = decode_sheet(sheets, sheet)? else {
                break;
            };

            decoded = Some((sheet, image));
        }

        let Some((_, image)) = decoded.as_ref() else {
            break;
        };
        let within = tile % per_sheet;
        let x = within % columns * width;
        let y = within / columns * height;

        if x + width > image.width() || y + height > image.height() {
            return Err(IndexError::SheetTooSmall {
                sheet,
                tile,
                width: image.width(),
                height: image.height(),
            });
        }

        let crop = imageops::crop_imm(image, x, y, width, height).to_image();
        let mut jpeg = Vec::new();

        JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
            .encode(crop.as_raw(), width, height, ExtendedColorType::Rgb8)
            .map_err(|_| IndexError::UnencodableTile { tile })?;
        frames.push((at, jpeg));
    }

    if frames.is_empty() {
        return Err(IndexError::Empty);
    }

    Ok(ServerIndex { spacing, frames })
}
