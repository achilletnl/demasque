//! Liaison JNI entre `com.prisme.clavier.ClavierService` (Java) et le clavier Rust.
//!
//! Tout se passe sur le fil d'interface du service : Java appelle `n*`, Rust dessine
//! dans la surface (EGL, sans attente de synchro : Choreographer cadence les images)
//! et rappelle le service pour insérer le texte.

use super::{config, Field, FieldKind, Keyboard, Output};
use crate::gfx::Gfx;
use crate::text::Text;
use crate::util::clock;
use jni::objects::{JObject, JString, JValue};
use jni::sys::{jboolean, jfloat, jint, jlong, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use std::ffi::c_void;
use std::path::PathBuf;

#[link(name = "android")]
extern "C" {
    fn ANativeWindow_fromSurface(env: *mut jni::sys::JNIEnv, surface: jni::sys::jobject) -> *mut c_void;
    fn ANativeWindow_release(window: *mut c_void);
}

struct Ime {
    kb: Keyboard,
    gfx: Option<Gfx>,
    window: *mut c_void,
    text: Text,
    dir: PathBuf,
    last: f32,
}

impl Ime {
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
/// `h` vient de `nCreate` et n'a pas été détruit (garanti par le service Java).
unsafe fn ime<'a>(h: jlong) -> Option<&'a mut Ime> {
    (h as *mut Ime).as_mut()
}

fn string(env: &mut JNIEnv, s: &JString) -> String {
    if s.is_null() {
        return String::new();
    }
    env.get_string(s).map(|s| s.into()).unwrap_or_default()
}

/// Applique les demandes du clavier au champ, puis relit le texte avant le curseur.
fn apply(env: &mut JNIEnv, this: &JObject, ime: &mut Ime) {
    let out = ime.kb.take_output();
    if out.is_empty() {
        return;
    }
    let mut edited = false;
    for o in out {
        let r = match o {
            Output::Commit(s) => {
                edited = true;
                env.new_string(s).and_then(|j| env.call_method(this, "commit", "(Ljava/lang/String;)V", &[(&j).into()]))
            }
            Output::DeleteBefore(n) => {
                edited = true;
                env.call_method(this, "deleteBefore", "(I)V", &[JValue::Int(n as i32)])
            }
            Output::Key(code) => {
                edited = true;
                env.call_method(this, "key", "(I)V", &[JValue::Int(code)])
            }
            Output::EditorAction => env.call_method(this, "editorAction", "()V", &[]),
            Output::NextIme => env.call_method(this, "nextIme", "()V", &[]),
            Output::ImePicker => env.call_method(this, "imePicker", "()V", &[]),
            Output::Haptic => env.call_method(this, "haptic", "()V", &[]),
        };
        if r.is_err() {
            let _ = env.exception_clear();
        }
    }
    if edited {
        refresh(env, this, ime);
    }
}

fn refresh(env: &mut JNIEnv, this: &JObject, ime: &mut Ime) {
    let before = env
        .call_method(this, "before", "(I)Ljava/lang/String;", &[JValue::Int(64)])
        .and_then(|v| v.l())
        .map(|o| string(env, &JString::from(o)))
        .unwrap_or_default();
    let caps = env.call_method(this, "caps", "()Z", &[]).and_then(|v| v.z()).unwrap_or(false);
    let _ = env.exception_clear();
    ime.kb.set_context(&before, caps);
}

/// Déduit le type de champ et le libellé de la touche Entrée de l'`EditorInfo`.
fn field(input_type: i32, ime_options: i32, label: String) -> Field {
    const CLASS_TEXT: i32 = 1;
    const CLASS_NUMBER: i32 = 2;
    const CLASS_PHONE: i32 = 3;
    const NO_SUGGESTIONS: i32 = 0x80000;
    const NO_ENTER_ACTION: i32 = 0x4000_0000;
    let class = input_type & 0xF;
    let variation = input_type & 0xFF0;
    let kind = match (class, variation) {
        (CLASS_NUMBER, _) => FieldKind::Number,
        (CLASS_PHONE, _) => FieldKind::Phone,
        (CLASS_TEXT, 0x10) => FieldKind::Url,
        (CLASS_TEXT, 0x20 | 0xd0) => FieldKind::Email,
        (CLASS_TEXT, 0x80 | 0x90 | 0xe0) => FieldKind::Password,
        _ => FieldKind::Text,
    };
    let action = if !label.is_empty() {
        label
    } else if ime_options & NO_ENTER_ACTION != 0 {
        String::new()
    } else {
        match ime_options & 0xFF {
            2 => "Aller",
            3 => "Chercher",
            4 => "Envoyer",
            5 => "Suivant",
            6 => "OK",
            7 => "Préc.",
            _ => "",
        }
        .to_string()
    };
    Field {
        kind,
        action,
        auto_caps: kind == FieldKind::Text,
        suggest: kind == FieldKind::Text && input_type & NO_SUGGESTIONS == 0,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_clavier_ClavierService_nCreate(
    mut env: JNIEnv,
    _this: JObject,
    dir: JString,
    density: jfloat,
) -> jlong {
    let dir = PathBuf::from(string(&mut env, &dir));
    let mut kb = Keyboard::new(density.max(0.75));
    kb.theme = config::load(&dir).theme;
    let ime = Box::new(Ime { kb, gfx: None, window: std::ptr::null_mut(), text: Text::new(), dir, last: clock() });
    Box::into_raw(ime) as jlong
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_clavier_ClavierService_nDestroy(_env: JNIEnv, _this: JObject, h: jlong) {
    if h != 0 {
        let mut ime = unsafe { Box::from_raw(h as *mut Ime) };
        ime.release_window();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_clavier_ClavierService_nSurface(
    env: JNIEnv,
    _this: JObject,
    h: jlong,
    surface: JObject,
) {
    let Some(ime) = (unsafe { ime(h) }) else { return };
    ime.release_window();
    if surface.is_null() {
        return;
    }
    let win = unsafe { ANativeWindow_fromSurface(env.get_raw(), surface.as_raw()) };
    if win.is_null() {
        return;
    }
    ime.window = win;
    match ime.gfx.as_mut() {
        Some(g) => g.attach(win),
        None => ime.gfx = Gfx::new(win, 0),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_clavier_ClavierService_nSize(
    _env: JNIEnv,
    _this: JObject,
    h: jlong,
    w: jint,
    height: jint,
    bottom: jint,
) {
    let Some(ime) = (unsafe { ime(h) }) else { return };
    let dp = ime.kb.dp;
    ime.kb.set_size(w as f32, height as f32, dp, bottom as f32);
    if let Some(g) = ime.gfx.as_mut() {
        g.r.resize(w, height);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_clavier_ClavierService_nHeight(_env: JNIEnv, _this: JObject, h: jlong) -> jint {
    unsafe { ime(h) }.map_or(0, |ime| ime.kb.content_height().round() as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_clavier_ClavierService_nStart(
    mut env: JNIEnv,
    this: JObject,
    h: jlong,
    input_type: jint,
    ime_options: jint,
    label: JString,
) {
    let Some(ime) = (unsafe { ime(h) }) else { return };
    let label = string(&mut env, &label);
    ime.kb.theme = config::load(&ime.dir).theme;
    ime.kb.start(field(input_type, ime_options, label));
    refresh(&mut env, &this, ime);
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_clavier_ClavierService_nRefresh(mut env: JNIEnv, this: JObject, h: jlong) {
    let Some(ime) = (unsafe { ime(h) }) else { return };
    refresh(&mut env, &this, ime);
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_clavier_ClavierService_nTouch(
    mut env: JNIEnv,
    this: JObject,
    h: jlong,
    action: jint,
    id: jint,
    x: jfloat,
    y: jfloat,
) {
    let Some(ime) = (unsafe { ime(h) }) else { return };
    match action {
        0 | 5 => ime.kb.touch_down(id, x, y),
        2 => ime.kb.touch_move(id, x, y),
        1 | 6 => ime.kb.touch_up(id, x, y),
        3 => ime.kb.touch_cancel(),
        _ => {}
    }
    apply(&mut env, &this, ime);
}

#[no_mangle]
pub extern "system" fn Java_com_prisme_clavier_ClavierService_nFrame(mut env: JNIEnv, this: JObject, h: jlong) -> jboolean {
    let Some(ime) = (unsafe { ime(h) }) else { return JNI_FALSE };
    let now = clock();
    let dt = now - ime.last;
    ime.last = now;
    ime.kb.update(dt);
    apply(&mut env, &this, ime);
    if let Some(g) = ime.gfx.as_mut().filter(|g| g.has_surface()) {
        let (w, h) = g.size();
        g.r.resize(w, h);
        ime.kb.draw(&mut g.r, &mut ime.text);
        g.swap();
    }
    if ime.kb.needs_frame() {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}
