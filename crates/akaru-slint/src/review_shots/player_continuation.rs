//! A real local clip stands in for the resolved source. No provider, real
//! account, torrent session, or network access is required.
use super::*;
use crate::{
    StreamingData,
    navigation::{PlayRequest, StreamingPlay},
    playback,
    router::Video,
};
use akaru_app::{
    AniListId, EpisodeCard, EpisodeRef, TitleKey,
    streaming::{StreamSelection, StreamingSource},
};

fn episode(key: &TitleKey, number: u32) -> EpisodeCard {
    EpisodeCard {
        title_key: key.clone(),
        reference: EpisodeRef::Main { number },
        season: None,
        title: format!("Fixture {number}"),
        overview: String::new(),
        thumbnail: None,
        duration: None,
        availability: Vec::new(),
    }
}

#[test]
fn next_uses_the_discover_episode_not_a_server_copy_or_another_source() {
    // Slint's dispatcher is process-global. Keep this test's event queue
    // isolated from other session tests.
    const CHILD: &str = "AKARU_STREAM_CONTINUATION_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "screenshot::review_shots::player_continuation::next_uses_the_discover_episode_not_a_server_copy_or_another_source",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        return;
    }
    let options =
        Options::parse(["--offline".into(), "--size".into(), "1024x640".into()].into_iter())
            .unwrap();
    let (pump, ui) = setup(&options).unwrap();
    let session = crate::start_session(&ui, &options, Video::Still).unwrap();
    let wait = |name: &str, ready: &dyn Fn() -> bool| {
        let start = Instant::now();
        loop {
            pump.step();
            if ready() {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "Timed out: {name}"
            );
            std::thread::sleep(Duration::from_millis(12));
        }
    };
    session.router.start(Page::Discover);
    session.shell.install_catalog(crate::catalog::synthetic());
    ui.global::<ShellLayout>().set_reduced_motion(true);
    pump.step();
    let id = ui.get_trending().row_data(1).unwrap().id;
    let key = TitleKey::AniList(AniListId::new(id as u32));
    let page = Page::Title(key.clone());
    ui.invoke_open_title(id);
    let title = ui.global::<TitleData>();
    let browser = ui.global::<StreamingData>();
    wait("Discover title", &|| {
        session.router.current() == page && title.get_episodes().row_count() >= 5
    });
    // Only the UI demo shortcut is disabled; the app still has a temporary
    // synthetic catalog and no installed source providers.
    session.router.context().offline.set(false);
    let clip = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/local-library/Orbit of Ash - 01 [360p H264].mp4");
    let video = ui.global::<VideoData>();
    let other = TitleKey::AniList(AniListId::new(999_999_999));
    let invalid = tempfile::NamedTempFile::new().unwrap();
    for (source, automatic, tab, broken) in [
        (StreamingSource::Torrent, false, 2, false),
        (StreamingSource::Debrid, false, 3, false),
        (StreamingSource::Online, true, 1, false),
        (StreamingSource::Online, true, 1, true),
    ] {
        let current = episode(&key, 4);
        let episodes: akaru_app::Vector<_> = [
            episode(&other, 5),
            episode(&key, 6),
            current.clone(),
            episode(&key, 5),
        ]
        .into_iter()
        .collect();
        let mut prepared = session
            .runtime
            .block_on(playback::prepare(
                &session.app,
                PlayRequest::Local(clip.clone()),
                None,
            ))
            .unwrap();
        if broken {
            // The source is initially accepted but the decoder cannot open it.
            prepared.parts[0].source = MediaSource::new(invalid.path().to_str().unwrap());
        }
        prepared.local = None;
        prepared.tracking = None;
        prepared.streaming = Some(Box::new(playback::stream_fixture(
            &session.app,
            current.clone(),
            episodes.clone(),
            source,
            automatic,
        )));
        let item = &prepared.streaming.as_ref().unwrap().item;
        let next = item.next_episode().unwrap();
        assert_eq!(next.episode, episode(&key, 5));
        assert_eq!(next.target.episode, EpisodeRef::Main { number: 5 });
        assert_eq!(next.target.source, source);
        assert_eq!(next.requires_choice(), !automatic);
        assert!(next.next_episode().unwrap().next_episode().is_none());
        session.router.open_prepared(
            PlayRequest::Streaming {
                episode: Box::new(current),
                series: "Fixture".into(),
                selection: StreamingPlay::new(StreamSelection::Automatic(source), episodes),
            },
            prepared,
        );
        assert!(matches!(session.router.current(), Page::Player(_)));
        assert!(video.get_can_advance());
        if !automatic {
            wait("local clip ready", &|| {
                video.get_status().is_empty() && video.get_can_seek()
            });
            video.invoke_seek_to(0.94);
            wait("manual Up Next", &|| video.get_up_next() == "Episode 5");
            assert!(video.get_next_choose_source());
            assert_eq!(video.get_countdown(), 0);
            assert!(!title.get_source_drawer());
        }
        let expected = if broken {
            let failure = ui.global::<crate::PlaybackFailure>();
            wait("decoder failure", &|| failure.get_visible());
            assert!(failure.get_choose_source());
            assert!(
                !failure
                    .get_advice()
                    .contains(invalid.path().to_str().unwrap())
            );
            failure.invoke_retry();
            4
        } else {
            video.invoke_play_next();
            5
        };
        wait("exact episode picker", &|| {
            session.router.current() == page
                && title.get_source_drawer()
                && browser.get_episode_number() == expected
        });
        assert_eq!(browser.get_tab(), tab);
        assert!(!ui.global::<crate::PlaybackFailure>().get_visible());
        browser.invoke_close_browser();
        pump.step();
    }
    assert!(session.router.back());
    wait("no duplicate title", &|| {
        session.router.current() == Page::Discover
    });
}
