//! Prisme — launcher Android écrit en Rust, interface « verre liquide ».

pub mod clavier;
pub mod platform;
pub mod render;
pub mod shaders;
pub mod text;
pub mod ui;
pub mod util;
pub mod web;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod gfx;
#[cfg(target_os = "android")]
mod sensors;

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    use android_activity::input::{InputEvent, KeyAction, KeyMapChar, Keycode, MotionAction};
    use android_activity::{InputStatus, MainEvent, PollEvent};
    use crate::platform::Platform;
    use std::time::{Duration, Instant};

    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("Prisme"),
    );
    log::info!("Prisme démarre");

    let jni = android::Jni::new(&app);
    // Une seule bibliothèque pour plusieurs applis : l'activité dépend du paquet.
    if jni.own_package().ends_with(".clavier") {
        drop(jni);
        return clavier::reglages::main(app);
    }
    let mut ui = ui::Ui::new(app.internal_data_path());
    let mut text = text::Text::new();
    let mut gfx: Option<gfx::Gfx> = None;
    let mut window = None;
    let mut visible = false;
    let mut running = true;
    let mut combining: Option<char> = None;
    let mut last = Instant::now();
    ui.refresh_apps(&jni);

    while running {
        let active = visible && gfx.as_ref().is_some_and(|g| g.has_surface());
        let timeout = if active && ui.needs_frame() {
            Duration::ZERO
        } else {
            // Accueil visible : on réveille souvent pour suivre l'inclinaison.
            Duration::from_millis(if active { 200 } else { 1000 })
        };

        app.poll_events(Some(timeout), |event| {
            if let PollEvent::Main(ev) = event {
                match ev {
                    MainEvent::InitWindow { .. } => {
                        if let Some(win) = app.native_window() {
                            let ptr = win.ptr().as_ptr() as *mut std::ffi::c_void;
                            match gfx.as_mut() {
                                Some(g) => g.attach(ptr),
                                None => gfx = gfx::Gfx::new(ptr, 1),
                            }
                            // Garde la fenêtre vivante tant que la surface EGL l'utilise.
                            window = Some(win);
                        }
                        ui.redraw = true;
                    }
                    MainEvent::TerminateWindow { .. } => {
                        if let Some(g) = gfx.as_mut() {
                            g.detach();
                        }
                        window = None;
                    }
                    MainEvent::Resume { .. } => {
                        visible = true;
                        ui.on_resume(&jni);
                        jni.set_sensors(true);
                    }
                    MainEvent::Pause => {
                        visible = false;
                        jni.set_sensors(false);
                    }
                    MainEvent::GainedFocus => {
                        visible = true;
                        ui.redraw = true;
                    }
                    MainEvent::WindowResized { .. }
                    | MainEvent::ConfigChanged { .. }
                    | MainEvent::RedrawNeeded { .. }
                    | MainEvent::InsetsChanged { .. }
                    | MainEvent::ContentRectChanged { .. } => ui.redraw = true,
                    MainEvent::Destroy => running = false,
                    _ => {}
                }
            }
        });

        // Entrées tactiles et clavier.
        if let Ok(mut iter) = app.input_events_iter() {
            loop {
                let more = iter.next(|ev| match ev {
                    InputEvent::MotionEvent(m) => {
                        match m.action() {
                            MotionAction::Down => {
                                let p = m.pointer_at_index(0);
                                ui.pointer_down(p.pointer_id(), p.x(), p.y());
                            }
                            MotionAction::Move => {
                                for p in m.pointers() {
                                    ui.pointer_move(p.pointer_id(), p.x(), p.y(), &jni);
                                }
                            }
                            MotionAction::Up | MotionAction::PointerUp => {
                                let p = m.pointer_at_index(m.pointer_index());
                                ui.pointer_up(p.pointer_id(), p.x(), p.y(), &jni);
                            }
                            MotionAction::Cancel => ui.pointer_cancel(),
                            _ => {}
                        }
                        InputStatus::Handled
                    }
                    InputEvent::KeyEvent(k) => {
                        let code = k.key_code();
                        if code == Keycode::Back {
                            if k.action() == KeyAction::Up {
                                ui.key_back(&jni);
                            }
                            return InputStatus::Handled;
                        }
                        if !ui.searching() {
                            return InputStatus::Unhandled;
                        }
                        if k.action() == KeyAction::Down {
                            match code {
                                Keycode::Del => ui.key_backspace(),
                                Keycode::Enter | Keycode::NumpadEnter => ui.key_enter(&jni),
                                _ => {
                                    if let Ok(map) = app.device_key_character_map(k.device_id()) {
                                        match map.get(code, k.meta_state()) {
                                            Ok(KeyMapChar::Unicode(c)) => {
                                                let c = match combining.take() {
                                                    Some(a) => map.get_dead_char(a, c).ok().flatten().unwrap_or(c),
                                                    None => c,
                                                };
                                                ui.key_char(c);
                                            }
                                            Ok(KeyMapChar::CombiningAccent(a)) => combining = Some(a),
                                            _ => {}
                                        }
                                    }
                                }
                            }
                        }
                        InputStatus::Handled
                    }
                    _ => InputStatus::Unhandled,
                });
                if !more {
                    break;
                }
            }
        }

        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;

        let Some(g) = gfx.as_mut() else { continue };
        if !g.has_surface() || !visible && !ui.redraw {
            continue;
        }
        let (w, h) = g.size();
        ui.set_metrics(w, h, app.config().density(), &jni);
        g.r.resize(w, h);
        ui.update(dt, &jni, &mut g.r);
        let minute = ui.minute_changed();
        if ui.needs_frame() || minute {
            ui.draw(&mut g.r, &mut text);
            g.swap();
        }
    }
    drop(window);
}
