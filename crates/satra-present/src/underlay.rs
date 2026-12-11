use std::{
    cell::RefCell,
    ffi::{CStr, c_void},
    num::NonZeroU32,
    ptr::NonNull,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use glow::HasContext;
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use satra_player::{GlRenderContext, GlRenderOptions, GlTarget, PlayerError, RenderSource};
use slint::{ComponentHandle, GraphicsAPI, RenderingState, SetRenderingNotifierError, Window};

use crate::{
    frost::{FrostFrame, FrostPass, FrostRegion},
    host::{PresentationPath, PresenterStatistics},
    presenter::{FrameHook, ReadyHook, redraw_callback},
};

#[derive(Debug, thiserror::Error)]
pub enum UnderlayError {
    #[error("the window's renderer does not support rendering notifiers")]
    NotifierUnsupported,
    #[error("the window already has a rendering notifier")]
    NotifierTaken,
    #[error("creating the mpv render context failed: {0}")]
    RenderContext(PlayerError),
}

impl From<SetRenderingNotifierError> for UnderlayError {
    fn from(error: SetRenderingNotifierError) -> Self {
        match error {
            SetRenderingNotifierError::AlreadySet => Self::NotifierTaken,
            _ => Self::NotifierUnsupported,
        }
    }
}

const SOFTWARE_RENDERERS: [&str; 3] = ["llvmpipe", "softpipe", "software"];
const FEMTOVG_TARGETS_ARE_BOTTOM_UP: bool = true;
const FROST_TEXTURE_UNITS: [u32; 2] = [glow::TEXTURE0, glow::TEXTURE1];

type RedrawRequest = Arc<dyn Fn() + Send + Sync>;

struct SavedGlState {
    draw_framebuffer: i32,
    read_framebuffer: i32,
    viewport: [i32; 4],
    program: i32,
    vertex_array: i32,
    array_buffer: i32,
    active_texture: i32,
    texture_2d: i32,
    frost_textures: Option<[i32; 2]>,
    unpack_alignment: i32,
    blend: bool,
    scissor: bool,
    stencil: bool,
    depth: bool,
    cull: bool,
}

fn name<T>(value: i32, wrap: impl FnOnce(NonZeroU32) -> T) -> Option<T> {
    u32::try_from(value)
        .ok()
        .and_then(NonZeroU32::new)
        .map(wrap)
}

impl SavedGlState {
    unsafe fn capture(gl: &glow::Context, frost: bool) -> Self {
        let mut viewport = [0; 4];

        unsafe {
            let active_texture = gl.get_parameter_i32(glow::ACTIVE_TEXTURE);
            let texture_2d = gl.get_parameter_i32(glow::TEXTURE_BINDING_2D);
            let frost_textures = frost.then(|| {
                let bindings = FROST_TEXTURE_UNITS.map(|unit| {
                    gl.active_texture(unit);
                    gl.get_parameter_i32(glow::TEXTURE_BINDING_2D)
                });

                gl.active_texture(active_texture as u32);
                bindings
            });

            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
            Self {
                draw_framebuffer: gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING),
                read_framebuffer: gl.get_parameter_i32(glow::READ_FRAMEBUFFER_BINDING),
                viewport,
                program: gl.get_parameter_i32(glow::CURRENT_PROGRAM),
                vertex_array: gl.get_parameter_i32(glow::VERTEX_ARRAY_BINDING),
                array_buffer: gl.get_parameter_i32(glow::ARRAY_BUFFER_BINDING),
                active_texture,
                texture_2d,
                frost_textures,
                unpack_alignment: gl.get_parameter_i32(glow::UNPACK_ALIGNMENT),
                blend: gl.is_enabled(glow::BLEND),
                scissor: gl.is_enabled(glow::SCISSOR_TEST),
                stencil: gl.is_enabled(glow::STENCIL_TEST),
                depth: gl.is_enabled(glow::DEPTH_TEST),
                cull: gl.is_enabled(glow::CULL_FACE),
            }
        }
    }

    unsafe fn restore(&self, gl: &glow::Context) {
        let toggle = |capability: u32, enabled: bool| unsafe {
            if enabled {
                gl.enable(capability)
            } else {
                gl.disable(capability)
            }
        };

        unsafe {
            gl.bind_framebuffer(
                glow::DRAW_FRAMEBUFFER,
                name(self.draw_framebuffer, glow::NativeFramebuffer),
            );
            gl.bind_framebuffer(
                glow::READ_FRAMEBUFFER,
                name(self.read_framebuffer, glow::NativeFramebuffer),
            );
            gl.viewport(
                self.viewport[0],
                self.viewport[1],
                self.viewport[2],
                self.viewport[3],
            );
            gl.use_program(name(self.program, glow::NativeProgram));
            gl.bind_vertex_array(name(self.vertex_array, glow::NativeVertexArray));
            gl.bind_buffer(
                glow::ARRAY_BUFFER,
                name(self.array_buffer, glow::NativeBuffer),
            );
            if let Some(bindings) = self.frost_textures {
                for (unit, binding) in FROST_TEXTURE_UNITS.into_iter().zip(bindings) {
                    gl.active_texture(unit);
                    gl.bind_texture(glow::TEXTURE_2D, name(binding, glow::NativeTexture));
                }
            }
            gl.active_texture(u32::try_from(self.active_texture).unwrap_or(glow::TEXTURE0));
            gl.bind_texture(glow::TEXTURE_2D, name(self.texture_2d, glow::NativeTexture));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, self.unpack_alignment);
        }
        toggle(glow::BLEND, self.blend);
        toggle(glow::SCISSOR_TEST, self.scissor);
        toggle(glow::STENCIL_TEST, self.stencil);
        toggle(glow::DEPTH_TEST, self.depth);
        toggle(glow::CULL_FACE, self.cull);
    }
}

