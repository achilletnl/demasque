//! Écran « Prisme Clavier » : activer le clavier, le choisir, changer de thème, l'essayer.
//!
//! [`Setup`] est indépendant d'Android (dessiné aussi par l'aperçu PC) ; [`main`]
//! est la boucle Android de l'activité (NativeActivity).

use crate::render::{Glass, Renderer};
use crate::text::{Text, BOLD, LIGHT, MEDIUM};
use crate::ui::{THEMES, WHITE};
use crate::util::{clock, ease_out_back, inside};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Enable,
    Choose,
    Theme(usize),
    Try,
}

/// Ce que l'écran demande au système.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    OpenImeSettings,
    ImePicker,
    ShowKeyboard,
    SaveTheme(usize),
}

pub struct Setup {
    pub dp: f32,
    pub w: f32,
    pub h: f32,
    pub top: f32,
    pub bottom: f32,
    pub theme: usize,
    /// Prisme Clavier est activé dans les réglages du système.
    pub enabled: bool,
    /// Prisme Clavier est le clavier en cours.
    pub selected: bool,
    pub typed: String,
    pub typing: bool,
    hits: Vec<([f32; 4], Hit)>,
    down: Option<(Hit, f32, f32)>,
    out: Vec<Action>,
    t0: f32,
    ripples: Vec<[f32; 4]>,
    wall_for: (usize, i32, i32),
    awake_until: f32,
}

impl Setup {
    pub fn new(theme: usize) -> Self {
        Setup {
            dp: 2.0,
            w: 1.0,
            h: 1.0,
            top: 0.0,
            bottom: 0.0,
            theme,
            enabled: false,
            selected: false,
            typed: String::new(),
            typing: false,
            hits: vec![],
            down: None,
            out: vec![],
            t0: clock(),
            ripples: vec![],
            wall_for: (usize::MAX, 0, 0),
            awake_until: clock() + 1.5,
        }
    }

