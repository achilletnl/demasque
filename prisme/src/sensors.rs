//! Accéléromètre (NDK) lu dans un thread dédié : donne l'inclinaison du téléphone
//! pour faire bouger les reflets du verre et « tanguer » le liquide.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

#[repr(C)]
struct ASensorEvent {
    version: i32,
    sensor: i32,
    typ: i32,
    reserved0: i32,
    timestamp: i64,
    data: [f32; 16],
    flags: u32,
    reserved1: [i32; 3],
}

#[link(name = "android")]
extern "C" {
    fn ASensorManager_getInstance() -> *mut c_void;
    fn ASensorManager_getDefaultSensor(m: *mut c_void, typ: i32) -> *const c_void;
    fn ASensorManager_createEventQueue(
        m: *mut c_void,
        looper: *mut c_void,
        ident: i32,
        cb: *const c_void,
        data: *mut c_void,
    ) -> *mut c_void;
    fn ASensorEventQueue_enableSensor(q: *mut c_void, s: *const c_void) -> i32;
    fn ASensorEventQueue_disableSensor(q: *mut c_void, s: *const c_void) -> i32;
    fn ASensorEventQueue_setEventRate(q: *mut c_void, s: *const c_void, usec: i32) -> i32;
    fn ASensorEventQueue_getEvents(q: *mut c_void, ev: *mut ASensorEvent, count: usize) -> isize;
    fn ALooper_prepare(opts: i32) -> *mut c_void;
    fn ALooper_pollOnce(timeout: i32, fd: *mut i32, events: *mut i32, data: *mut *mut c_void) -> i32;
}

const TYPE_ACCELEROMETER: i32 = 1;

#[derive(Default)]
struct Shared {
    x: AtomicU32,
    y: AtomicU32,
    active: AtomicBool,
}

/// Inclinaison lissée, en g (≈ -1..1 sur chaque axe).
pub struct Tilt {
    shared: Arc<Shared>,
}

impl Tilt {
    pub fn start() -> Self {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        std::thread::Builder::new()
            .name("prisme-capteurs".into())
            .spawn(move || unsafe { run(s) })
            .ok();
        Tilt { shared }
    }

    pub fn set_active(&self, on: bool) {
        self.shared.active.store(on, Ordering::Relaxed);
    }

    pub fn get(&self) -> (f32, f32) {
        (
            f32::from_bits(self.shared.x.load(Ordering::Relaxed)),
            f32::from_bits(self.shared.y.load(Ordering::Relaxed)),
        )
    }
}

unsafe fn run(s: Arc<Shared>) {
    let looper = ALooper_prepare(0);
    let mgr = ASensorManager_getInstance();
    if mgr.is_null() {
        return;
    }
    let sensor = ASensorManager_getDefaultSensor(mgr, TYPE_ACCELEROMETER);
    if sensor.is_null() {
        log::info!("Pas d'accéléromètre");
        return;
    }
    let q = ASensorManager_createEventQueue(mgr, looper, 1, std::ptr::null(), std::ptr::null_mut());
    if q.is_null() {
        return;
    }
    let mut enabled = false;
    let (mut fx, mut fy) = (0.0f32, 0.0f32);
    let mut buf: [ASensorEvent; 8] = std::mem::zeroed();
    loop {
        let want = s.active.load(Ordering::Relaxed);
        if want != enabled {
            if want {
                ASensorEventQueue_enableSensor(q, sensor);
                ASensorEventQueue_setEventRate(q, sensor, 20_000);
            } else {
                ASensorEventQueue_disableSensor(q, sensor);
            }
            enabled = want;
        }
        ALooper_pollOnce(
            if enabled { 100 } else { 400 },
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        loop {
            let n = ASensorEventQueue_getEvents(q, buf.as_mut_ptr(), buf.len());
            if n <= 0 {
                break;
            }
            for e in &buf[..n as usize] {
                // Repère écran (portrait) : x vers la droite, y vers le haut.
                let (ax, ay) = (e.data[0] / 9.81, e.data[1] / 9.81);
                fx += (-ax - fx) * 0.12;
                fy += (ay - fy) * 0.12;
            }
            s.x.store(fx.clamp(-1.0, 1.0).to_bits(), Ordering::Relaxed);
            s.y.store(fy.clamp(-1.0, 1.0).to_bits(), Ordering::Relaxed);
        }
    }
}
