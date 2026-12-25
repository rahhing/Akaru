use std::{path::PathBuf, sync::OnceLock};

use akaru_player::contract::{Clips, HeadlessHarness, cases, generate_clips};

fn clips() -> &'static Clips {
    static CLIPS: OnceLock<Clips> = OnceLock::new();
    CLIPS.get_or_init(|| {
        let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("akaru-player-clips");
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

#[cfg(target_os = "linux")]
mod shaders {
    use std::{
        ffi::c_void,
        path::Path,
        ptr, thread,
        time::{Duration, Instant},
    };

    use akaru_player::{
        GlRenderOptions, GlTarget, MediaSource, PlaybackPhase, PlayerCommand, PlayerEvent,
        StartupProfile,
        contract::{ContractHarness, Probe},
        events::LogSeverity,
        profile::{AudioOutput, HardwareDecoding, LogLevel},
        shaders::BuiltinShaderPreset,
    };
    use khronos_egl as egl;

    const EGL_PLATFORM_SURFACELESS_MESA: egl::Enum = 0x31dd;
    const SIZE: i32 = 1280;

    struct ShaderHarness;

    impl ContractHarness for ShaderHarness {
        fn name(&self) -> &'static str {
            "surfaceless OpenGL"
        }

        fn profile(&self) -> StartupProfile {
            let mut profile = StartupProfile::render_api();

            profile.audio_output = AudioOutput::Null;
            profile.hardware_decoding = HardwareDecoding::Off;
            profile.log_level = LogLevel::Verbose;
            profile.start_paused = true;

            profile
        }
    }

    #[test]
    fn shader_preset_loads_and_compiles_in_mpv() {
        let api = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required() }.unwrap();
        let display = unsafe {
            api.get_platform_display(
                EGL_PLATFORM_SURFACELESS_MESA,
                ptr::null_mut(),
                &[egl::ATTRIB_NONE],
            )
        }
        .unwrap();

        api.initialize(display).unwrap();
        api.bind_api(egl::OPENGL_API).unwrap();

        let config = api
            .choose_first_config(
                display,
                &[
                    egl::SURFACE_TYPE,
                    egl::PBUFFER_BIT,
                    egl::RENDERABLE_TYPE,
                    egl::OPENGL_BIT,
                    egl::RED_SIZE,
                    8,
                    egl::GREEN_SIZE,
                    8,
                    egl::BLUE_SIZE,
                    8,
                    egl::NONE,
                ],
            )
            .unwrap()
            .unwrap();
        let context = api
            .create_context(
                display,
                config,
                None,
                &[
                    egl::CONTEXT_MAJOR_VERSION,
                    4,
                    egl::CONTEXT_MINOR_VERSION,
                    3,
                    egl::CONTEXT_OPENGL_PROFILE_MASK,
                    egl::CONTEXT_OPENGL_CORE_PROFILE_BIT,
                    egl::NONE,
                ],
            )
            .unwrap();
        let surface = api
            .create_pbuffer_surface(
                display,
                config,
                &[egl::WIDTH, SIZE, egl::HEIGHT, SIZE, egl::NONE],
            )
            .unwrap();

        api.make_current(display, Some(surface), Some(surface), Some(context))
            .unwrap();

        let probe = Probe::start(&ShaderHarness, |config| config).unwrap();
        let render = probe
            .session
            .render_source()
            .create_gl(
                &|name| {
                    api.get_proc_address(name.to_str().unwrap())
                        .map_or(ptr::null(), |proc| proc as *const c_void)
                },
                GlRenderOptions::default(),
            )
            .unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/local-library/Orbit of Ash - 01 [360p H264].mp4");
        let cache = tempfile::tempdir().unwrap();
        let preset = BuiltinShaderPreset::from_id("anime4k_fast_modeBB")
            .unwrap()
            .materialize_in(cache.path())
            .unwrap()
            .unwrap();

        let apply = probe
            .session
            .send(PlayerCommand::ApplyShaderPreset(Some(preset.clone())));
        let load = probe
            .session
            .load(MediaSource::new(fixture.to_str().unwrap()));
        let target = GlTarget {
            framebuffer: 0,
            width: SIZE,
            height: SIZE,
            flip_y: true,
        };
        let deadline = Instant::now() + Duration::from_secs(10);

        apply.wait(Duration::from_secs(5)).unwrap();
        load.wait(Duration::from_secs(5)).unwrap();

        let gl_read_pixels = api.get_proc_address("glReadPixels").unwrap();
        let gl_read_pixels: unsafe extern "system" fn(i32, i32, i32, i32, u32, u32, *mut c_void) =
            unsafe { std::mem::transmute(gl_read_pixels) };
        let draw = || {
            render.render(target).unwrap();
            render.report_swap();

            let mut pixels = vec![0_u8; (SIZE * SIZE * 4) as usize];
            let rgba = 0x1908;
            let unsigned_byte = 0x1401;

            unsafe {
                gl_read_pixels(
                    0,
                    0,
                    SIZE,
                    SIZE,
                    rgba,
                    unsigned_byte,
                    pixels.as_mut_ptr().cast(),
                )
            };
            pixels
        };

        while !render.update().new_frame || probe.session.snapshot().phase != PlaybackPhase::Ready {
            assert!(
                Instant::now() < deadline,
                "{:?}",
                probe.events.try_iter().collect::<Vec<_>>()
            );

            thread::sleep(Duration::from_millis(5));
        }

        probe.expect_shader_chain(&preset.shaders).unwrap();

        let shaded = draw();

        probe.run(PlayerCommand::ApplyShaderPreset(None)).unwrap();
        probe.expect_shader_chain(&[]).unwrap();

        let deadline = Instant::now() + Duration::from_secs(10);

        while !render.update().new_frame {
            assert!(
                Instant::now() < deadline,
                "mpv did not redraw after clearing the shader"
            );

            thread::sleep(Duration::from_millis(5));
        }

        let plain = draw();

        assert!(shaded != plain, "Anime4K did not change the rendered frame");

        let errors = probe.events.try_iter().filter(|event| matches!(
            event,
            PlayerEvent::Log { severity, text, .. }
            if *severity <= LogSeverity::Error || (*severity == LogSeverity::Warn && text.to_ascii_lowercase().contains("shader"))
        )).collect::<Vec<_>>();

        assert!(errors.is_empty(), "{errors:?}");

        drop(render);
        drop(probe);

        api.make_current(display, None, None, None).unwrap();
        api.destroy_surface(display, surface).unwrap();
        api.destroy_context(display, context).unwrap();
        api.terminate(display).unwrap();
    }
}