struct UnderlayState {
    source: RenderSource,
    wayland_display: Option<usize>,
    redraw: RedrawRequest,
    render: Option<GlRenderContext>,
    gl: Option<Rc<glow::Context>>,
    frost: FrostPass,
    frost_regions: Option<Arc<[FrostRegion]>>,
    statistics: PresenterStatistics,
    redraw_requests: Arc<AtomicU64>,
    ready_hooks: Vec<ReadyHook>,
    frame_hooks: Vec<FrameHook>,
    failure: Option<UnderlayError>,
    rendered: bool,
    rendered_new_frame: bool,
    first_video_frame: Option<Instant>,
    detached: bool,
    hidden: bool,
    renderer_name: Option<String>,
}

impl UnderlayState {
    fn setup(&mut self, get_proc_address: &dyn Fn(&CStr) -> *const c_void) -> Vec<ReadyHook> {
        if self.render.is_some() || self.failure.is_some() {
            return Vec::new();
        }

        let gl = unsafe { glow::Context::from_loader_function_cstr(|name| get_proc_address(name)) };
        let renderer = unsafe { gl.get_parameter_string(glow::RENDERER) };
        let software = SOFTWARE_RENDERERS
            .iter()
            .any(|marker| renderer.to_ascii_lowercase().contains(marker));
        let wayland_display = if software {
            None
        } else {
            self.wayland_display
                .and_then(|address| NonNull::new(address as *mut c_void))
        };
        let options = GlRenderOptions {
            block_for_target_time: false,
            wayland_display,
        };

        match self.source.create_gl(get_proc_address, options) {
            Ok(mut render) => {
                let redraw = Arc::clone(&self.redraw);
                let requests = Arc::clone(&self.redraw_requests);

                render.set_update_callback(move || {
                    requests.fetch_add(1, Ordering::Relaxed);
                    redraw();
                });
                self.render = Some(render);
                self.gl = Some(Rc::new(gl));
                self.renderer_name = Some(renderer);
                std::mem::take(&mut self.ready_hooks)
            }
            Err(error) => {
                self.failure = Some(UnderlayError::RenderContext(error));
                Vec::new()
            }
        }
    }

    fn prepare(&mut self, get_proc_address: &dyn Fn(&CStr) -> *const c_void) -> Vec<ReadyHook> {
        self.rendered = false;
        self.rendered_new_frame = false;
        if self.detached {
            self.teardown();
            return Vec::new();
        }
        self.setup(get_proc_address)
    }

    fn render_video(&mut self) {
        if self.detached || self.hidden {
            return;
        }

        let (Some(render), Some(gl)) = (&self.render, &self.gl) else {
            return;
        };

        let started = Instant::now();
        let saved = unsafe { SavedGlState::capture(gl, self.frost_regions.is_some()) };
        let target = GlTarget {
            framebuffer: saved.draw_framebuffer,
            width: saved.viewport[2],
            height: saved.viewport[3],
            flip_y: FEMTOVG_TARGETS_ARE_BOTTOM_UP,
        };
        let update = render.update();
        let new_frame = update.new_frame
            && render
                .next_frame()
                .is_some_and(|frame| !frame.redraw && !frame.repeat);
        let result = render.render(target);

        if result.is_ok()
            && let Some(regions) = &self.frost_regions
        {
            self.frost.draw(
                gl,
                FrostFrame {
                    framebuffer: name(target.framebuffer, glow::NativeFramebuffer),
                    size: [target.width, target.height],
                    origin: [0.0, 0.0],
                    format: glow::RGBA8,
                },
                regions,
            );
        }

        unsafe { saved.restore(gl) };

        self.statistics.ui_frames += 1;
        match result {
            Ok(()) => {
                self.rendered = true;
                self.rendered_new_frame = new_frame;
            }
            Err(_) => self.statistics.render_failures += 1,
        }
        self.statistics.slowest_render = self.statistics.slowest_render.max(started.elapsed());
    }

    fn after_rendering(&mut self) {
        if self.rendered
            && let Some(render) = &self.render
        {
            render.report_swap();
            if self.rendered_new_frame {
                self.statistics.video_frames += 1;
                self.first_video_frame.get_or_insert_with(Instant::now);
            }
        }
    }

