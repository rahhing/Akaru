use std::{
    ffi::{CStr, c_void},
    ptr,
};

use glow::HasContext;
use khronos_egl as egl;
use wayland_client::{Proxy, protocol::wl_surface::WlSurface};
use wayland_egl::WlEglSurface;

const PLATFORM_WAYLAND: egl::Enum = 0x31d8;

#[derive(Debug, thiserror::Error)]
pub enum EglError {
    #[error("loading EGL failed: {0}")]
    Load(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("opening the Wayland EGL display failed: {0}")]
    Display(egl::Error),
    #[error("initializing EGL failed: {0}")]
    Initialize(egl::Error),
    #[error("selecting the OpenGL API failed: {0}")]
    BindApi(egl::Error),
    #[error("querying an EGL framebuffer configuration failed: {0}")]
    Configuration(egl::Error),
    #[error("the Wayland EGL display has no window framebuffer configuration")]
    NoConfiguration,
    #[error("libwayland-egl is unavailable")]
    WaylandEglUnavailable,
    #[error("creating the Wayland EGL window failed: {0}")]
    NativeWindow(wayland_egl::Error),
    #[error("creating the EGL surface failed: {0}")]
    Surface(egl::Error),
    #[error("creating the EGL context failed: {0}")]
    Context(egl::Error),
    #[error("making the EGL context current failed: {0}")]
    MakeCurrent(egl::Error),
    #[error("setting the EGL swap interval failed: {0}")]
    SwapInterval(egl::Error),
    #[error("swapping the video buffer failed: {0}")]
    Swap(egl::Error),
}

pub(super) struct EglWindow {
    api: egl::DynamicInstance<egl::EGL1_5>,
    display: egl::Display,
    window: WlEglSurface,
    surface: Option<egl::Surface>,
    context: Option<egl::Context>,
    format: u32,
}

impl EglWindow {
    pub(super) fn new(surface: &WlSurface, native_display: usize) -> Result<Self, EglError> {
        if !wayland_egl::is_available() {
            return Err(EglError::WaylandEglUnavailable);
        }

        let api = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required() }
            .map_err(|error| EglError::Load(Box::new(error)))?;
        let display = unsafe {
            api.get_platform_display(
                PLATFORM_WAYLAND,
                native_display as *mut c_void,
                &[egl::ATTRIB_NONE],
            )
        }
        .map_err(EglError::Display)?;

        api.initialize(display).map_err(EglError::Initialize)?;
        api.bind_api(egl::OPENGL_API).map_err(EglError::BindApi)?;

        let (config, format) = match window_config(&api, display, 10)? {
            Some(config) => (config, glow::RGB10_A2),
            None => (
                window_config(&api, display, 8)?.ok_or(EglError::NoConfiguration)?,
                glow::RGBA8,
            ),
        };
        let window = WlEglSurface::new(surface.id(), 1, 1).map_err(EglError::NativeWindow)?;

        let mut egl = Self {
            api,
            display,
            window,
            surface: None,
            context: None,
            format,
        };

        egl.surface = Some(
            unsafe {
                egl.api.create_platform_window_surface(
                    display,
                    config,
                    egl.window.ptr().cast_mut(),
                    &[egl::ATTRIB_NONE],
                )
            }
            .map_err(EglError::Surface)?,
        );
        egl.context = Some(
            egl.api
                .create_context(
                    display,
                    config,
                    None,
                    &[
                        egl::CONTEXT_MAJOR_VERSION,
                        3,
                        egl::CONTEXT_MINOR_VERSION,
                        3,
                        egl::CONTEXT_OPENGL_PROFILE_MASK,
                        egl::CONTEXT_OPENGL_CORE_PROFILE_BIT,
                        egl::NONE,
                    ],
                )
                .map_err(EglError::Context)?,
        );
        egl.api
            .make_current(display, egl.surface, egl.surface, egl.context)
            .map_err(EglError::MakeCurrent)?;
        egl.api
            .swap_interval(display, 0)
            .map_err(EglError::SwapInterval)?;
        Ok(egl)
    }

    pub(super) fn proc_address(&self, name: &CStr) -> *const c_void {
        name.to_str()
            .ok()
            .and_then(|name| self.api.get_proc_address(name))
            .map_or(ptr::null(), |function| function as *const c_void)
    }

    pub(super) fn renderer(&self) -> String {
        let gl =
            unsafe { glow::Context::from_loader_function_cstr(|name| self.proc_address(name)) };

        unsafe { gl.get_parameter_string(glow::RENDERER) }
    }

    pub(super) fn ten_bit(&self) -> bool {
        self.format == glow::RGB10_A2
    }

    pub(super) fn format(&self) -> i32 {
        self.format as i32
    }

    pub(super) fn resize(&self, width: i32, height: i32) {
        self.window.resize(width, height, 0, 0);
    }

    pub(super) fn swap(&self) -> Result<(), EglError> {
        self.api
            .swap_buffers(self.display, self.surface.expect("initialized EGL surface"))
            .map_err(EglError::Swap)
    }
}

impl Drop for EglWindow {
    fn drop(&mut self) {
        if let Some(context) = self.context {
            let _ = self.api.make_current(self.display, None, None, None);
            let _ = self.api.destroy_context(self.display, context);
        }
        if let Some(surface) = self.surface {
            let _ = self.api.destroy_surface(self.display, surface);
        }
    }
}

fn window_config(
    api: &egl::DynamicInstance<egl::EGL1_5>,
    display: egl::Display,
    bits: egl::Int,
) -> Result<Option<egl::Config>, EglError> {
    api.choose_first_config(
        display,
        &[
            egl::SURFACE_TYPE,
            egl::WINDOW_BIT,
            egl::RENDERABLE_TYPE,
            egl::OPENGL_BIT,
            egl::RED_SIZE,
            bits,
            egl::GREEN_SIZE,
            bits,
            egl::BLUE_SIZE,
            bits,
            egl::NONE,
        ],
    )
    .map_err(EglError::Configuration)
}
