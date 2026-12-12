//! Contexte EGL / OpenGL ES 3 lié à la fenêtre native d'Android.

use crate::render::Renderer;
use khronos_egl as egl;
use std::ffi::{c_void, CString};

#[link(name = "EGL")]
extern "C" {}

pub struct Gfx {
    egl: egl::Instance<egl::Static>,
    display: egl::Display,
    config: egl::Config,
    context: egl::Context,
    surface: Option<egl::Surface>,
    interval: i32,
    pub r: Renderer,
}

impl Gfx {
    /// Crée le contexte et la surface pour la fenêtre `window` (ANativeWindow*).
    /// `interval` : 1 = synchro écran bloquante (fil de rendu dédié),
    /// 0 = non bloquant (rendu sur le fil d'interface, cadencé par Choreographer).
    pub fn new(window: *mut c_void, interval: i32) -> Option<Self> {
        let egl = egl::Instance::new(egl::Static);
        let display = unsafe { egl.get_display(egl::DEFAULT_DISPLAY) }?;
        egl.initialize(display).ok()?;
        let attribs = [
            egl::RED_SIZE,
            8,
            egl::GREEN_SIZE,
            8,
            egl::BLUE_SIZE,
            8,
            egl::ALPHA_SIZE,
            8,
            egl::RENDERABLE_TYPE,
            egl::OPENGL_ES3_BIT,
            egl::SURFACE_TYPE,
            egl::WINDOW_BIT,
            egl::NONE,
        ];
        let config = egl.choose_first_config(display, &attribs).ok()??;
        let ctx_attribs = [egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE];
        let context = egl.create_context(display, config, None, &ctx_attribs).ok()?;
        let surface = unsafe { egl.create_window_surface(display, config, window as egl::NativeWindowType, None) }.ok()?;
        egl.make_current(display, Some(surface), Some(surface), Some(context)).ok()?;
        let _ = egl.swap_interval(display, interval);

        // Les fonctions GLES sont chargées depuis libGLESv3, puis via eglGetProcAddress.
        let lib = unsafe { libc::dlopen(c"libGLESv3.so".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        let gl = unsafe {
            glow::Context::from_loader_function(|name| {
                let c = CString::new(name).unwrap();
                let mut p: *const c_void = std::ptr::null();
                if !lib.is_null() {
                    p = libc::dlsym(lib, c.as_ptr()) as *const c_void;
                }
                if p.is_null() {
                    p = egl.get_proc_address(name).map_or(std::ptr::null(), |f| f as *const c_void);
                }
                p
            })
        };
        let r = Renderer::new(gl);
        Some(Gfx { egl, display, config, context, surface: Some(surface), interval, r })
    }

    pub fn attach(&mut self, window: *mut c_void) {
        self.detach();
        match unsafe {
            self.egl
                .create_window_surface(self.display, self.config, window as egl::NativeWindowType, None)
        } {
            Ok(s) => {
                if self.egl.make_current(self.display, Some(s), Some(s), Some(self.context)).is_ok() {
                    let _ = self.egl.swap_interval(self.display, self.interval);
                }
                self.surface = Some(s);
            }
            Err(e) => log::error!("Surface EGL : {e}"),
        }
    }

    pub fn detach(&mut self) {
        if let Some(s) = self.surface.take() {
            let _ = self.egl.make_current(self.display, None, None, None);
            let _ = self.egl.destroy_surface(self.display, s);
        }
    }

    pub fn has_surface(&self) -> bool {
        self.surface.is_some()
    }

    pub fn size(&self) -> (i32, i32) {
        let Some(s) = self.surface else { return (1, 1) };
        let w = self.egl.query_surface(self.display, s, egl::WIDTH).unwrap_or(1);
        let h = self.egl.query_surface(self.display, s, egl::HEIGHT).unwrap_or(1);
        (w, h)
    }

    pub fn swap(&mut self) {
        if let Some(s) = self.surface {
            if let Err(e) = self.egl.swap_buffers(self.display, s) {
                log::warn!("swap : {e}");
            }
        }
    }
}

impl Drop for Gfx {
    fn drop(&mut self) {
        self.detach();
        let _ = self.egl.destroy_context(self.display, self.context);
    }
}