#[test]
fn silence_that_is_asked_for_is_never_taken_for_a_lost_output() {
    use std::time::Duration;

    use akaru_player::{MediaSource, PlayerEvent, contract::Probe};

    let media = MediaSource::new(clips().chaptered.to_string_lossy().as_ref());
    let probe = Probe::open(&HeadlessHarness, media).unwrap();

    probe
        .wait_for("two seconds of the film", |snapshot| {
            snapshot.position > Duration::from_secs(2)
        })
        .unwrap();

    let losses: Vec<_> = probe
        .events
        .try_iter()
        .filter(|event| {
            matches!(
                event,
                PlayerEvent::AudioOutputFellBack | PlayerEvent::AudioReloadIssued { .. }
            )
        })
        .collect();

    assert!(losses.is_empty(), "{losses:?}");
}

#[test]
fn audio_playlist_advances_across_tracks_in_one_session() {
    use std::time::Duration;

    use akaru_player::{
        LoadMode, MediaSource, PlaybackPhase, PlayerCommand, PlayerEvent, StartupProfile,
        contract::Probe, mpv::EndFileReason, profile::AudioOutput,
    };

    let media = clips().chaptered.to_string_lossy();
    let probe = Probe::start(&HeadlessHarness, |mut config| {
        let mut profile = StartupProfile::audio_only().with_option("keep-open", "no");

        profile.audio_output = AudioOutput::Null;
        config.profile = profile;

        config
    })
    .unwrap();
    let initial = MediaSource::new(media.as_ref()).starting_at(Duration::from_secs(8));
    let second = MediaSource::new(media.as_ref());
    let timeout = Duration::from_secs(5);

    probe.session.load(initial).wait(timeout).unwrap();

    let before = probe
        .wait_for("first audio file", |snapshot| {
            snapshot.phase == PlaybackPhase::Ready
        })
        .unwrap();
    let first = before.playlist_entry_id.unwrap();

    probe
        .session
        .send(PlayerCommand::Load {
            media: second,
            mode: LoadMode::AppendPlay,
        })
        .wait(timeout)
        .unwrap();

    let after_append = probe.session.snapshot();

    assert_eq!(after_append.phase, PlaybackPhase::Ready);
    assert_eq!(after_append.playlist_entry_id, Some(first));

    let transition = probe.wait_event("natural transition", |event| {
        matches!(event, PlayerEvent::FileStarted { playlist_entry_id } if *playlist_entry_id != first)
    }).unwrap();
    let after = probe
        .wait_for("second audio file", |snapshot| {
            snapshot.phase == PlaybackPhase::Ready && snapshot.playlist_entry_id != Some(first)
        })
        .unwrap();

    assert!(
        transition
            .iter()
            .any(|event| matches!(event, PlayerEvent::EndOfFile {
        reason: EndFileReason::Eof, playlist_entry_id, ..
    } if *playlist_entry_id == first))
    );
    assert_eq!(after.session, before.session);
    assert!(after.position < Duration::from_secs(3));
    assert_eq!(
        probe.session.property("gapless-audio").unwrap().as_str(),
        Some("weak")
    );
}
