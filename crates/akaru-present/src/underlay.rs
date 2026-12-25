use std::{
    cell::RefCell,
    ffi::{CStr, c_void},
    num::NonZeroU32,
    ptr::NonNull,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};

use akaru_player::{GlRenderContext, GlRenderOptions, GlTarget, PlayerError, RenderSource};
use glow::HasContext;
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use slint::{ComponentHandle, GraphicsAPI, RenderingState, SetRenderingNotifierError, Window};
#[cfg(target_os = "macos")]
use slint::{Timer, TimerMode};

#[cfg(target_os = "macos")]
use crate::capture::FrameCapture;
use crate::{
    frost::{FrostFrame, FrostPass, FrostRegion, VideoFrame},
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
const LOSES_ITS_WINDOW: bool = cfg!(target_os = "android");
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

#[cfg(target_os = "macos")]
const CAPTURE_POLL: std::time::Duration = std::time::Duration::from_millis(4);

#[cfg(target_os = "macos")]
mod cgl {
    use std::ffi::c_void;

    #[link(name = "OpenGL", kind = "framework")]
    unsafe extern "C" {
        fn CGLGetCurrentContext() -> *mut c_void;
        fn CGLSetCurrentContext(context: *mut c_void) -> i32;
    }

    pub(super) fn current() -> Option<usize> {
        let context = unsafe { CGLGetCurrentContext() };

        (!context.is_null()).then_some(context as usize)
    }

    pub(super) struct Current {
        previous: *mut c_void,
    }

    impl Current {
        pub(super) fn make(context: usize) -> Option<Self> {
            let previous = unsafe { CGLGetCurrentContext() };

            if unsafe { CGLSetCurrentContext(context as *mut c_void) } != 0 {
                return None;
            }
            Some(Self { previous })
        }
    }

    impl Drop for Current {
        fn drop(&mut self) {
            unsafe { CGLSetCurrentContext(self.previous) };
        }
    }
}

#[cfg(target_os = "macos")]
struct GlCapture {
    target: Box<dyn FrameCapture>,
    force: bool,
    surface: Option<CaptureSurface>,
}

#[cfg(target_os = "macos")]
struct CaptureSurface {
    framebuffer: glow::NativeFramebuffer,
    texture: glow::NativeTexture,
    size: (u32, u32),
}

#[cfg(target_os = "macos")]
impl GlCapture {
    unsafe fn surface(
        &mut self,
        gl: &glow::Context,
        size: (u32, u32),
    ) -> Option<glow::NativeFramebuffer> {
        if let Some(surface) = &self.surface
            && surface.size == size
        {
            return Some(surface.framebuffer);
        }

        unsafe {
            self.release(gl);

            let texture = gl.create_texture().ok()?;
            let Ok(framebuffer) = gl.create_framebuffer() else {
                gl.delete_texture(texture);
                return None;
            };

            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                size.0 as i32,
                size.1 as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MAG_FILTER,
                glow::LINEAR as i32,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );

            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                gl.delete_framebuffer(framebuffer);
                gl.delete_texture(texture);
                return None;
            }

            self.surface = Some(CaptureSurface {
                framebuffer,
                texture,
                size,
            });
            Some(framebuffer)
        }
    }

    unsafe fn release(&mut self, gl: &glow::Context) {
        if let Some(surface) = self.surface.take() {
            unsafe {
                gl.delete_framebuffer(surface.framebuffer);
                gl.delete_texture(surface.texture);
            }
        }
    }
}

#[cfg(target_os = "macos")]
unsafe fn read_back(
    gl: &glow::Context,
    framebuffer: glow::NativeFramebuffer,
    (width, height): (u32, u32),
    pixels: &mut [u8],
    stride: usize,
) -> bool {
    let row = width as usize * 4;
    let fits = stride >= row
        && stride.is_multiple_of(4)
        && height > 0
        && stride
            .checked_mul(height as usize - 1)
            .and_then(|start| start.checked_add(row))
            .is_some_and(|needed| needed <= pixels.len());
    let Ok(row_length) = i32::try_from(stride / 4) else {
        return false;
    };

    if !fits {
        return false;
    }

    unsafe {
        let pack_buffer = gl.get_parameter_i32(glow::PIXEL_PACK_BUFFER_BINDING);
        let pack_row_length = gl.get_parameter_i32(glow::PACK_ROW_LENGTH);
        let pack_alignment = gl.get_parameter_i32(glow::PACK_ALIGNMENT);

        gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(framebuffer));
        gl.pixel_store_i32(glow::PACK_ROW_LENGTH, row_length);
        gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
        gl.read_pixels(
            0,
            0,
            width as i32,
            height as i32,
            glow::BGRA,
            glow::UNSIGNED_INT_8_8_8_8_REV,
            glow::PixelPackData::Slice(Some(pixels)),
        );
        gl.pixel_store_i32(glow::PACK_ROW_LENGTH, pack_row_length);
        gl.pixel_store_i32(glow::PACK_ALIGNMENT, pack_alignment);
        gl.bind_buffer(
            glow::PIXEL_PACK_BUFFER,
            name(pack_buffer, glow::NativeBuffer),
        );
    }
    true
}

