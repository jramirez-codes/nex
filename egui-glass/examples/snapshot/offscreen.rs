//! An offscreen GL context: EGL on Mesa's surfaceless platform, drawing to a pbuffer.

use std::ffi::c_void;
use std::sync::Arc;

use khronos_egl as egl;

use crate::Result;

type Egl = egl::DynamicInstance<egl::EGL1_4>;

/// `EGL_PLATFORM_SURFACELESS_MESA`: a display with no window system.
const PLATFORM_SURFACELESS: egl::Enum = 0x31DD;

/// Which GL the scene runs on, which picks egui-glass's quality.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Api {
    /// OpenGL 3.3 core.
    Desktop,
    /// OpenGL ES 3.0, as on Android.
    Es,
}

/// A current GL context drawing to a pbuffer of one size. Dropping it releases it.
pub(crate) struct Offscreen {
    egl: Egl,
    display: egl::Display,
    surface: egl::Surface,
    context: egl::Context,
    pub(crate) gl: Arc<glow::Context>,
}

fn load_egl() -> Result<Egl> {
    // SAFETY: the system's libEGL follows the EGL API.
    unsafe { Egl::load_required() }.map_err(|e| format!("no EGL: install libegl-mesa0 ({e})").into())
}

/// The surfaceless display, through EGL 1.5 or else the `EXT` entry point of 1.4.
fn surfaceless_display(egl: &Egl) -> Result<egl::Display> {
    if let Some(v15) = egl.upcast::<egl::EGL1_5>() {
        // SAFETY: the surfaceless platform takes the default display.
        return Ok(unsafe { v15.get_platform_display(PLATFORM_SURFACELESS, egl::DEFAULT_DISPLAY, &[egl::ATTRIB_NONE]) }?);
    }
    type GetPlatformDisplay = extern "system" fn(egl::Enum, *mut c_void, *const egl::Int) -> *mut c_void;
    let address = egl.get_proc_address("eglGetPlatformDisplayEXT").ok_or("EGL is older than 1.5 and lacks EGL_EXT_platform_base")?;
    // SAFETY: this is the signature `eglGetPlatformDisplayEXT` has.
    let get: GetPlatformDisplay = unsafe { std::mem::transmute::<extern "system" fn(), GetPlatformDisplay>(address) };
    let display = get(PLATFORM_SURFACELESS, std::ptr::null_mut(), std::ptr::null());
    if display.is_null() {
        return Err("EGL has no surfaceless display".into());
    }
    // SAFETY: a non-null display that EGL just returned.
    Ok(unsafe { egl::Display::from_ptr(display) })
}

impl Offscreen {
    pub(crate) fn new(api: Api, [width, height]: [u32; 2]) -> Result<Self> {
        let egl = load_egl()?;
        let display = surfaceless_display(&egl)?;
        egl.initialize(display).map_err(|e| format!("no EGL: install libegl-mesa0 (initializing failed: {e})"))?;
        let (renderable, bind) = match api {
            Api::Desktop => (egl::OPENGL_BIT, egl::OPENGL_API),
            Api::Es => (egl::OPENGL_ES3_BIT, egl::OPENGL_ES_API),
        };
        let config = egl
            .choose_first_config(
                display,
                &[
                    egl::SURFACE_TYPE,
                    egl::PBUFFER_BIT,
                    egl::RENDERABLE_TYPE,
                    renderable,
                    egl::RED_SIZE,
                    8,
                    egl::GREEN_SIZE,
                    8,
                    egl::BLUE_SIZE,
                    8,
                    egl::ALPHA_SIZE,
                    8,
                    egl::NONE,
                ],
            )?
            .ok_or("EGL has no RGBA 8888 pbuffer config")?;
        egl.bind_api(bind)?;
        let attributes: &[egl::Int] = match api {
            Api::Desktop => &[
                egl::CONTEXT_MAJOR_VERSION,
                3,
                egl::CONTEXT_MINOR_VERSION,
                3,
                egl::CONTEXT_OPENGL_PROFILE_MASK,
                egl::CONTEXT_OPENGL_CORE_PROFILE_BIT,
                egl::NONE,
            ],
            Api::Es => &[egl::CONTEXT_MAJOR_VERSION, 3, egl::CONTEXT_MINOR_VERSION, 0, egl::NONE],
        };
        let context = egl.create_context(display, config, None, attributes)?;
        let size = [egl::WIDTH, i32::try_from(width)?, egl::HEIGHT, i32::try_from(height)?, egl::NONE];
        let surface = egl.create_pbuffer_surface(display, config, &size)?;
        egl.make_current(display, Some(surface), Some(surface), Some(context))?;
        // SAFETY: the context is current, and EGL's addresses are for it.
        let gl = unsafe { glow::Context::from_loader_function(|name| egl.get_proc_address(name).map_or(std::ptr::null(), |f| f as *const c_void)) };
        Ok(Self { egl, display, surface, context, gl: Arc::new(gl) })
    }

    /// Makes this context current again, after another `Offscreen` came and went.
    pub(crate) fn make_current(&self) -> Result<()> {
        self.egl.make_current(self.display, Some(self.surface), Some(self.surface), Some(self.context))?;
        Ok(())
    }
}

impl Drop for Offscreen {
    fn drop(&mut self) {
        // Nothing to do about a failure while tearing down. The display is shared, so it
        // isn't terminated.
        let _ = self.egl.make_current(self.display, None, None, None);
        let _ = self.egl.destroy_surface(self.display, self.surface);
        let _ = self.egl.destroy_context(self.display, self.context);
    }
}
