//! A small, process-local cache of image composition features. Pixels and
//! source URLs are never retained here or passed to another service.
use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Mutex,
};

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::{AppWindow, BackdropFrame, BackdropFraming, backdrop_analysis, backdrop_geometry};

const CAPACITY: usize = 256;
type Map = [f32; 24];
type Pixels = SharedPixelBuffer<Rgba8Pixel>;

static MAPS: Mutex<VecDeque<(u64, Map)>> = Mutex::new(VecDeque::new());

fn signature(pixels: &Pixels) -> u64 {
    let (width, height) = (pixels.width() as usize, pixels.height() as usize);
    let bytes = pixels.as_bytes();
    let mut hash = DefaultHasher::new();
    (width, height).hash(&mut hash);
    for row in 0..8 {
        for column in 0..12 {
            let x = (2 * column + 1) * width / 24;
            let y = (2 * row + 1) * height / 16;
            // Shift alternating rows so repeated stripes do not alias as easily.
            let x = (x + (row % 2) * (width / 48)).min(width - 1);
            let start = 4 * (y * width + x);
            bytes[start..start + 4].hash(&mut hash);
        }
    }
    hash.finish()
}

fn interest(pixels: &Pixels) -> Map {
    let (width, height) = (pixels.width(), pixels.height());
    if width == 0 || height == 0 {
        return [0.0; 24];
    }
    let key = signature(pixels);
    if let Ok(mut cache) = MAPS.lock()
        && let Some(index) = cache.iter().position(|(id, _)| *id == key)
        && let Some(entry) = cache.remove(index)
    {
        cache.push_back(entry);
        return entry.1;
    }

    let bytes = pixels.as_bytes();
    let map = backdrop_analysis::analyze_rgba(width, height, |x, y| {
        let n = 4 * (y as usize * width as usize + x as usize);
        [bytes[n], bytes[n + 1], bytes[n + 2], bytes[n + 3]]
    });
    if let Ok(mut cache) = MAPS.lock()
        && !cache.iter().any(|(id, _)| *id == key)
    {
        if cache.len() >= CAPACITY {
            cache.pop_front();
        }
        cache.push_back((key, map));
    }
    map
}

pub(crate) fn prewarm(pixels: &Pixels) {
    if pixels.width() > pixels.height() {
        let _ = interest(pixels);
    }
}

fn frame(image: Image, width: f32, height: f32) -> BackdropFrame {
    let size = image.size();
    if size.width <= size.height
        || size.height == 0
        || !width.is_finite()
        || !height.is_finite()
        || width <= 0.0
        || height <= 0.0
        || image.path().is_some()
    {
        return BackdropFrame::default();
    }
    let art_aspect = size.width as f32 / size.height as f32;
    let surface_aspect = width / height;
    // Keep the old fast path for near-native or tall surfaces. The smart
    // path is for ultra-wide backdrop slots that would cut into the artwork.
    if surface_aspect / art_aspect < 1.24 {
        return BackdropFrame::default();
    }
    let Some(pixels) = image.to_rgba8() else {
        return BackdropFrame::default();
    };
    let map = interest(&pixels);
    if map.iter().all(|&weight| weight == 0.0) {
        return BackdropFrame::default();
    }
    let crop = backdrop_geometry::compose(&map, art_aspect, surface_aspect);
    BackdropFrame {
        x: crop.x,
        y: crop.y,
        width: crop.width,
        height: crop.height,
    }
}

pub(crate) fn bind(ui: &AppWindow) {
    ui.global::<BackdropFraming>().on_frame(frame);
}
