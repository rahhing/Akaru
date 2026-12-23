use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use akaru_app::{DataDirectoryError, pictures_directory};
use akaru_player::{PlaybackPhase, PlayerCommand, PlayerError};

use super::{PlayerController, labels};

const WRITE_WAIT: Duration = Duration::from_secs(20);
const NAME_LENGTH: usize = 120;

#[derive(Debug, thiserror::Error)]
enum CaptureError {
    #[error("no folder for pictures")]
    Folder(#[from] DataDirectoryError),
    #[error("the pictures folder could not be created")]
    Create(#[from] io::Error),
    #[error("the picture could not be written")]
    Write(#[from] PlayerError),
    #[error("the picture task stopped")]
    Worker(#[from] tokio::task::JoinError),
}

fn file_stem(title: &str, series: &str, position: Duration) -> String {
    let seconds = position.as_secs();
    let name = [series, title]
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" - ");
    let allowed = name
        .chars()
        .map(|letter| {
            if letter.is_control() || "<>:\"/\\|?*".contains(letter) {
                ' '
            } else {
                letter
            }
        })
        .take(NAME_LENGTH)
        .collect::<String>();
    let words = allowed.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = words.trim_matches('.').trim();
    let time = format!(
        "{:02}.{:02}.{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    );

    if name.is_empty() {
        format!("Akaru {time}")
    } else {
        format!("{name} {time}")
    }
}

fn free_path(folder: &Path, stem: &str) -> PathBuf {
    let first = folder.join(format!("{stem}.png"));

    if !first.exists() {
        return first;
    }

    (2..)
        .map(|number| folder.join(format!("{stem} ({number}).png")))
        .find(|path| !path.exists())
        .unwrap_or(first)
}

fn place(folder: &Path) -> String {
    folder
        .parent()
        .and_then(Path::file_name)
        .zip(folder.file_name())
        .map_or_else(
            || folder.display().to_string(),
            |(parent, name)| format!("{}/{}", parent.display(), name.display()),
        )
}

impl PlayerController {
    pub(super) fn save_picture(&self) {
        let snapshot = self.session.snapshot();
        let playback = self.playback.borrow();

        if snapshot.phase != PlaybackPhase::Ready
            || snapshot.video.is_none()
            || labels::audio(&playback, &snapshot)
        {
            self.ctx.toast("There is no picture to save.");
            return;
        }

        let title = labels::playback_title(&playback).to_owned();
        let series = if playback.series == title {
            String::new()
        } else {
            playback.series.clone()
        };

        let stem = file_stem(&title, &series, snapshot.position);
        let session = self.session.clone();
        let weak = self.me.clone();

        drop(playback);

        self.ctx.spawn(
            async move {
                tokio::task::spawn_blocking(move || {
                    let folder = pictures_directory()?;

                    fs::create_dir_all(&folder)?;
                    session
                        .send(PlayerCommand::Screenshot {
                            path: free_path(&folder, &stem),
                            include_subtitles: true,
                        })
                        .wait(WRITE_WAIT)?;

                    Ok::<_, CaptureError>(folder)
                })
                .await
                .map_err(CaptureError::from)
                .flatten()
            },
            move |saved| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };

                match saved {
                    Ok(folder) => controller
                        .ctx
                        .toast_success(&format!("Picture saved in {}", place(&folder))),
                    Err(error) => {
                        tracing::warn!(%error, "picture not saved");
                        controller
                            .ctx
                            .toast("Couldn’t save the picture. Try again.");
                    }
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_named_after_its_episode_and_moment() {
        let position = Duration::from_secs(3_725);

        assert_eq!(
            file_stem("Second Signal", "Orbit of Ash", position),
            "Orbit of Ash - Second Signal 01.02.05"
        );
        assert_eq!(
            file_stem("Who/What: *again*?", "", Duration::ZERO),
            "Who What again 00.00.00"
        );
        assert_eq!(file_stem("...", "", Duration::ZERO), "Akaru 00.00.00");
    }

    #[test]
    fn a_second_picture_of_the_same_moment_keeps_the_first() {
        let folder = tempfile::tempdir().unwrap();

        let first = free_path(folder.path(), "Film 00.00.01");

        fs::write(&first, b"picture").unwrap();

        let second = free_path(folder.path(), "Film 00.00.01");

        fs::write(&second, b"picture").unwrap();

        let third = free_path(folder.path(), "Film 00.00.01");

        assert_eq!(first, folder.path().join("Film 00.00.01.png"));
        assert_eq!(second, folder.path().join("Film 00.00.01 (2).png"));
        assert_eq!(third, folder.path().join("Film 00.00.01 (3).png"));
    }

    #[test]
    fn the_message_names_the_last_two_folders() {
        assert_eq!(
            place(Path::new("/home/someone/Pictures/Akaru")),
            "Pictures/Akaru"
        );
    }
}
