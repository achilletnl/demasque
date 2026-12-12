//! Pont JNI vers le framework Android : apps installées, icônes, lancement,
//! réglages système, batterie, vibration, panneau de notifications.

use crate::platform::{AppInfo, Platform};
use android_activity::AndroidApp;
use jni::objects::{GlobalRef, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};

type R<T> = jni::errors::Result<T>;

pub struct Jni {
    vm: JavaVM,
    activity: GlobalRef,
    app: AndroidApp,
    own_package: String,
    tilt: crate::sensors::Tilt,
}

const FLAG_NEW_TASK: i32 = 0x1000_0000;
const FLAG_RESET_TASK: i32 = 0x0020_0000;

fn jstr(env: &mut JNIEnv, o: JObject) -> String {
    if o.is_null() {
        return String::new();
    }
    let s = JString::from(o);
    env.get_string(&s).map(|s| s.into()).unwrap_or_default()
}

impl Jni {
    pub fn new(app: &AndroidApp) -> Self {
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM) }.expect("JavaVM");
        let act = unsafe { JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
        let (activity, own_package) = {
            let mut env = vm.attach_current_thread_permanently().expect("attach");
            let g = env.new_global_ref(&act).expect("global ref");
            let pkg = env
                .call_method(&act, "getPackageName", "()Ljava/lang/String;", &[])
                .and_then(|v| v.l())
                .map(|o| jstr(&mut env, o))
                .unwrap_or_default();
            (g, pkg)
        };
        Jni { vm, activity, app: app.clone(), own_package, tilt: crate::sensors::Tilt::start() }
    }

    /// Exécute `f` dans un cadre local JNI ; en cas d'exception Java, on la nettoie.
    fn run<T>(&self, what: &str, f: impl FnOnce(&mut JNIEnv, &JObject) -> R<T>) -> Option<T> {
        let mut env = self.vm.attach_current_thread_permanently().ok()?;
        let act = self.activity.as_obj();
        let res = env.with_local_frame(64, |env| f(env, act));
        match res {
            Ok(v) => Some(v),
            Err(e) => {
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_describe();
                    let _ = env.exception_clear();
                }
                log::warn!("JNI {what} : {e}");
                None
            }
        }
    }

    fn pm<'a>(env: &mut JNIEnv<'a>, act: &JObject) -> R<JObject<'a>> {
        env.call_method(act, "getPackageManager", "()Landroid/content/pm/PackageManager;", &[])?.l()
    }

    fn component<'a>(env: &mut JNIEnv<'a>, pkg: &str, cls: &str) -> R<JObject<'a>> {
        let p = env.new_string(pkg)?;
        let c = env.new_string(cls)?;
        env.new_object(
            "android/content/ComponentName",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[(&p).into(), (&c).into()],
        )
    }

    fn start(env: &mut JNIEnv, act: &JObject, intent: &JObject) -> R<()> {
        env.call_method(act, "startActivity", "(Landroid/content/Intent;)V", &[intent.into()])?;
        Ok(())
    }

    fn service<'a>(env: &mut JNIEnv<'a>, act: &JObject, name: &str) -> R<JObject<'a>> {
        let n = env.new_string(name)?;
        env.call_method(act, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[(&n).into()])?.l()
    }
}

impl Platform for Jni {
    fn own_package(&self) -> &str {
        &self.own_package
    }

    fn tilt(&self) -> (f32, f32) {
        self.tilt.get()
    }

    fn set_sensors(&self, on: bool) {
        self.tilt.set_active(on);
    }

    fn show_keyboard(&self, show: bool) {
        if show {
            self.app.show_soft_input(true);
        } else {
            self.app.hide_soft_input(false);
        }
    }

