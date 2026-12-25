use std::{
    fs, io,
    path::{Path, PathBuf},
};

use akaru_player::StartupProfile;
use akaru_ui::LABEL_FONT;

use crate::loader::cache_directory;

const CHINESE: &[u8] = include_bytes!("subtitles/NotoSansSC-SemiBold.ttf");

pub fn with_subtitle_font(profile: StartupProfile) -> StartupProfile {
    match keep_fonts() {
        Ok(folder) => profile
            .with_option("sub-fonts-dir", folder.to_string_lossy())
            .with_option("sub-font", "Inter SemiBold"),
        Err(error) => {
            eprintln!("akaru-slint: subtitles do without fonts of their own: {error}");
            profile
        }
    }
}

fn keep_fonts() -> io::Result<PathBuf> {
    let folder = cache_directory().join("subtitles");

    fs::create_dir_all(&folder)?;
    keep(&folder.join("Inter-SemiBold.ttf"), LABEL_FONT)?;
    keep(&folder.join("NotoSansSC-SemiBold.ttf"), CHINESE)?;

    Ok(folder)
}

fn keep(place: &Path, font: &[u8]) -> io::Result<()> {
    if fs::metadata(place).is_ok_and(|kept| kept.len() == font.len() as u64) {
        return Ok(());
    }

    fs::write(place, font)
}