    pub fn take_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.out)
    }

    pub fn wake(&mut self) {
        self.awake_until = self.awake_until.max(clock() + 1.5);
    }

    pub fn needs_frame(&self) -> bool {
        self.down.is_some() || clock() < self.awake_until || self.typing
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().rev().find(|(r, _)| inside(r, x, y)).map(|(_, h)| *h)
    }

    pub fn pointer_down(&mut self, x: f32, y: f32) {
        self.wake();
        if self.ripples.len() >= 6 {
            self.ripples.remove(0);
        }
        self.ripples.push([x, y, clock(), 0.8]);
        self.down = self.hit(x, y).map(|h| (h, x, y));
    }

    pub fn pointer_up(&mut self, x: f32, y: f32) {
        self.wake();
        let Some((h, x0, y0)) = self.down.take() else { return };
        if (x - x0).hypot(y - y0) > 24.0 * self.dp || self.hit(x, y) != Some(h) {
            return;
        }
        match h {
            Hit::Enable => self.out.push(Action::OpenImeSettings),
            Hit::Choose => self.out.push(Action::ImePicker),
            Hit::Theme(i) => {
                self.theme = i;
                self.out.push(Action::SaveTheme(i));
                self.ripples.push([x, y, clock(), 2.0]);
            }
            Hit::Try => {
                self.typing = true;
                self.out.push(Action::ShowKeyboard);
            }
        }
    }

    pub fn key_char(&mut self, c: char) {
        self.typed.push(c);
        self.wake();
    }

    pub fn key_backspace(&mut self) {
        self.typed.pop();
        self.wake();
    }

    pub fn draw(&mut self, r: &mut Renderer, t: &mut Text) {
        let dp = self.dp;
        let (w, h) = (self.w, self.h);
        let now = clock();
        let colors = THEMES[self.theme % THEMES.len()].1;
        let acc = colors[4];
        r.dp = dp;
        r.time = now;
        r.wave_gain = 1.0;
        r.parallax = [0.0; 2];
        r.tilt = [0.0; 2];
        let th = 0.55 + 0.2 * (now * 0.3).sin();
        r.light_dir = [-th.sin(), th.cos()];
        self.ripples.retain(|rp| now - rp[2] < 2.5);
        r.ripples = [[0.0; 4]; 6];
        for (i, rp) in self.ripples.iter().enumerate().take(6) {
            r.ripples[i] = [rp[0], rp[1], now - rp[2], rp[3]];
        }
        let key = (self.theme, w as i32, h as i32);
        if self.wall_for != key {
            self.wall_for = key;
            r.render_wallpaper(4.0, &colors);
        }
        r.begin_frame(0.92);
        self.hits.clear();
        let appear = |delay: f32| ease_out_back(((now - self.t0 - delay) / 0.55).clamp(0.0, 1.0));

        // En-tête.
        let mut y = self.top + 34.0 * dp;
        t.draw_shadowed(r, "Prisme Clavier", w * 0.5, y, (34.0 * dp).round(), BOLD, WHITE, dp);
        y += 46.0 * dp;
        t.draw_shadowed(r, "Le clavier en verre liquide", w * 0.5, y, (16.0 * dp).round(), MEDIUM, [1.0, 1.0, 1.0, 0.85], dp);
        y += 40.0 * dp;

        // Petit clavier décoratif : trois rangées de touches de verre.
        let rows = ["azertyuiop", "qsdfghjklm", "wxcvbn"];
        let kw = (w - 48.0 * dp) / 10.0;
        let kh = 40.0 * dp;
        for (ri, row) in rows.iter().enumerate() {
            let n = row.chars().count() as f32;
            let x0 = w * 0.5 - (n * kw) * 0.5;
            for (ci, c) in row.chars().enumerate() {
                let a = appear(0.05 + (ri * 10 + ci) as f32 * 0.012);
                let s = 0.5 + 0.5 * a;
                let (kx, ky) = (x0 + ci as f32 * kw + 3.0 * dp, y + ri as f32 * (kh + 8.0 * dp));
                let (bw, bh) = ((kw - 6.0 * dp) * s, kh * s);
                let (bx, by) = (kx + (kw - 6.0 * dp - bw) * 0.5, ky + (kh - bh) * 0.5);
                let mut g = Glass::new(bx, by, bw, bh, 8.0 * dp, dp);
                g.bezel = 8.0 * dp;
                g.refract = 10.0 * dp;
                g.frost = 0.35;
                g.wave = 1.4 * dp;
                g.tint = [1.0, 1.0, 1.0, 0.12];
                g.alpha = a.min(1.0);
                r.glass(&g);
                r.alpha = a.min(1.0);
                let fs = (19.0 * dp).round();
                t.draw_centered(r, &c.to_string(), bx + bw * 0.5, by + bh * 0.5 - fs * 0.66, fs, LIGHT, WHITE);
                r.alpha = 1.0;
            }
        }
        y += 3.0 * (kh + 8.0 * dp) + 22.0 * dp;
        r.capture();

        // Étapes.
        let cw = w - 32.0 * dp;
        let ch = 74.0 * dp;
        let steps = [
            (Hit::Enable, "Activer Prisme Clavier", self.enabled, "Fait", "Touchez pour ouvrir les réglages"),
            (Hit::Choose, "Le choisir comme clavier", self.selected, "C'est votre clavier", "Touchez pour choisir"),
        ];
        for (i, (hit, title, done, ok, todo)) in steps.into_iter().enumerate() {
            let x = 16.0 * dp;
            let pressed = self.down.map(|d| d.0) == Some(hit);
            self.card(r, x, y, cw, ch, pressed, appear(0.25 + i as f32 * 0.06));
            let cx = x + 38.0 * dp;
            let cy = y + ch * 0.5;
            let rad = 15.0 * dp;
            if done {
                r.rect(cx - rad, cy - rad, rad * 2.0, rad * 2.0, rad, [acc[0], acc[1], acc[2], 1.0]);
                let c = [0.05, 0.05, 0.08, 1.0];
                r.line(cx - 6.0 * dp, cy, cx - 1.5 * dp, cy + 5.0 * dp, 2.4 * dp, c);
                r.line(cx - 1.5 * dp, cy + 5.0 * dp, cx + 7.0 * dp, cy - 5.5 * dp, 2.4 * dp, c);
            } else {
                r.stroke(cx - rad, cy - rad, rad * 2.0, rad * 2.0, rad, 2.0 * dp, WHITE);
                let fs = (15.0 * dp).round();
                t.draw_centered(r, &(i + 1).to_string(), cx, cy - fs * 0.66, fs, BOLD, WHITE);
            }
            let tx = x + 68.0 * dp;
            t.draw(r, title, tx, y + 16.0 * dp, (17.0 * dp).round(), BOLD, WHITE);
            let sub = if done { ok } else { todo };
            let sc = if done { [acc[0], acc[1], acc[2], 1.0] } else { [1.0, 1.0, 1.0, 0.7] };
            t.draw(r, sub, tx, y + 42.0 * dp, (14.0 * dp).round(), MEDIUM, sc);
            self.hits.push(([x, y, cw, ch], hit));
            y += ch + 12.0 * dp;
        }

        // Thèmes.
        let th_h = 104.0 * dp;
        self.card(r, 16.0 * dp, y, cw, th_h, false, appear(0.37));
        t.draw(r, "Thème", 32.0 * dp, y + 14.0 * dp, (17.0 * dp).round(), BOLD, WHITE);
        let n = THEMES.len();
        let d = 40.0 * dp;
        let step = (cw - 32.0 * dp) / n as f32;
        for (i, (name, c)) in THEMES.iter().enumerate() {
            let cx = 32.0 * dp + step * (i as f32 + 0.5);
            let cy = y + 62.0 * dp;
            let sel = i == self.theme;
            let s = if sel { 1.1 } else { 0.92 };
            let dd = d * s;
            r.shadow(cx - dd * 0.5, cy - dd * 0.5 + 3.0 * dp, dd, dd, dd * 0.5, 8.0 * dp, [0.0, 0.0, 0.0, 0.3]);
            r.rect(cx - dd * 0.5, cy - dd * 0.5, dd, dd, dd * 0.5, [c[2][0], c[2][1], c[2][2], 1.0]);
            r.rect(cx - dd * 0.3, cy - dd * 0.3, dd * 0.6, dd * 0.6, dd * 0.3, [c[4][0], c[4][1], c[4][2], 1.0]);
            if sel {
                let e = dd + 8.0 * dp;
                r.stroke(cx - e * 0.5, cy - e * 0.5, e, e, e * 0.5, 2.2 * dp, WHITE);
            }
            self.hits.push(([cx - step * 0.5, cy - d * 0.7, step, d * 1.4], Hit::Theme(i)));
            let _ = name;
        }
        y += th_h + 12.0 * dp;

        // Zone d'essai.
        let try_h = 64.0 * dp;
        let pressed = self.down.map(|d| d.0) == Some(Hit::Try);
        self.card(r, 16.0 * dp, y, cw, try_h, pressed, appear(0.45));
        let fs = (16.0 * dp).round();
        let blink = (now * 2.0).fract() < 0.55;
        if self.typed.is_empty() && !self.typing {
            t.draw(r, "Touchez ici pour essayer…", 32.0 * dp, y + try_h * 0.5 - fs * 0.66, fs, MEDIUM, [1.0, 1.0, 1.0, 0.65]);
        } else {
            let shown = t.ellipsize(&self.typed.chars().rev().collect::<String>(), fs, MEDIUM, cw - 48.0 * dp);
            let shown: String = shown.chars().rev().collect();
            let tw = t.draw(r, &shown, 32.0 * dp, y + try_h * 0.5 - fs * 0.66, fs, MEDIUM, WHITE);
            if self.typing && blink {
                r.rect(32.0 * dp + tw + 2.0 * dp, y + try_h * 0.5 - 11.0 * dp, 2.0 * dp, 22.0 * dp, 1.0 * dp, [acc[0], acc[1], acc[2], 1.0]);
            }
        }
        self.hits.push(([16.0 * dp, y, cw, try_h], Hit::Try));
        r.end_frame();
    }

    #[allow(clippy::too_many_arguments)]
    fn card(&self, r: &mut Renderer, x: f32, y: f32, w: f32, h: f32, pressed: bool, a: f32) {
        let dp = self.dp;
        let s = (0.9 + 0.1 * a) * if pressed { 0.97 } else { 1.0 };
        let (cw, ch) = (w * s, h * s);
        let (cx, cy) = (x + (w - cw) * 0.5, y + (h - ch) * 0.5);
        r.shadow(cx, cy + 8.0 * dp, cw, ch, 24.0 * dp, 22.0 * dp, [0.0, 0.0, 0.0, 0.22 * a.min(1.0)]);
        let mut g = Glass::new(cx, cy, cw, ch, 24.0 * dp, dp);
        g.bezel = 18.0 * dp;
        g.refract = 22.0 * dp;
        g.frost = 0.8;
        g.wave = 1.6 * dp;
        g.tint = [0.02, 0.02, 0.05, if pressed { 0.36 } else { 0.24 }];
        g.alpha = a.min(1.0);
        r.glass(&g);
    }
}

