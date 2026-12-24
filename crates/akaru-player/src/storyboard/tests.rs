use std::{collections::BTreeSet, fs, io::Write, time::Duration};

use super::*;

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn swatch(value: u8, width: u32, height: u32) -> Vec<u8> {
    encode_jpeg(&RgbaFrame {
        width,
        height,
        pixels: [value, value, value, 255].repeat((width * height) as usize),
    })
    .unwrap()
}

fn noise(width: u32, height: u32) -> Vec<u8> {
    let pixels = (0..width * height)
        .flat_map(|index| {
            let value = (index.wrapping_mul(2_654_435_761) >> 13) as u8;

            [value, value.rotate_left(3), value.rotate_left(5), 255]
        })
        .collect();

    encode_jpeg(&RgbaFrame {
        width,
        height,
        pixels,
    })
    .unwrap()
}

fn wait_until_restored(storyboard: &Storyboard) {
    let deadline = Instant::now() + Duration::from_secs(5);

    while !storyboard.is_restored() {
        assert!(Instant::now() < deadline, "the storyboard never restored");

        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn plans_scale_the_interval_with_the_running_time() {
    let episode = Plan::new(secs(24 * 60), Duration::ZERO);
    let film = Plan::new(secs(2 * 60 * 60), Duration::ZERO);
    let clip = Plan::new(secs(9), Duration::ZERO);
    let indexed = Plan::new(secs(24 * 60), secs(10));

    assert_eq!(episode.interval(), Duration::from_millis(2400));
    assert_eq!(episode.slots(), 600);
    assert_eq!(film.interval(), MAX_INTERVAL);
    assert_eq!(film.slots(), 720);
    assert_eq!(clip.interval(), MIN_INTERVAL);
    assert_eq!(clip.slots(), 5);
    assert_eq!(indexed.interval(), secs(10));
    assert_eq!(indexed.target(0), secs(5));
    assert_eq!(indexed.slot_of(secs(25)), 2);
    assert_eq!(indexed.slot_of(secs(99_999)), indexed.slots() - 1);
}

#[test]
fn the_sweep_visits_every_slot_once_from_coarse_to_fine() {
    let plan = Plan::new(secs(26), Duration::ZERO);

    let order: Vec<u32> = (0..plan.sweep_len())
        .filter_map(|position| plan.sweep_slot(position))
        .collect();
    let unique: BTreeSet<u32> = order.iter().copied().collect();

    assert_eq!(plan.slots(), 13);
    assert_eq!(&order[..4], &[0, 8, 4, 12]);
    assert_eq!(order.len(), 13);
    assert_eq!(unique.len(), 13);
}

#[test]
fn the_worker_fills_the_hovered_area_first_then_resumes_the_sweep() {
    let storyboard = Storyboard::in_memory(ContentKey(1));

    storyboard.set_duration(secs(100));

    let first = storyboard.next_shot().unwrap().slot;

    storyboard.focus(secs(61));

    let focused = storyboard.next_shot().unwrap();
    let target = focused.target;

    storyboard.record(target, target, Some(swatch(10, 16, 9)));

    let neighbour = storyboard.next_shot().unwrap().slot;

    assert_eq!(first, 0);
    assert_eq!(focused.slot, 30);
    assert!(focused.hovered);
    assert_eq!(target, secs(61));
    assert!(neighbour == 29 || neighbour == 31);
}

#[test]
fn a_storyboard_completes_once_every_slot_is_covered() {
    let storyboard = Storyboard::in_memory(ContentKey(2));

    storyboard.set_duration(secs(8));

    while let Some(shot) = storyboard.next_shot() {
        storyboard.record(shot.target, shot.target, Some(swatch(20, 16, 9)));
    }

    assert_eq!(storyboard.status(), StoryboardStatus::Complete);
    assert_eq!(storyboard.len(), 4);
}

#[test]
fn failed_slots_wait_before_they_are_tried_again() {
    let storyboard = Storyboard::in_memory(ContentKey(3));

    storyboard.set_duration(secs(4));

    let first = storyboard.next_shot().unwrap().slot;

    storyboard.defer(first);

    let second = storyboard.next_shot().unwrap().slot;

    storyboard.defer(second);

    assert_ne!(first, second);
    assert_eq!(storyboard.next_shot(), None);
    assert_eq!(storyboard.status(), StoryboardStatus::Filling);
}

#[test]
fn held_storyboards_hand_out_no_work() {
    let storyboard = Storyboard::in_memory(ContentKey(4));

    storyboard.set_duration(secs(30));
    storyboard.set_held(true);

    assert_eq!(storyboard.next_shot(), None);

    storyboard.set_held(false);

    assert!(storyboard.next_shot().is_some());
}

#[test]
fn hovering_shows_the_nearest_frame_and_reuses_its_decoded_image() {
    let storyboard = Storyboard::in_memory(ContentKey(5));

    storyboard.record(secs(10), secs(10), Some(swatch(40, 32, 18)));
    storyboard.record(secs(20), secs(18), Some(swatch(200, 32, 18)));

    let early = storyboard.frame_near(secs(13)).unwrap();
    let late = storyboard.frame_near(secs(15)).unwrap();
    let again = storyboard.frame_near(secs(30)).unwrap();

    assert_eq!(early.at, secs(10));
    assert_eq!((early.image.width, early.image.height), (32, 18));
    assert!(early.image.pixels[0] < 80);
    assert_eq!(late.at, secs(18));
    assert!(late.image.pixels[0] > 160);
    assert!(Arc::ptr_eq(&late.image, &again.image));
    assert_eq!(storyboard.version(), 2);
}

#[test]
fn a_server_index_widens_the_plan_and_covers_its_slots() {
    let storyboard = Storyboard::in_memory(ContentKey(6));

    storyboard.set_duration(secs(60));
    storyboard.add_index(ServerIndex {
        spacing: secs(10),
        frames: (0..6)
            .map(|index| (secs(index * 10 + 5), swatch(index as u8 * 30, 16, 9)))
            .collect(),
    });

    assert_eq!(storyboard.plan().unwrap().interval(), secs(10));
    assert_eq!(storyboard.next_shot(), None);
    assert_eq!(storyboard.status(), StoryboardStatus::Complete);
}

#[test]
fn storyboards_persist_and_survive_a_torn_write() {
    let directory = tempfile::tempdir().unwrap();
    let store = StoryboardStore::new(directory.path().to_owned(), DEFAULT_BUDGET);
    let content = ContentKey(0xfeed);

    {
        let storyboard = store.open(content);

        wait_until_restored(&storyboard);
        storyboard.set_duration(secs(40));
        storyboard.record(secs(1), secs(0), Some(swatch(90, 16, 9)));
        storyboard.record(secs(3), secs(0), None);
        storyboard.record(secs(21), secs(20), Some(swatch(150, 16, 9)));
    }

    let path = directory
        .path()
        .join(format!("{:016x}.{EXTENSION}", content.0));
    let length = fs::metadata(&path).unwrap().len();

    fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(&[7, 0, 0])
        .unwrap();

    let reopened = store.open(content);

    wait_until_restored(&reopened);
    reopened.set_duration(secs(40));

    assert_eq!(reopened.len(), 2);
    assert_eq!(reopened.frame_near(secs(19)).unwrap().at, secs(20));
    assert_eq!(fs::metadata(&path).unwrap().len(), length);
    assert_ne!(reopened.next_shot().map(|shot| shot.slot), Some(0));
}

#[test]
fn one_storyboard_is_shared_while_it_is_open() {
    let directory = tempfile::tempdir().unwrap();
    let store = StoryboardStore::new(directory.path().to_owned(), DEFAULT_BUDGET);

    let first = store.open(ContentKey(7));
    let second = store.open(ContentKey(7));

    assert!(Arc::ptr_eq(&first, &second));
}

#[test]
fn the_cache_evicts_the_least_recently_used_storyboards_over_budget() {
    let directory = tempfile::tempdir().unwrap();
    let store = StoryboardStore::new(directory.path().to_owned(), 64 * 1024);
    let filler = noise(64, 64);

    for key in 1..=6_u64 {
        let storyboard = store.open(ContentKey(key));

        wait_until_restored(&storyboard);
        for index in 0..4 {
            storyboard.record(secs(index), secs(index), Some(filler.clone()));
        }
        thread::sleep(Duration::from_millis(20));
    }

    let newest = store.open(ContentKey(6));

    wait_until_restored(&newest);
    thread::sleep(Duration::from_millis(100));

    let remaining: u64 = fs::read_dir(directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().metadata().unwrap().len())
        .sum();
    let first = directory.path().join(format!("{:016x}.{EXTENSION}", 1_u64));

    assert!(filler.len() > 4 * 1024);
    assert!(remaining <= 64 * 1024);
    assert!(!first.exists());
    assert_eq!(newest.len(), 4);
}

#[test]
fn previews_keep_the_picture_shape_inside_the_box() {
    assert_eq!(preview_size(1920, 1080), (320, 180));
    assert_eq!(preview_size(1920, 800), (320, 134));
    assert_eq!(preview_size(1440, 1080), (320, 240));
    assert_eq!(preview_size(1080, 1920), (136, 240));
    assert_eq!(preview_size(0, 0), (320, 180));
}

fn bif(separation_ms: u32, frames: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let table = 64 + (frames.len() + 1) * 8;
    let mut bytes = vec![0x89, 0x42, 0x49, 0x46, 0x0d, 0x0a, 0x1a, 0x0a];
    let mut offset = table;

    bytes.extend_from_slice(&0_u32.to_le_bytes());
    bytes.extend_from_slice(&(frames.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&separation_ms.to_le_bytes());
    bytes.resize(64, 0);
    for (timestamp, jpeg) in frames {
        bytes.extend_from_slice(&timestamp.to_le_bytes());
        bytes.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += jpeg.len();
    }
    bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    bytes.extend_from_slice(&(offset as u32).to_le_bytes());
    for (_, jpeg) in frames {
        bytes.extend_from_slice(jpeg);
    }
    bytes
}

fn tint(frame: &PreviewFrame) -> u8 {
    frame.image.pixels[0]
}

#[test]
fn a_bif_index_keeps_its_frames_and_timestamps() {
    let frames: Vec<_> = (0..4)
        .map(|index| (index * 10, swatch(40 + index as u8 * 50, 16, 9)))
        .collect();

    let index = bif_index(&bif(1000, &frames)).unwrap();

    assert_eq!(index.spacing, secs(10));
    assert_eq!(
        index.frames.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
        [secs(0), secs(10), secs(20), secs(30)]
    );
    assert_eq!(index.frames[2].1, frames[2].1);
}

#[test]
fn a_dense_bif_index_is_thinned_to_the_plan() {
    let jpeg = swatch(70, 8, 8);
    let frames: Vec<_> = (0..3600).map(|index| (index, jpeg.clone())).collect();

    let index = bif_index(&bif(2000, &frames)).unwrap();

    assert_eq!(index.spacing, secs(10));
    assert_eq!(index.frames.len(), 720);
    assert_eq!(index.frames[1].0, secs(10));
}

#[test]
fn malformed_bif_files_are_rejected() {
    let valid = bif(1000, &[(0, swatch(10, 8, 8))]);
    let mut wrong_version = valid.clone();
    let mut out_of_range = valid.clone();

    wrong_version[8] = 2;
    out_of_range[76..80].copy_from_slice(&u32::MAX.to_le_bytes());

    assert_eq!(bif_index(b"not a bif"), Err(IndexError::NotBif));
    assert_eq!(
        bif_index(&wrong_version),
        Err(IndexError::UnsupportedBifVersion(2))
    );
    assert_eq!(
        bif_index(&valid[..70]),
        Err(IndexError::TruncatedBif {
            needed: 80,
            length: 70
        })
    );
    assert_eq!(
        bif_index(&out_of_range),
        Err(IndexError::BifFrameOutOfRange { frame: 0 })
    );
}

#[test]
fn tile_sheets_are_cut_into_frames_in_reading_order() {
    let (width, height) = (32, 18);

    let sheet = |values: [u8; 4]| {
        let pixels = (0..height * 2)
            .flat_map(|y| {
                (0..width * 2).flat_map(move |x| {
                    let value = values[(y / height * 2 + x / width) as usize];

                    [value, value, value, 255]
                })
            })
            .collect();

        encode_jpeg(&RgbaFrame {
            width: width * 2,
            height: height * 2,
            pixels,
        })
        .unwrap()
    };
    let layout = TileLayout {
        interval: secs(10),
        width,
        height,
        columns: 2,
        rows: 2,
        count: 6,
    };

    let index = tile_index(
        &[sheet([20, 60, 100, 140]), sheet([180, 220, 0, 0])],
        layout,
    )
    .unwrap();
    let storyboard = Storyboard::in_memory(ContentKey(9));

    storyboard.set_duration(secs(60));
    storyboard.add_index(index);

    let tints: Vec<_> = (0..6)
        .map(|tile| tint(&storyboard.frame_near(secs(tile * 10)).unwrap()))
        .collect();

    assert_eq!(storyboard.len(), 6);
    assert!(storyboard.is_indexed());
    assert_eq!(storyboard.next_shot(), None);
    assert!(
        tints
            .iter()
            .zip([20, 60, 100, 140, 180, 220])
            .all(|(tint, expected)| tint.abs_diff(expected) <= 6),
        "{tints:?}"
    );
}

#[test]
fn tile_layouts_that_do_not_fit_their_sheets_are_rejected() {
    let layout = TileLayout {
        interval: secs(10),
        width: 64,
        height: 36,
        columns: 2,
        rows: 2,
        count: 4,
    };

    assert_eq!(
        tile_index(&[swatch(50, 64, 36)], layout),
        Err(IndexError::SheetTooSmall {
            sheet: 0,
            tile: 1,
            width: 64,
            height: 36
        })
    );
    assert_eq!(
        tile_index(&[b"junk".to_vec()], layout),
        Err(IndexError::UndecodableSheet { sheet: 0 })
    );
    assert_eq!(
        tile_index(
            &[],
            TileLayout {
                columns: 0,
                ..layout
            }
        ),
        Err(IndexError::EmptyLayout)
    );
}

#[test]
fn an_indexed_storyboard_is_remembered_with_its_spacing() {
    let directory = tempfile::tempdir().unwrap();
    let store = StoryboardStore::new(directory.path().to_owned(), DEFAULT_BUDGET);
    let content = ContentKey(0x1d);

    {
        let storyboard = store.open(content);

        wait_until_restored(&storyboard);
        storyboard.add_index(ServerIndex {
            spacing: secs(10),
            frames: (0..12)
                .map(|index| (secs(index * 10), swatch(30, 8, 8)))
                .collect(),
        });
    }

    let reopened = store.open(content);

    wait_until_restored(&reopened);
    reopened.set_duration(secs(120));

    assert!(reopened.is_indexed());
    assert_eq!(reopened.len(), 12);
    assert_eq!(reopened.plan().unwrap().interval(), secs(10));
    assert_eq!(reopened.next_shot(), None);
}

#[test]
fn the_hover_preview_never_reuses_a_distant_still() {
    let board = Storyboard::in_memory(ContentKey::from_identity("sparse"));

    board.set_duration(secs(120));
    board.record(secs(4), secs(4), Some(swatch(40, 4, 4)));

    assert_eq!(board.hover_frame(secs(5)).unwrap().at, secs(4));
    assert!(board.hover_frame(secs(96)).is_none());

    board.record(secs(96), secs(96), Some(swatch(210, 4, 4)));

    assert_eq!(board.hover_frame(secs(96)).unwrap().at, secs(96));
}

#[test]
fn a_keyframe_covers_its_surroundings_and_a_hover_away_from_it_asks_for_the_exact_frame() {
    let storyboard = Storyboard::in_memory(ContentKey::from_identity("keyframes"));

    storyboard.set_sweep(Sweep::Keyframes);
    storyboard.set_duration(secs(16));
    storyboard.record(secs(9), secs(4), Some(swatch(40, 16, 9)));

    let remaining: Vec<u32> = std::iter::from_fn(|| {
        let shot = storyboard.next_shot()?;

        storyboard.record(shot.target, shot.target, Some(swatch(20, 16, 9)));

        assert!(!shot.exact);
        Some(shot.slot)
    })
    .collect();

    storyboard.focus(secs(9));

    let shot = storyboard.next_shot().unwrap();

    assert_eq!(remaining, [0, 1]);
    assert_eq!(storyboard.status(), StoryboardStatus::Complete);
    assert_eq!((shot.slot, shot.exact, shot.hovered), (4, true, true));

    storyboard.record(shot.target, shot.target, Some(swatch(60, 16, 9)));

    assert_eq!(storyboard.next_shot(), None);
}

#[test]
fn a_hover_shortens_the_wait_of_a_resting_source() {
    let storyboard = Storyboard::in_memory(ContentKey::from_identity("resting"));

    storyboard.set_duration(secs(100));
    storyboard.back_off(secs(300));

    let soon = Instant::now() + HOVERED_RETRY_AFTER + secs(1);

    assert_eq!(storyboard.state.lock().next(soon), None);

    storyboard.state.lock().focus = Some((60_000, soon));

    let shot = storyboard.state.lock().next(soon).unwrap();

    assert!(shot.hovered);
    assert_eq!(shot.slot, 30);
}

#[test]
fn a_hover_overtakes_background_work_and_the_slot_returns_later() {
    let storyboard = Storyboard::in_memory(ContentKey::from_identity("overtaken"));

    storyboard.set_duration(secs(100));

    let background = storyboard.next_shot().unwrap();

    assert!(!storyboard.is_superseded(background));

    storyboard.focus(secs(61));

    let hovered = storyboard.next_shot().unwrap();

    assert!(storyboard.is_superseded(background));
    assert!(!storyboard.is_superseded(hovered));

    storyboard.focus(secs(65));

    assert!(!storyboard.is_superseded(hovered));

    storyboard.focus(secs(5));

    assert!(storyboard.is_superseded(hovered));

    storyboard.put_back(background);
    storyboard.state.lock().focus = None;

    assert_eq!(storyboard.next_shot().unwrap().slot, background.slot);
}

#[test]
fn widely_spaced_server_pictures_leave_no_gap() {
    let storyboard = Storyboard::in_memory(ContentKey::from_identity("wide"));

    storyboard.set_duration(secs(120));
    storyboard.add_index(ServerIndex {
        spacing: secs(30),
        frames: vec![
            (secs(0), swatch(10, 16, 9)),
            (secs(30), swatch(20, 16, 9)),
            (secs(60), swatch(30, 16, 9)),
            (secs(90), swatch(40, 16, 9)),
        ],
    });

    for second in 0..120 {
        assert!(
            storyboard.hover_frame(secs(second)).is_some(),
            "at {second} s"
        );
    }
}
