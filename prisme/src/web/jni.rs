//! Liaison JNI entre `com.prisme.web.WebActivity` (Java) et le navigateur Rust.
//!
//! Java ne fait que le minimum imposé par Android : héberger les WebView (moteur
//! Chromium du système), capturer la page (PixelCopy) et relayer les évènements.
//! Toute l'interface (barre, onglets, menu, saisie, historique) est en Rust et se
//! dessine dans une surface transparente posée au-dessus de la page.

use super::{Browser, Cmd, Snap};
use crate::gfx::Gfx;
use crate::text::Text;
use crate::util::clock;
use jni::objects::{JObject, JString, JValue};
use jni::sys::{jboolean, jfloat, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use std::ffi::c_void;
use std::path::PathBuf;

#[link(name = "android")]
extern "C" {
    fn ANativeWindow_fromSurface(env: *mut jni::sys::JNIEnv, surface: jni::sys::jobject) -> *mut c_void;
    fn ANativeWindow_release(window: *mut c_void);
}

#[repr(C)]
#[derive(Default)]
struct AndroidBitmapInfo {
    width: u32,
    height: u32,
    stride: u32,
    format: i32,
    flags: u32,
}

const BITMAP_FORMAT_RGBA_8888: i32 = 1;

#[link(name = "jnigraphics")]
extern "C" {
    fn AndroidBitmap_getInfo(env: *mut jni::sys::JNIEnv, bitmap: jni::sys::jobject, info: *mut AndroidBitmapInfo) -> i32;
    fn AndroidBitmap_lockPixels(env: *mut jni::sys::JNIEnv, bitmap: jni::sys::jobject, addr: *mut *mut c_void) -> i32;
    fn AndroidBitmap_unlockPixels(env: *mut jni::sys::JNIEnv, bitmap: jni::sys::jobject) -> i32;
}

struct Web {
    b: Browser,
    gfx: Option<Gfx>,
    window: *mut c_void,
    text: Text,
    last: f32,
}

impl Web {
    fn release_window(&mut self) {
        if let Some(g) = self.gfx.as_mut() {
            g.detach();
        }
        if !self.window.is_null() {
            unsafe { ANativeWindow_release(self.window) };
            self.window = std::ptr::null_mut();
        }
    }
}

/// # Safety
/// `h` vient de `nCreate` et n'a pas encore été détruit (garanti par l'activité).
unsafe fn web<'a>(h: jlong) -> Option<&'a mut Web> {
    (h as *mut Web).as_mut()
}

fn string(env: &mut JNIEnv, s: &JString) -> String {
    if s.is_null() {
        return String::new();
    }
    env.get_string(s).map(|s| s.into()).unwrap_or_default()
}

/// Transmet à l'activité les demandes du navigateur.
fn apply(env: &mut JNIEnv, this: &JObject, w: &mut Web) {
    for c in w.b.take_cmds() {
        let r = match c {
            Cmd::NewTab(id) => env.call_method(this, "newTab", "(I)V", &[JValue::Int(id)]),
            Cmd::CloseTab(id) => env.call_method(this, "closeTab", "(I)V", &[JValue::Int(id)]),
            Cmd::ShowTab(id) => env.call_method(this, "showTab", "(I)V", &[JValue::Int(id)]),
            Cmd::Load(id, u) => env
                .new_string(u)
                .and_then(|j| env.call_method(this, "load", "(ILjava/lang/String;)V", &[JValue::Int(id), (&j).into()])),
            Cmd::Back(id) => env.call_method(this, "goBack", "(I)V", &[JValue::Int(id)]),
            Cmd::Forward(id) => env.call_method(this, "goForward", "(I)V", &[JValue::Int(id)]),
            Cmd::Reload(id) => env.call_method(this, "reload", "(I)V", &[JValue::Int(id)]),
            Cmd::Stop(id) => env.call_method(this, "stop", "(I)V", &[JValue::Int(id)]),
            Cmd::Keyboard(on) => env.call_method(this, "keyboard", "(Z)V", &[JValue::Bool(on as u8)]),
            Cmd::Share(title, u) => env.new_string(title).and_then(|t| {
                let u = env.new_string(u)?;
                env.call_method(this, "share", "(Ljava/lang/String;Ljava/lang/String;)V", &[(&t).into(), (&u).into()])
            }),
            Cmd::Snapshot { tag, rect, scale } => env.call_method(
                this,
                "snapshot",
                "(IFFFFF)V",
                &[
                    JValue::Int(tag.code()),
                    JValue::Float(rect[0]),
                    JValue::Float(rect[1]),
                    JValue::Float(rect[2]),
                    JValue::Float(rect[3]),
                    JValue::Float(scale),
                ],
            ),
            Cmd::WebVisible(v) => env.call_method(this, "webVisible", "(Z)V", &[JValue::Bool(v as u8)]),
            Cmd::Haptic => env.call_method(this, "haptic", "()V", &[]),
            Cmd::Leave => env.call_method(this, "leave", "()V", &[]),
        };
        if r.is_err() {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
    }
}

macro_rules! export {
    ($name:ident ( $env:ident, $this:ident, $w:ident $(, $arg:ident : $ty:ty)* ) $body:block) => {
        #[no_mangle]
        pub extern "system" fn $name(mut $env: JNIEnv, $this: JObject, h: jlong $(, $arg: $ty)*) {
            let Some($w) = (unsafe { web(h) }) else { return };
            $body
            apply(&mut $env, &$this, $w);
        }
    };
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_web_WebActivity_nCreate(
    mut env: JNIEnv,
    _this: JObject,
    dir: JString,
    density: jfloat,
) -> jlong {
    let dir = PathBuf::from(string(&mut env, &dir));
    let b = Browser::new(Some(dir), density.max(0.75));
    let w = Box::new(Web { b, gfx: None, window: std::ptr::null_mut(), text: Text::new(), last: clock() });
    Box::into_raw(w) as jlong
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_web_WebActivity_nDestroy(_env: JNIEnv, _this: JObject, h: jlong) {
    if h != 0 {
        let mut w = unsafe { Box::from_raw(h as *mut Web) };
        // Les textures appartiennent au contexte GL : on le détruit avec le reste.
        w.release_window();
    }
}

/// Premier appel après `nCreate` : envoie les onglets restaurés à l'activité.
#[no_mangle]
pub extern "system" fn Java_com_prisme_web_WebActivity_nStart(mut env: JNIEnv, this: JObject, h: jlong) {
    let Some(w) = (unsafe { web(h) }) else { return };
    apply(&mut env, &this, w);
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_web_WebActivity_nSurface(env: JNIEnv, _this: JObject, h: jlong, surface: JObject) {
    let Some(w) = (unsafe { web(h) }) else { return };
    w.release_window();
    if surface.is_null() {
        return;
    }
    let win = unsafe { ANativeWindow_fromSurface(env.get_raw(), surface.as_raw()) };
    if win.is_null() {
        return;
    }
    w.window = win;
    match w.gfx.as_mut() {
        Some(g) => g.attach(win),
        None => w.gfx = Gfx::new(win, 0),
    }
    w.b.redraw_all();
}

export!(Java_com_prisme_web_WebActivity_nSize(env, this, w, width: jint, height: jint) {
    let dp = w.b.dp;
    w.b.set_metrics(width as f32, height as f32, dp);
    if let Some(g) = w.gfx.as_mut() {
        g.r.resize(width, height);
    }
});

export!(Java_com_prisme_web_WebActivity_nInsets(env, this, w, top: jint, bottom: jint, ime: jint) {
    w.b.set_insets(top as f32, bottom as f32, ime as f32);
});

export!(Java_com_prisme_web_WebActivity_nTouch(env, this, w, action: jint, id: jint, x: jfloat, y: jfloat) {
    match action {
        0 | 5 => w.b.touch_down(id, x, y),
        2 => w.b.touch_move(id, x, y),
        1 | 6 => w.b.touch_up(id, x, y),
        3 => w.b.touch_cancel(),
        _ => {}
    }
});

#[no_mangle]
pub extern "system" fn Java_com_prisme_web_WebActivity_nHit(_env: JNIEnv, _this: JObject, h: jlong, x: jfloat, y: jfloat) -> jboolean {
    match unsafe { web(h) } {
        Some(w) if w.b.wants_touch(x, y) => JNI_TRUE,
        _ => JNI_FALSE,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_web_WebActivity_nBack(mut env: JNIEnv, this: JObject, h: jlong) -> jboolean {
    let Some(w) = (unsafe { web(h) }) else { return JNI_FALSE };
    let r = w.b.back();
    apply(&mut env, &this, w);
    if r {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

export!(Java_com_prisme_web_WebActivity_nOpen(env, this, w, u: JString) {
    let u = string(&mut env, &u);
    w.b.open_url(&u);
});

export!(Java_com_prisme_web_WebActivity_nPageStarted(env, this, w, id: jint, u: JString) {
    let u = string(&mut env, &u);
    w.b.page_started(id, &u);
});

export!(Java_com_prisme_web_WebActivity_nPageFinished(env, this, w, id: jint, u: JString, title: JString) {
    let u = string(&mut env, &u);
    let title = string(&mut env, &title);
    w.b.page_finished(id, &u, &title);
});

export!(Java_com_prisme_web_WebActivity_nUrl(env, this, w, id: jint, u: JString, back: jboolean, fwd: jboolean) {
    let u = string(&mut env, &u);
    w.b.url_changed(id, &u, back != 0, fwd != 0);
});

export!(Java_com_prisme_web_WebActivity_nProgress(env, this, w, id: jint, p: jint) {
    w.b.progress(id, p as f32);
});

export!(Java_com_prisme_web_WebActivity_nTitle(env, this, w, id: jint, title: JString) {
    let title = string(&mut env, &title);
    w.b.title(id, &title);
});

export!(Java_com_prisme_web_WebActivity_nScroll(env, this, w, id: jint, dy: jint) {
    w.b.scrolled(id, dy as f32);
});

/// Capture de la page (PixelCopy) : copie des pixels du `Bitmap` vers une texture.
#[no_mangle]
pub extern "system" fn Java_com_prisme_web_WebActivity_nSnapshot(
    mut env: JNIEnv,
    this: JObject,
    h: jlong,
    tag: jint,
    bitmap: JObject,
    x: jfloat,
    y: jfloat,
    rw: jfloat,
    rh: jfloat,
) {
    let Some(w) = (unsafe { web(h) }) else { return };
    let raw_env = env.get_raw();
    let bmp = bitmap.as_raw();
    let mut info = AndroidBitmapInfo::default();
    let ok = unsafe { AndroidBitmap_getInfo(raw_env, bmp, &mut info) } == 0 && info.format == BITMAP_FORMAT_RGBA_8888;
    let mut pixels: *mut c_void = std::ptr::null_mut();
    if !ok || unsafe { AndroidBitmap_lockPixels(raw_env, bmp, &mut pixels) } != 0 || pixels.is_null() {
        w.b.snapshot_failed();
        apply(&mut env, &this, w);
        return;
    }
    let (bw, bh, stride) = (info.width as usize, info.height as usize, info.stride as usize);
    let mut rgba = vec![0u8; bw * bh * 4];
    for row in 0..bh {
        let src = unsafe { std::slice::from_raw_parts((pixels as *const u8).add(row * stride), bw * 4) };
        rgba[row * bw * 4..(row + 1) * bw * 4].copy_from_slice(src);
    }
    unsafe { AndroidBitmap_unlockPixels(raw_env, bmp) };
    if let Some(g) = w.gfx.as_mut().filter(|g| g.has_surface()) {
        w.b.on_snapshot(&mut g.r, Snap::from_code(tag), &rgba, bw as i32, bh as i32, [x, y, rw, rh]);
    } else {
        w.b.snapshot_failed();
    }
    apply(&mut env, &this, w);
}

export!(Java_com_prisme_web_WebActivity_nSnapshotFailed(env, this, w) {
    w.b.snapshot_failed();
});

export!(Java_com_prisme_web_WebActivity_nText(env, this, w, s: JString) {
    let s = string(&mut env, &s);
    w.b.text_commit(&s);
});

export!(Java_com_prisme_web_WebActivity_nComposing(env, this, w, s: JString) {
    let s = string(&mut env, &s);
    w.b.text_composing(&s);
});

export!(Java_com_prisme_web_WebActivity_nFinishComposing(env, this, w) {
    w.b.text_finish_composing();
});

export!(Java_com_prisme_web_WebActivity_nDelete(env, this, w, n: jint) {
    w.b.text_delete(n.max(1) as usize);
});

export!(Java_com_prisme_web_WebActivity_nEnter(env, this, w) {
    w.b.text_enter();
});

#[no_mangle]
pub extern "system" fn Java_com_prisme_web_WebActivity_nBefore(env: JNIEnv, _this: JObject, h: jlong) -> jstring {
    let s = unsafe { web(h) }.map(|w| w.b.text_before()).unwrap_or_default();
    env.new_string(s).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// Une image : animation, commandes, dessin. Vrai s'il faut une image suivante.
#[no_mangle]
pub extern "system" fn Java_com_prisme_web_WebActivity_nFrame(mut env: JNIEnv, this: JObject, h: jlong) -> jboolean {
    let Some(w) = (unsafe { web(h) }) else { return JNI_FALSE };
    let now = clock();
    let dt = now - w.last;
    w.last = now;
    w.b.update(dt);
    apply(&mut env, &this, w);
    if let Some(g) = w.gfx.as_mut().filter(|g| g.has_surface()) {
        let (sw, sh) = g.size();
        g.r.resize(sw, sh);
        w.b.draw(&mut g.r, &mut w.text);
        g.swap();
    }
    if w.b.needs_frame() {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}
