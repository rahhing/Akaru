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

#[cfg(target_os = "linux")]
mod shaders {
    use std::{
        ffi::c_void,
        path::Path,
        ptr, thread,
        time::{Duration, Instant},
    };

    use khronos_egl as egl;
    use satra_player::{
        GlRenderOptions, GlTarget, MediaSource, PlaybackPhase, PlayerCommand, PlayerEvent,
        StartupProfile,
        contract::{ContractHarness, Probe},
        events::LogSeverity,
        profile::{AudioOutput, HardwareDecoding, LogLevel},
        shaders::BuiltinShaderPreset,
    };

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