    fn teardown(&mut self) {
        self.frost = FrostPass::default();
        self.render = None;
        self.gl = None;
    }
}

fn run_ready_hooks(hooks: Vec<ReadyHook>) {
    for hook in hooks {
        hook();
    }
}

fn run_frame_hooks(state: &RefCell<UnderlayState>) {
    let mut hooks = std::mem::take(&mut state.borrow_mut().frame_hooks);

    for hook in &mut hooks {
        hook();
    }

    let mut state = state.borrow_mut();
    if !state.detached {
        let added = std::mem::replace(&mut state.frame_hooks, hooks);

        state.frame_hooks.extend(added);
    }
}

pub struct GlUnderlayPresenter {
    state: Rc<RefCell<UnderlayState>>,
}

impl GlUnderlayPresenter {
    pub fn attach(
        window: &Window,
        source: RenderSource,
        redraw: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, UnderlayError> {
        let wayland_display = match window
            .window_handle()
            .display_handle()
            .map(|handle| handle.as_raw())
        {
            Ok(RawDisplayHandle::Wayland(handle)) => Some(handle.display.as_ptr() as usize),
            _ => None,
        };
        let state = Rc::new(RefCell::new(UnderlayState {
            source,
            wayland_display,
            redraw: Arc::new(redraw),
            render: None,
            gl: None,
            frost: FrostPass::default(),
            frost_regions: None,
            statistics: PresenterStatistics::default(),
            redraw_requests: Arc::new(AtomicU64::new(0)),
            ready_hooks: Vec::new(),
            frame_hooks: Vec::new(),
            failure: None,
            rendered: false,
            rendered_new_frame: false,
            first_video_frame: None,
            detached: false,
            hidden: false,
            renderer_name: None,
        }));

        let notifier_state = Rc::clone(&state);

        window.set_rendering_notifier(move |rendering, api| {
            let GraphicsAPI::NativeOpenGL { get_proc_address } = api else {
                return;
            };
            match rendering {
                RenderingState::RenderingSetup => {
                    let ready = notifier_state.borrow_mut().setup(*get_proc_address);

                    run_ready_hooks(ready);
                }
                RenderingState::BeforeRendering => {
                    let ready = notifier_state.borrow_mut().prepare(*get_proc_address);

                    run_ready_hooks(ready);
                    run_frame_hooks(&notifier_state);
                    notifier_state.borrow_mut().render_video();
                }
                RenderingState::AfterRendering => notifier_state.borrow_mut().after_rendering(),
                RenderingState::RenderingTeardown => notifier_state.borrow_mut().teardown(),
                _ => {}
            }
        })?;
        window.request_redraw();
        Ok(Self { state })
    }

    pub fn attach_component<C: ComponentHandle + 'static>(
        component: &C,
        source: RenderSource,
    ) -> Result<Self, UnderlayError> {
        let redraw = redraw_callback(component);

        Self::attach(component.window(), source, move || redraw())
    }

    pub fn path(&self) -> PresentationPath {
        PresentationPath::OpenGlUnderlay
    }

    pub fn is_ready(&self) -> bool {
        self.state.borrow().render.is_some()
    }

    pub fn failure(&self) -> Option<String> {
        self.state
            .borrow()
            .failure
            .as_ref()
            .map(ToString::to_string)
    }

    pub fn renderer_name(&self) -> Option<String> {
        self.state.borrow().renderer_name.clone()
    }

    pub fn when_ready(&self, hook: impl FnOnce() + 'static) {
        let mut state = self.state.borrow_mut();

        if state.render.is_some() {
            drop(state);
            hook();
            return;
        }
        state.ready_hooks.push(Box::new(hook));
    }

    pub fn set_visible(&self, visible: bool) {
        let mut state = self.state.borrow_mut();

        state.hidden = !visible;
        if !visible {
            state.frost_regions = None;
        }
        (state.redraw)();
    }

    pub(crate) fn set_frost_regions(&self, regions: Option<Arc<[FrostRegion]>>) {
        let mut state = self.state.borrow_mut();

        if state.frost_regions != regions {
            state.frost_regions = regions;
            (state.redraw)();
        }
    }

    pub fn is_visible(&self) -> bool {
        !self.state.borrow().hidden
    }

    pub fn on_frame(&self, hook: impl FnMut() + 'static) {
        self.state.borrow_mut().frame_hooks.push(Box::new(hook));
    }

    pub fn statistics(&self) -> PresenterStatistics {
        let state = self.state.borrow();
        PresenterStatistics {
            redraw_requests: state.redraw_requests.load(Ordering::Relaxed),
            ..state.statistics
        }
    }

    pub fn first_video_frame(&self) -> Option<Instant> {
        self.state.borrow().first_video_frame
    }
}

impl Drop for GlUnderlayPresenter {
    fn drop(&mut self) {
        let mut state = self.state.borrow_mut();

        state.detached = true;
        state.frame_hooks.clear();
        state.ready_hooks.clear();
        (state.redraw)();
    }
}