struct UnderlayState {
    source: RenderSource,
    wayland_display: Option<usize>,
    redraw: RedrawRequest,
    render: Option<GlRenderContext>,
    gl: Option<Rc<glow::Context>>,
    frost: FrostPass,
    frost_regions: Option<Arc<[FrostRegion]>>,
    video_frame: Option<VideoFrame>,
    statistics: PresenterStatistics,
    redraw_requests: Arc<AtomicU64>,
    ready_hooks: Vec<ReadyHook>,
    frame_hooks: Vec<FrameHook>,
    failure: Option<UnderlayError>,
    rendered: bool,
    rendered_new_frame: bool,
    first_video_frame: Option<Instant>,
    lost_the_picture: bool,
    detached: bool,
    hidden: bool,
    renderer_name: Option<String>,
    capturing: Arc<AtomicBool>,
    capture_pending: Arc<AtomicBool>,
    #[cfg(target_os = "macos")]
    capture: Option<GlCapture>,
    #[cfg(target_os = "macos")]
    context: Option<usize>,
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
                let capturing = Arc::clone(&self.capturing);
                let pending = Arc::clone(&self.capture_pending);

                render.set_update_callback(move || {
                    requests.fetch_add(1, Ordering::Relaxed);
                    if capturing.load(Ordering::Acquire) {
                        pending.store(true, Ordering::Release);
                    } else {
                        redraw();
                    }
                });
                self.render = Some(render);
                self.gl = Some(Rc::new(gl));
                self.renderer_name = Some(renderer);

                if std::mem::take(&mut self.lost_the_picture)
                    && let Err(error) = self.source.show_the_picture_again()
                {
                    eprintln!("akaru-present: the video has lost its picture: {error}");
                }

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
        if self.detached || self.hidden || self.capturing.load(Ordering::Acquire) {
            return;
        }

        let (Some(render), Some(gl)) = (&self.render, &self.gl) else {
            return;
        };

        let started = Instant::now();
        let reworked = self.frost_regions.is_some() || self.video_frame.is_some();
        let saved = unsafe { SavedGlState::capture(gl, reworked) };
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