/// Boucle de l'activité « Prisme Clavier » (Android).
#[cfg(target_os = "android")]
pub fn main(app: android_activity::AndroidApp) {
    use crate::android::Jni;
    use crate::gfx::Gfx;
    use crate::platform::Platform;
    use android_activity::input::{InputEvent, KeyAction, KeyMapChar, Keycode, MotionAction};
    use android_activity::{InputStatus, MainEvent, PollEvent};
    use std::time::Duration;

    let jni = Jni::new(&app);
    let dir = app.internal_data_path().unwrap_or_else(|| std::path::PathBuf::from("."));
    let mut s = Setup::new(super::config::load(&dir).theme);
    let mut text = Text::new();
    let mut gfx: Option<Gfx> = None;
    let mut window = None;
    let mut running = true;
    let mut visible = false;
    let mut dirty = true;
    let mut combining = None;
    let me = jni.own_package().to_string();
    let check = |s: &mut Setup| {
        s.enabled = jni.secure_setting("enabled_input_methods").contains(&format!("{me}/"));
        s.selected = jni.secure_setting("default_input_method").starts_with(&format!("{me}/"));
    };

    while running {
        let active = visible && gfx.as_ref().is_some_and(|g| g.has_surface());
        let timeout = if active && (dirty || s.needs_frame()) { Duration::from_millis(0) } else { Duration::from_millis(500) };
        app.poll_events(Some(timeout), |event| {
            if let PollEvent::Main(ev) = event {
                match ev {
                    MainEvent::InitWindow { .. } => {
                        if let Some(win) = app.native_window() {
                            let ptr = win.ptr().as_ptr() as *mut std::ffi::c_void;
                            match gfx.as_mut() {
                                Some(g) => g.attach(ptr),
                                None => gfx = Gfx::new(ptr, 1),
                            }
                            window = Some(win);
                        }
                        dirty = true;
                    }
                    MainEvent::TerminateWindow { .. } => {
                        if let Some(g) = gfx.as_mut() {
                            g.detach();
                        }
                        window = None;
                    }
                    MainEvent::Resume { .. } | MainEvent::GainedFocus => {
                        visible = true;
                        check(&mut s);
                        s.top = jni.system_dimen("status_bar_height") as f32;
                        s.bottom = jni.system_dimen("navigation_bar_height") as f32;
                        s.wake();
                        dirty = true;
                    }
                    MainEvent::Pause => visible = false,
                    MainEvent::Destroy => running = false,
                    MainEvent::WindowResized { .. } | MainEvent::RedrawNeeded { .. } | MainEvent::ConfigChanged { .. } => {
                        dirty = true
                    }
                    _ => {}
                }
            }
        });
        if let Ok(mut iter) = app.input_events_iter() {
            while iter.next(|ev| match ev {
                InputEvent::MotionEvent(m) => {
                    let p = m.pointer_at_index(m.pointer_index());
                    match m.action() {
                        MotionAction::Down => s.pointer_down(p.x(), p.y()),
                        MotionAction::Up => s.pointer_up(p.x(), p.y()),
                        MotionAction::Cancel => s.pointer_up(-1e6, -1e6),
                        _ => {}
                    }
                    dirty = true;
                    InputStatus::Handled
                }
                InputEvent::KeyEvent(k) => {
                    if k.action() != KeyAction::Down {
                        return if k.key_code() == Keycode::Back && s.typing { InputStatus::Handled } else { InputStatus::Unhandled };
                    }
                    match k.key_code() {
                        Keycode::Back if s.typing => {
                            s.typing = false;
                            jni.show_keyboard(false);
                        }
                        Keycode::Back => return InputStatus::Unhandled,
                        Keycode::Del => s.key_backspace(),
                        Keycode::Enter => s.key_char(' '),
                        code => {
                            if let Ok(map) = app.device_key_character_map(k.device_id()) {
                                match map.get(code, k.meta_state()) {
                                    Ok(KeyMapChar::Unicode(c)) => {
                                        let c = match combining.take() {
                                            Some(a) => map.get_dead_char(a, c).ok().flatten().unwrap_or(c),
                                            None => c,
                                        };
                                        s.key_char(c);
                                    }
                                    Ok(KeyMapChar::CombiningAccent(a)) => combining = Some(a),
                                    _ => {}
                                }
                            }
                        }
                    }
                    dirty = true;
                    InputStatus::Handled
                }
                _ => InputStatus::Unhandled,
            }) {}
        }
        for a in s.take_actions() {
            match a {
                Action::OpenImeSettings => {
                    jni.open("android.settings.INPUT_METHOD_SETTINGS", None);
                }
                Action::ImePicker => jni.ime_picker(),
                Action::ShowKeyboard => jni.show_keyboard(true),
                Action::SaveTheme(t) => super::config::save(&dir, &super::config::Config { theme: t }),
            }
        }
        let Some(g) = gfx.as_mut() else { continue };
        if !g.has_surface() || !visible || !(dirty || s.needs_frame()) {
            continue;
        }
        dirty = false;
        let (w, h) = g.size();
        g.r.resize(w, h);
        let dp = app.config().density().map_or(2.0, |d| d as f32 / 160.0);
        s.dp = dp;
        s.w = w as f32;
        s.h = h as f32;
        s.draw(&mut g.r, &mut text);
        g.swap();
    }
    drop(window);
}