    /// Liste les activités lançables (catégorie LAUNCHER).
    fn list_apps(&self) -> Vec<AppInfo> {
        self.run("list_apps", |env, act| {
            let pm = Self::pm(env, act)?;
            let action = env.new_string("android.intent.action.MAIN")?;
            let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[(&action).into()])?;
            let cat = env.new_string("android.intent.category.LAUNCHER")?;
            env.call_method(&intent, "addCategory", "(Ljava/lang/String;)Landroid/content/Intent;", &[(&cat).into()])?;
            let list = env
                .call_method(
                    &pm,
                    "queryIntentActivities",
                    "(Landroid/content/Intent;I)Ljava/util/List;",
                    &[(&intent).into(), JValue::Int(0)],
                )?
                .l()?;
            let n = env.call_method(&list, "size", "()I", &[])?.i()?;
            let mut out = Vec::with_capacity(n as usize);
            for i in 0..n {
                let item = env.with_local_frame(16, |env| -> R<AppInfo> {
                    let ri = env.call_method(&list, "get", "(I)Ljava/lang/Object;", &[JValue::Int(i)])?.l()?;
                    let ai = env.get_field(&ri, "activityInfo", "Landroid/content/pm/ActivityInfo;")?.l()?;
                    let pkg = env.get_field(&ai, "packageName", "Ljava/lang/String;")?.l()?;
                    let name = env.get_field(&ai, "name", "Ljava/lang/String;")?.l()?;
                    let label = env
                        .call_method(
                            &ri,
                            "loadLabel",
                            "(Landroid/content/pm/PackageManager;)Ljava/lang/CharSequence;",
                            &[(&pm).into()],
                        )?
                        .l()?;
                    let label = env.call_method(&label, "toString", "()Ljava/lang/String;", &[])?.l()?;
                    Ok(AppInfo { pkg: jstr(env, pkg), cls: jstr(env, name), label: jstr(env, label) })
                });
                match item {
                    Ok(a) => out.push(a),
                    Err(_) => {
                        let _ = env.exception_clear();
                    }
                }
            }
            Ok(out)
        })
        .unwrap_or_default()
    }

    /// Rend l'icône d'une activité en RGBA prémultiplié (size × size).
    fn load_icon(&self, pkg: &str, cls: &str, size: i32) -> Option<Vec<u8>> {
        self.run("load_icon", |env, act| {
            let pm = Self::pm(env, act)?;
            let cn = Self::component(env, pkg, cls)?;
            let d = env
                .call_method(
                    &pm,
                    "getActivityIcon",
                    "(Landroid/content/ComponentName;)Landroid/graphics/drawable/Drawable;",
                    &[(&cn).into()],
                )?
                .l()?;
            let cfg = env
                .get_static_field("android/graphics/Bitmap$Config", "ARGB_8888", "Landroid/graphics/Bitmap$Config;")?
                .l()?;
            let bmp = env
                .call_static_method(
                    "android/graphics/Bitmap",
                    "createBitmap",
                    "(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
                    &[JValue::Int(size), JValue::Int(size), (&cfg).into()],
                )?
                .l()?;
            let canvas = env.new_object("android/graphics/Canvas", "(Landroid/graphics/Bitmap;)V", &[(&bmp).into()])?;
            // Icône adaptative : on dessine nous-mêmes fond + premier plan sur toute la
            // surface (sans le masque du système) ; Prisme applique sa forme « squircle ».
            let adaptive = env.is_instance_of(&d, "android/graphics/drawable/AdaptiveIconDrawable")?;
            let draw = |env: &mut JNIEnv, dr: &JObject, l: i32, t: i32, r: i32, b: i32| -> R<()> {
                if dr.is_null() {
                    return Ok(());
                }
                env.call_method(
                    dr,
                    "setBounds",
                    "(IIII)V",
                    &[JValue::Int(l), JValue::Int(t), JValue::Int(r), JValue::Int(b)],
                )?;
                env.call_method(dr, "draw", "(Landroid/graphics/Canvas;)V", &[(&canvas).into()])?;
                Ok(())
            };
            if adaptive {
                // Calques de 108 dp dont 72 dp visibles : on déborde de 25 % de chaque côté.
                let e = size / 4;
                let bg = env.call_method(&d, "getBackground", "()Landroid/graphics/drawable/Drawable;", &[])?.l()?;
                let fg = env.call_method(&d, "getForeground", "()Landroid/graphics/drawable/Drawable;", &[])?.l()?;
                draw(env, &bg, -e, -e, size + e, size + e)?;
                draw(env, &fg, -e, -e, size + e, size + e)?;
            } else {
                // Ancienne icône : posée sur une plaque blanche, comme sur iOS.
                env.call_method(&canvas, "drawColor", "(I)V", &[JValue::Int(-1)])?;
                let m = size / 8;
                draw(env, &d, m, m, size - m, size - m)?;
            }
            let n = (size * size) as usize;
            let arr = env.new_int_array(n as i32)?;
            env.call_method(
                &bmp,
                "getPixels",
                "([IIIIIII)V",
                &[
                    (&arr).into(),
                    JValue::Int(0),
                    JValue::Int(size),
                    JValue::Int(0),
                    JValue::Int(0),
                    JValue::Int(size),
                    JValue::Int(size),
                ],
            )?;
            let mut px = vec![0i32; n];
            env.get_int_array_region(&arr, 0, &mut px)?;
            env.call_method(&bmp, "recycle", "()V", &[])?;
            let mut out = Vec::with_capacity(n * 4);
            for p in px {
                let p = p as u32;
                let a = (p >> 24) & 255;
                let pm = |c: u32| ((c * a + 127) / 255) as u8;
                out.extend_from_slice(&[pm((p >> 16) & 255), pm((p >> 8) & 255), pm(p & 255), a as u8]);
            }
            Ok(out)
        })
    }

    fn launch(&self, pkg: &str, cls: &str) -> bool {
        self.run("launch", |env, act| {
            let action = env.new_string("android.intent.action.MAIN")?;
            let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[(&action).into()])?;
            let cat = env.new_string("android.intent.category.LAUNCHER")?;
            env.call_method(&intent, "addCategory", "(Ljava/lang/String;)Landroid/content/Intent;", &[(&cat).into()])?;
            let cn = Self::component(env, pkg, cls)?;
            env.call_method(
                &intent,
                "setComponent",
                "(Landroid/content/ComponentName;)Landroid/content/Intent;",
                &[(&cn).into()],
            )?;
            env.call_method(
                &intent,
                "setFlags",
                "(I)Landroid/content/Intent;",
                &[JValue::Int(FLAG_NEW_TASK | FLAG_RESET_TASK)],
            )?;
            Self::start(env, act, &intent)
        })
        .is_some()
    }

    /// Ouvre une action système (ex. « android.settings.SETTINGS »), avec URI optionnelle.
    fn open(&self, action: &str, uri: Option<&str>) -> bool {
        self.run("open", |env, act| {
            let a = env.new_string(action)?;
            let intent = match uri {
                Some(u) => {
                    let us = env.new_string(u)?;
                    let uri = env
                        .call_static_method("android/net/Uri", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[(&us).into()])?
                        .l()?;
                    env.new_object(
                        "android/content/Intent",
                        "(Ljava/lang/String;Landroid/net/Uri;)V",
                        &[(&a).into(), (&uri).into()],
                    )?
                }
                None => env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[(&a).into()])?,
            };
            env.call_method(&intent, "setFlags", "(I)Landroid/content/Intent;", &[JValue::Int(FLAG_NEW_TASK)])?;
            Self::start(env, act, &intent)
        })
        .is_some()
    }

    /// Déroule le volet des notifications.
    fn expand_notifications(&self) {
        self.run("notifications", |env, act| {
            let sb = Self::service(env, act, "statusbar")?;
            env.call_method(&sb, "expandNotificationsPanel", "()V", &[])?;
            Ok(())
        });
    }

    /// (pourcentage, en charge)
    fn battery(&self) -> Option<(i32, bool)> {
        self.run("battery", |env, act| {
            let bm = Self::service(env, act, "batterymanager")?;
            let pct = env.call_method(&bm, "getIntProperty", "(I)I", &[JValue::Int(4)])?.i()?;
            let charging = env.call_method(&bm, "isCharging", "()Z", &[])?.z()?;
            Ok((pct, charging))
        })
    }

    /// Petite vibration haptique.
    fn haptic(&self, ms: i64) {
        self.run("haptic", |env, act| {
            let v = Self::service(env, act, "vibrator")?;
            if v.is_null() {
                return Ok(());
            }
            let effect = env
                .call_static_method(
                    "android/os/VibrationEffect",
                    "createOneShot",
                    "(JI)Landroid/os/VibrationEffect;",
                    &[JValue::Long(ms), JValue::Int(-1)],
                )?
                .l()?;
            env.call_method(&v, "vibrate", "(Landroid/os/VibrationEffect;)V", &[(&effect).into()])?;
            Ok(())
        });
    }

    /// Dimension système en px (ex. « status_bar_height »).
    fn system_dimen(&self, name: &str) -> i32 {
        self.run("dimen", |env, act| {
            let res = env.call_method(act, "getResources", "()Landroid/content/res/Resources;", &[])?.l()?;
            let n = env.new_string(name)?;
            let t = env.new_string("dimen")?;
            let p = env.new_string("android")?;
            let id = env
                .call_method(
                    &res,
                    "getIdentifier",
                    "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I",
                    &[(&n).into(), (&t).into(), (&p).into()],
                )?
                .i()?;
            if id == 0 {
                return Ok(0);
            }
            env.call_method(&res, "getDimensionPixelSize", "(I)I", &[JValue::Int(id)])?.i()
        })
        .unwrap_or(0)
    }
}
