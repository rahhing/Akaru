use std::{path::PathBuf, sync::OnceLock};

use satra_player::contract::{Clips, HeadlessHarness, cases, generate_clips};

fn clips() -> &'static Clips {
    static CLIPS: OnceLock<Clips> = OnceLock::new();
    CLIPS.get_or_init(|| {
        let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("satra-player-clips");
        generate_clips(&directory).expect("ffmpeg generates the contract clips")
    })
}

fn run_case(name: &str) {
    let case = cases()
        .into_iter()
        .find(|case| case.name == name)
        .expect("contract case exists");

    let result = (case.run)(&HeadlessHarness, clips());

    if let Err(failure) = result {
        panic!("{name}: {failure}");
    }
}

macro_rules! contract_tests {
    ($($name:ident),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                run_case(stringify!($name));
            }
        )*

        #[test]
        fn every_case_has_a_test() {
            let covered = [$(stringify!($name)),*];

            let missing: Vec<&str> = cases().iter().map(|case| case.name).filter(|name| !covered.contains(name)).collect();

            assert!(missing.is_empty(), "{missing:?}");
        }
    };
}

contract_tests!(
    opens_and_reports_metadata,
    pause_resume_and_progress,
    exact_seek_lands,
    tracks_switch_and_auto_select,
    chapters_navigate,
    markers_skip,
    end_of_file_keeps_the_session,
    failed_open_logs_before_end_file,
    speed_and_volume,
    load_replaces_in_place,
    sessions_are_independent,
    drop_while_loading_is_prompt,
    screenshot_writes_a_jpeg_frame,
);