        if result.is_ok() && reworked {
            self.frost.draw(
                gl,
                FrostFrame {
                    framebuffer: name(target.framebuffer, glow::NativeFramebuffer),
                    size: [target.width, target.height],
                    origin: [0.0, 0.0],
                    format: glow::RGBA8,
                },
                self.video_frame,
                self.frost_regions.as_deref().unwrap_or_default(),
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

    #[cfg(target_os = "macos")]
    fn capture_frame(&mut self) {
        if self.detached {
            return;
        }

        let (Some(render), Some(gl), Some(context), Some(capture)) =
            (&self.render, &self.gl, self.context, self.capture.as_mut())
        else {
            return;
        };
        let forced = std::mem::take(&mut capture.force);

        if !self.capture_pending.swap(false, Ordering::AcqRel) && !forced {
            return;
        }

        let Some(size) = capture.target.frame_size() else {
            capture.force = forced;
            return;
        };
        let Some(_current) = cgl::Current::make(context) else {
            capture.force = true;
            return;
        };
        let started = Instant::now();
        let new_frame = render.update().new_frame;

        unsafe {
            let saved = SavedGlState::capture(gl, false);
            let mut clear = [0.0f32; 4];

            gl.get_parameter_f32_slice(glow::COLOR_CLEAR_VALUE, &mut clear);

            let rendered = match capture.surface(gl, size) {
                Some(framebuffer) => {
                    let result = render.render(GlTarget {
                        framebuffer: framebuffer.0.get() as i32,
                        width: size.0 as i32,
                        height: size.1 as i32,
                        flip_y: false,
                    });

                    if result.is_ok() {
                        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
                        gl.disable(glow::SCISSOR_TEST);
                        gl.color_mask(false, false, false, true);
                        gl.clear_color(0.0, 0.0, 0.0, 1.0);
                        gl.clear(glow::COLOR_BUFFER_BIT);
                        gl.color_mask(true, true, true, true);
                        capture
                            .target
                            .deliver(size.0, size.1, &mut |pixels, stride| {
                                read_back(gl, framebuffer, size, pixels, stride)
                            });
                    }
                    result.is_ok()
                }
                None => false,
            };

            gl.clear_color(clear[0], clear[1], clear[2], clear[3]);
            saved.restore(gl);

            if rendered {
                render.report_swap();
                if new_frame {
                    self.statistics.video_frames += 1;
                    self.first_video_frame.get_or_insert_with(Instant::now);
                }
            } else {
                self.statistics.render_failures += 1;
            }
        }
        self.statistics.slowest_render = self.statistics.slowest_render.max(started.elapsed());
    }

    #[cfg(target_os = "macos")]
    fn release_capture(&mut self, capture: &mut GlCapture) {
        if let (Some(gl), Some(context)) = (&self.gl, self.context)
            && let Some(_current) = cgl::Current::make(context)
        {
            unsafe { capture.release(gl) };
        }
    }

    fn teardown(&mut self) {
        #[cfg(target_os = "macos")]
        {
            if let (Some(capture), Some(gl)) = (self.capture.as_mut(), &self.gl) {
                unsafe { capture.release(gl) };
            }
            self.context = None;
        }
        self.frost = FrostPass::default();
        self.lost_the_picture |= self.render.take().is_some() && LOSES_ITS_WINDOW;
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
    #[cfg(target_os = "macos")]
    capture_timer: Timer,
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
            video_frame: None,
            statistics: PresenterStatistics::default(),
            redraw_requests: Arc::new(AtomicU64::new(0)),
            ready_hooks: Vec::new(),
            frame_hooks: Vec::new(),
            failure: None,
            rendered: false,
            rendered_new_frame: false,
            first_video_frame: None,
            lost_the_picture: false,
            detached: false,
            hidden: false,
            renderer_name: None,
            capturing: Arc::new(AtomicBool::new(false)),
            capture_pending: Arc::new(AtomicBool::new(false)),
            #[cfg(target_os = "macos")]
            capture: None,
            #[cfg(target_os = "macos")]
            context: None,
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
                    #[cfg(target_os = "macos")]
                    {
                        notifier_state.borrow_mut().context = cgl::current();
                    }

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
        Ok(Self {
            state,
            #[cfg(target_os = "macos")]
            capture_timer: Timer::default(),
        })
    }

    pub fn supports_capture(&self) -> bool {
        cfg!(target_os = "macos")
    }

    #[cfg(target_os = "macos")]
    pub fn start_capture(&self, capture: Box<dyn FrameCapture>) -> bool {
        {
            let mut state = self.state.borrow_mut();

            if let Some(mut previous) = state.capture.take() {
                state.release_capture(&mut previous);
            }
            state.capture = Some(GlCapture {
                target: capture,
                force: true,
                surface: None,
            });
            state.capturing.store(true, Ordering::Release);
            state.capture_pending.store(true, Ordering::Release);
            (state.redraw)();
        }

        let state = Rc::downgrade(&self.state);

        self.capture_timer
            .start(TimerMode::Repeated, CAPTURE_POLL, move || {
                if let Some(state) = state.upgrade() {
                    state.borrow_mut().capture_frame();
                }
            });
        true
    }

    #[cfg(not(target_os = "macos"))]
    pub fn start_capture(&self, capture: Box<dyn crate::capture::FrameCapture>) -> bool {
        drop(capture);
        false
    }

    pub fn stop_capture(&self) {
        #[cfg(target_os = "macos")]
        {
            self.capture_timer.stop();

            let mut state = self.state.borrow_mut();

            if let Some(mut capture) = state.capture.take() {
                state.release_capture(&mut capture);
            }
            state.capturing.store(false, Ordering::Release);
            (state.redraw)();
        }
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
            state.video_frame = None;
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

    pub(crate) fn set_video_frame(&self, frame: Option<VideoFrame>) {
        let mut state = self.state.borrow_mut();

        if state.video_frame != frame {
            state.video_frame = frame;
            (state.redraw)();
        }
    }

    pub(crate) fn moves_video(&self) -> bool {
        !self.state.borrow().frost.failed()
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
