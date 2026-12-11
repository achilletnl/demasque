//! Interface du launcher Prisme.
//!
//! - Accueil : grande horloge, puce batterie, apps favorites en « orbes » de verre
//!   disposées en nid d'abeille, et un dock flottant en verre liquide.
//! - Bibliothèque : feuille de verre qui monte du bas (glisser vers le haut),
//!   recherche, suggestions (apps les plus utilisées), sections A–Z et index latéral.
//! - Appui long : menus contextuels en verre (épingler, déplacer, infos, désinstaller).
//! - Gestes : haut = bibliothèque, bas = notifications, gauche/droite = changer de fond.

use crate::platform::Platform;
use crate::render::{Glass, IconSlot, Renderer, Rgba, Xform, ICON_PX};
use crate::text::{Text, BOLD, LIGHT, MEDIUM};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Instant;

const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];
const MAX_FAVS: usize = 14;

pub const THEMES: [(&str, [[f32; 3]; 4]); 6] = [
    ("Aurore", [[0.36, 0.13, 0.72], [0.93, 0.32, 0.62], [0.13, 0.40, 0.95], [0.98, 0.63, 0.36]]),
    ("Lagon", [[0.02, 0.30, 0.50], [0.08, 0.70, 0.72], [0.12, 0.22, 0.65], [0.50, 0.88, 0.78]]),
    ("Braise", [[0.50, 0.07, 0.20], [0.97, 0.43, 0.15], [0.32, 0.05, 0.42], [1.00, 0.72, 0.30]]),
    ("Forêt", [[0.03, 0.28, 0.20], [0.30, 0.65, 0.32], [0.04, 0.18, 0.32], [0.75, 0.82, 0.42]]),
    ("Minuit", [[0.03, 0.04, 0.12], [0.22, 0.12, 0.48], [0.04, 0.14, 0.34], [0.55, 0.30, 0.78]]),
    ("Sorbet", [[0.95, 0.45, 0.55], [0.55, 0.45, 0.95], [1.00, 0.70, 0.45], [0.35, 0.75, 0.90]]),
];

const DAYS: [&str; 7] = ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"];
const MONTHS: [&str; 12] = [
    "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre",
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    None,
    HomeBg,
    Clock,
    Battery,
    Fav(usize),
    DockApps,
    DockSettings,
    DockTheme,
    LibBg,
    LibApp(usize),
    Scrubber,
    SearchBar,
    SearchClear,
    MenuBg,
    MenuItem(usize),
}

#[derive(Clone, Debug)]
enum Action {
    Pin(String),
    Unpin(String),
    MoveFav(String, i32),
    Info(String),
    Uninstall(String),
    NextTheme,
    HomeSettings,
    Settings,
    OpenLibrary,
}

struct Menu {
    title: String,
    icon: Option<String>,
    items: Vec<(String, Action, bool)>,
    ax: f32,
    ay: f32,
    t: f32,
    closing: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    Sheet,
    Scroll,
    Scrub,
    Notif,
    Swipe,
}

struct Touch {
    down: bool,
    id: i32,
    x0: f32,
    y0: f32,
    x: f32,
    y: f32,
    t0: f32,
    target: Target,
    moved: bool,
    long_fired: bool,
    drag: Drag,
    samples: VecDeque<(f32, f32, f32)>,
    sheet0: f32,
    scroll0: f32,
}

struct AppEntry {
    key: String,
    pkg: String,
    cls: String,
    label: String,
    folded: String,
    letter: char,
}

enum LibKind {
    Header(String),
    App(usize),
}

struct LibItem {
    kind: LibKind,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Default)]
struct LibLayout {
    items: Vec<LibItem>,
    total: f32,
    sections: Vec<(char, f32)>,
}

pub struct Ui {
    pub dp: f32,
    w: f32,
    h: f32,
    top: f32,
    bottom: f32,
    apps: Vec<AppEntry>,
    icons: HashMap<String, IconSlot>,
    icon_failed: HashSet<String>,
    favorites: Vec<String>,
    usage: HashMap<String, u32>,
    theme: usize,
    colors: [[f32; 3]; 4],
    cfg_path: Option<PathBuf>,
    has_cfg: bool,
    sheet: f32,
    sheet_v: f32,
    sheet_target: f32,
    scroll: f32,
    scroll_v: f32,
    search: String,
    search_on: bool,
    menu: Option<Menu>,
    touch: Touch,
    hits: Vec<([f32; 4], Target)>,
    lib: LibLayout,
    press_amt: f32,
    start: Instant,
    wall_time: f32,
    awake_until: f32,
    battery: Option<(i32, bool)>,
    battery_at: f32,
    toast: Option<(String, f32)>,
    scrub: Option<(char, f32)>,
    swipe_dx: f32,
    last_minute: i32,
    last_wall: (f32, [[f32; 3]; 4], i32, i32),
    launched: bool,
    metrics_ok: bool,
    pub redraw: bool,
}

fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'œ' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            _ => c,
        })
        .collect()
}

fn letter_of(folded: &str) -> char {
    match folded.chars().find(|c| !c.is_whitespace()) {
        Some(c) if c.is_ascii_alphabetic() => c.to_ascii_uppercase(),
        _ => '#',
    }
}

struct LocalTime {
    hour: i32,
    min: i32,
    wday: usize,
    mday: i32,
    mon: usize,
}

fn local_time() -> LocalTime {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        LocalTime {
            hour: tm.tm_hour,
            min: tm.tm_min,
            wday: (tm.tm_wday.clamp(0, 6)) as usize,
            mday: tm.tm_mday,
            mon: (tm.tm_mon.clamp(0, 11)) as usize,
        }
    }
}

fn inside(r: &[f32; 4], x: f32, y: f32) -> bool {
    x >= r[0] && y >= r[1] && x <= r[0] + r[2] && y <= r[1] + r[3]
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Ui {
    pub fn new(cfg_dir: Option<PathBuf>) -> Self {
        let mut ui = Ui {
            dp: 3.0,
            w: 1080.0,
            h: 2340.0,
            top: 80.0,
            bottom: 60.0,
            apps: vec![],
            icons: HashMap::new(),
            icon_failed: HashSet::new(),
            favorites: vec![],
            usage: HashMap::new(),
            theme: 0,
            colors: THEMES[0].1,
            cfg_path: cfg_dir.map(|d| d.join("prisme.cfg")),
            has_cfg: false,
            sheet: 0.0,
            sheet_v: 0.0,
            sheet_target: 0.0,
            scroll: 0.0,
            scroll_v: 0.0,
            search: String::new(),
            search_on: false,
            menu: None,
            touch: Touch {
                down: false,
                id: 0,
                x0: 0.0,
                y0: 0.0,
                x: 0.0,
                y: 0.0,
                t0: 0.0,
                target: Target::None,
                moved: false,
                long_fired: false,
                drag: Drag::None,
                samples: VecDeque::new(),
                sheet0: 0.0,
                scroll0: 0.0,
            },
            hits: vec![],
            lib: LibLayout::default(),
            press_amt: 0.0,
            start: Instant::now(),
            wall_time: 0.0,
            awake_until: 4.0,
            battery: None,
            battery_at: -100.0,
            toast: None,
            scrub: None,
            swipe_dx: 0.0,
            last_minute: -1,
            last_wall: (-1.0, [[0.0; 3]; 4], 0, 0),
            launched: false,
            metrics_ok: false,
            redraw: true,
        };
        ui.load_cfg();
        ui.colors = THEMES[ui.theme].1;
        ui
    }

    fn now(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }

    fn wake(&mut self, secs: f32) {
        self.awake_until = self.awake_until.max(self.now() + secs);
        self.redraw = true;
    }

    // ------------------------------------------------------------------ config

    fn load_cfg(&mut self) {
        let Some(p) = &self.cfg_path else { return };
        let Ok(s) = std::fs::read_to_string(p) else { return };
        self.has_cfg = true;
        for line in s.lines() {
            if let Some(v) = line.strip_prefix("theme=") {
                self.theme = v.trim().parse::<usize>().unwrap_or(0) % THEMES.len();
            } else if let Some(v) = line.strip_prefix("fav=") {
                if !v.is_empty() && !self.favorites.iter().any(|f| f == v) {
                    self.favorites.push(v.to_string());
                }
            } else if let Some(v) = line.strip_prefix("use=") {
                if let Some((k, n)) = v.rsplit_once(' ') {
                    self.usage.insert(k.to_string(), n.parse().unwrap_or(0));
                }
            }
        }
    }

    fn save_cfg(&self) {
        let Some(p) = &self.cfg_path else { return };
        let mut s = format!("theme={}\n", self.theme);
        for f in &self.favorites {
            s += &format!("fav={f}\n");
        }
        for (k, n) in &self.usage {
            s += &format!("use={k} {n}\n");
        }
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, p);
        }
    }

    // ------------------------------------------------------------------ apps

    /// Recharge la liste des apps (au démarrage et à chaque retour au launcher).
    pub fn refresh_apps(&mut self, p: &dyn Platform) {
        let list = p.list_apps();
        if list.is_empty() {
            return;
        }
        let mut apps: Vec<AppEntry> = list
            .into_iter()
            .filter(|a| a.pkg != p.own_package())
            .map(|a| {
                let folded = fold(&a.label);
                AppEntry {
                    key: format!("{}/{}", a.pkg, a.cls),
                    letter: letter_of(&folded),
                    pkg: a.pkg,
                    cls: a.cls,
                    label: a.label,
                    folded,
                }
            })
            .collect();
        apps.sort_by(|a, b| (a.letter == '#', &a.folded).cmp(&(b.letter == '#', &b.folded)));
        apps.dedup_by(|a, b| a.key == b.key);
        self.apps = apps;

        let keys: HashSet<&str> = self.apps.iter().map(|a| a.key.as_str()).collect();
        let before = self.favorites.len();
        self.favorites.retain(|f| keys.contains(f.as_str()));
        if !self.has_cfg && self.favorites.is_empty() {
            self.default_favorites();
            self.has_cfg = true;
            self.save_cfg();
        } else if before != self.favorites.len() {
            self.save_cfg();
        }
        self.redraw = true;
    }

    /// Premier lancement : quelques apps essentielles épinglées d'office.
    fn default_favorites(&mut self) {
        let groups: [&[&str]; 11] = [
            &["dialer", "phone", "contacts.call"],
            &["messaging", "mms", ".sms", "messages"],
            &["chrome", "browser", "firefox", "brave", "opera"],
            &["camera"],
            &["photos", "gallery"],
            &["gm", "email", "mail"],
            &["maps"],
            &["youtube"],
            &["deskclock", "clock"],
            &["vending"],
            &["com.android.settings"],
        ];
        for g in groups {
            if self.favorites.len() >= 10 {
                break;
            }
            if let Some(a) = self.apps.iter().find(|a| {
                let p = a.pkg.to_lowercase();
                g.iter().any(|k| p.contains(k) || p.ends_with(k))
            }) {
                if !self.favorites.contains(&a.key) {
                    self.favorites.push(a.key.clone());
                }
            }
        }
    }

    fn app_index(&self, key: &str) -> Option<usize> {
        self.apps.iter().position(|a| a.key == key)
    }

    fn icons_pending(&self) -> bool {
        self.apps.iter().any(|a| !self.icons.contains_key(&a.key) && !self.icon_failed.contains(&a.key))
    }

    /// Charge quelques icônes par image (favoris en priorité) pour rester fluide.
    fn load_icons(&mut self, p: &dyn Platform, r: &mut Renderer) {
        let t0 = Instant::now();
        let mut order: Vec<usize> = self.favorites.iter().filter_map(|f| self.app_index(f)).collect();
        order.extend(0..self.apps.len());
        for i in order {
            if t0.elapsed().as_millis() > 10 {
                break;
            }
            let key = self.apps[i].key.clone();
            if self.icons.contains_key(&key) || self.icon_failed.contains(&key) {
                continue;
            }
            match p.load_icon(&self.apps[i].pkg, &self.apps[i].cls, ICON_PX) {
                Some(px) => {
                    let slot = r.add_icon(&px);
                    self.icons.insert(key, slot);
                }
                None => {
                    self.icon_failed.insert(key);
                }
            }
            self.redraw = true;
        }
        r.update_icon_mips();
    }

    fn matches(&self) -> Vec<usize> {
        let q = fold(self.search.trim());
        let mut v: Vec<(u8, usize)> = self
            .apps
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                if a.folded.starts_with(&q) {
                    Some((0, i))
                } else if a.folded.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)) {
                    Some((1, i))
                } else if a.folded.contains(&q) {
                    Some((2, i))
                } else {
                    None
                }
            })
            .collect();
        v.sort();
        v.into_iter().map(|(_, i)| i).collect()
    }

    fn suggestions(&self) -> Vec<usize> {
        let mut v: Vec<(u32, usize)> = self
            .apps
            .iter()
            .enumerate()
            .filter_map(|(i, a)| self.usage.get(&a.key).filter(|n| **n > 0).map(|n| (*n, i)))
            .collect();
        v.sort_by(|a, b| b.0.cmp(&a.0));
        v.into_iter().take(4).map(|(_, i)| i).collect()
    }

    // ------------------------------------------------------------------ actions

    fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), self.now() + 2.2));
        self.wake(2.5);
    }

    fn launch(&mut self, p: &dyn Platform, key: &str) {
        let Some(i) = self.app_index(key) else { return };
        if p.launch(&self.apps[i].pkg, &self.apps[i].cls) {
            *self.usage.entry(key.to_string()).or_insert(0) += 1;
            self.launched = true;
            self.save_cfg();
        } else {
            self.toast("Impossible d'ouvrir cette app");
        }
    }

    fn set_theme(&mut self, t: usize) {
        self.theme = t % THEMES.len();
        self.save_cfg();
        self.toast(format!("Fond : {}", THEMES[self.theme].0));
        self.wake(3.0);
    }

    fn run(&mut self, p: &dyn Platform, a: Action) {
        match a {
            Action::Pin(k) => {
                if self.favorites.len() >= MAX_FAVS {
                    self.toast("L'accueil est plein (14 apps)");
                } else if !self.favorites.contains(&k) {
                    self.favorites.push(k);
                    self.save_cfg();
                    self.toast("Épinglée à l'accueil");
                }
            }
            Action::Unpin(k) => {
                self.favorites.retain(|f| *f != k);
                self.save_cfg();
                self.toast("Retirée de l'accueil");
            }
            Action::MoveFav(k, d) => {
                if let Some(i) = self.favorites.iter().position(|f| *f == k) {
                    let j = (i as i32 + d).clamp(0, self.favorites.len() as i32 - 1) as usize;
                    self.favorites.swap(i, j);
                    self.save_cfg();
                }
            }
            Action::Info(k) => p.app_info(&k),
            Action::Uninstall(k) => p.uninstall(&k),
            Action::NextTheme => self.set_theme(self.theme + 1),
            Action::HomeSettings => {
                if !p.open("android.settings.HOME_SETTINGS", None) {
                    p.open("android.settings.SETTINGS", None);
                }
            }
            Action::Settings => {
                p.open("android.settings.SETTINGS", None);
            }
            Action::OpenLibrary => self.open_sheet(),
        }
        self.redraw = true;
    }

    fn open_menu(&mut self, title: String, icon: Option<String>, items: Vec<(String, Action, bool)>, x: f32, y: f32) {
        self.menu = Some(Menu { title, icon, items, ax: x, ay: y, t: 0.0, closing: false });
        self.wake(1.0);
    }

    fn close_menu(&mut self) {
        if let Some(m) = &mut self.menu {
            m.closing = true;
        }
        self.wake(1.0);
    }

    fn open_sheet(&mut self) {
        self.sheet_target = 1.0;
        self.wake(1.5);
    }

    fn close_sheet(&mut self, p: &dyn Platform) {
        self.sheet_target = 0.0;
        if self.search_on {
            self.search_on = false;
            p.show_keyboard(false);
        }
        self.search.clear();
        self.wake(1.5);
    }

    fn app_menu(&mut self, i: usize, x: f32, y: f32, from_home: bool) {
        let a = &self.apps[i];
        let key = a.key.clone();
        let pkg = a.pkg.clone();
        let pinned = self.favorites.contains(&key);
        let mut items = vec![];
        if pinned {
            if from_home {
                items.push(("◀  Déplacer avant".to_string(), Action::MoveFav(key.clone(), -1), false));
                items.push(("▶  Déplacer après".to_string(), Action::MoveFav(key.clone(), 1), false));
            }
            items.push(("Retirer de l'accueil".to_string(), Action::Unpin(key.clone()), false));
        } else {
            items.push(("Épingler à l'accueil".to_string(), Action::Pin(key.clone()), false));
        }
        items.push(("Infos sur l'app".to_string(), Action::Info(pkg.clone()), false));
        items.push(("Désinstaller".to_string(), Action::Uninstall(pkg), true));
        let title = a.label.clone();
        self.open_menu(title, Some(key), items, x, y);
    }

    fn home_menu(&mut self, x: f32, y: f32) {
        let items = vec![
            ("Fond suivant".to_string(), Action::NextTheme, false),
            ("Toutes les apps".to_string(), Action::OpenLibrary, false),
            ("Launcher par défaut".to_string(), Action::HomeSettings, false),
            ("Réglages du téléphone".to_string(), Action::Settings, false),
        ];
        self.open_menu("Prisme".to_string(), None, items, x, y);
    }

    // ------------------------------------------------------------------ cycle de vie

    pub fn on_resume(&mut self, p: &dyn Platform) {
        self.refresh_apps(p);
        if self.launched {
            self.launched = false;
            self.sheet = 0.0;
            self.sheet_v = 0.0;
            self.sheet_target = 0.0;
            self.scroll = 0.0;
            self.search.clear();
            if self.search_on {
                self.search_on = false;
                p.show_keyboard(false);
            }
        }
        self.menu = None;
        self.touch.down = false;
        self.battery_at = -100.0;
        self.wake(3.0);
    }

    pub fn set_metrics(&mut self, w: i32, h: i32, dpi: Option<u32>, p: &dyn Platform) {
        let (w, h) = (w as f32, h as f32);
        if (w - self.w).abs() > 0.5 || (h - self.h).abs() > 0.5 || !self.metrics_ok {
            self.metrics_ok = true;
            self.w = w;
            self.h = h;
            self.dp = dpi.map_or((w / 400.0).max(1.0), |d| d as f32 / 160.0).max(0.75);
            let st = p.system_dimen("status_bar_height") as f32;
            let nb = p.system_dimen("navigation_bar_height") as f32;
            self.top = if st > 0.0 { st } else { 28.0 * self.dp };
            self.bottom = if nb > 0.0 { nb } else { 24.0 * self.dp };
        }
    }

    pub fn needs_frame(&self) -> bool {
        let now = self.now();
        self.redraw
            || self.touch.down
            || (self.sheet - self.sheet_target).abs() > 0.0005
            || self.sheet_v.abs() > 0.001
            || self.scroll_v.abs() > 0.5
            || self.scroll < -0.5
            || self.scroll > self.max_scroll() + 0.5
            || self.menu.is_some()
            || (self.press_amt > 0.002)
            || now < self.awake_until
            || self.search_on
            || self.toast.is_some()
            || self.icons_pending()
            || self.colors_moving()
    }

    pub fn minute_changed(&mut self) -> bool {
        let t = local_time();
        let k = t.hour * 60 + t.min;
        if k != self.last_minute {
            self.last_minute = k;
            true
        } else {
            false
        }
    }

    fn colors_moving(&self) -> bool {
        let t = &THEMES[self.theme].1;
        self.colors.iter().zip(t.iter()).any(|(a, b)| (0..3).any(|i| (a[i] - b[i]).abs() > 0.002))
    }

    fn content_top(&self) -> f32 {
        self.top + 10.0 * self.dp + 48.0 * self.dp + 12.0 * self.dp
    }

    fn max_scroll(&self) -> f32 {
        (self.lib.total - (self.h - self.content_top())).max(0.0)
    }

    // ------------------------------------------------------------------ mise à jour

    pub fn update(&mut self, dt: f32, p: &dyn Platform, r: &mut Renderer) {
        let dt = dt.clamp(0.0, 0.05);
        let now = self.now();
        if now < self.awake_until || self.touch.down {
            self.wall_time += dt;
        }

        // Couleurs du fond : transition douce vers le thème.
        let target = THEMES[self.theme].1;
        let k = 1.0 - (-dt * 3.5).exp();
        for (c, t) in self.colors.iter_mut().zip(target.iter()) {
            for i in 0..3 {
                c[i] += (t[i] - c[i]) * k;
            }
        }

        // Feuille de la bibliothèque : ressort amorti.
        if self.touch.drag != Drag::Sheet {
            let (kk, c) = (240.0, 2.0 * 240f32.sqrt() * 0.9);
            let steps = 4;
            let h = dt / steps as f32;
            for _ in 0..steps {
                let a = kk * (self.sheet_target - self.sheet) - c * self.sheet_v;
                self.sheet_v += a * h;
                self.sheet += self.sheet_v * h;
            }
            if self.sheet < 0.0 {
                self.sheet = 0.0;
                self.sheet_v = self.sheet_v.max(0.0);
            }
            if self.sheet > 1.0 {
                self.sheet = 1.0 + (self.sheet - 1.0) * 0.5;
            }
            if (self.sheet - self.sheet_target).abs() < 0.0005 && self.sheet_v.abs() < 0.01 {
                self.sheet = self.sheet_target;
                self.sheet_v = 0.0;
            }
        }
        if self.sheet_target == 0.0 && self.sheet < 0.002 {
            self.scroll = 0.0;
            self.scroll_v = 0.0;
        }

        // Défilement inertiel + retour élastique aux bornes.
        if self.touch.drag != Drag::Scroll && self.touch.drag != Drag::Scrub {
            let max = self.max_scroll();
            self.scroll += self.scroll_v * dt;
            self.scroll_v *= (-dt * 2.6).exp();
            if self.scroll < 0.0 || self.scroll > max {
                let b = if self.scroll < 0.0 { 0.0 } else { max };
                self.scroll += (b - self.scroll) * (1.0 - (-dt * 16.0).exp());
                self.scroll_v *= (-dt * 12.0).exp();
                if (self.scroll - b).abs() < 0.5 {
                    self.scroll = b;
                }
            }
            if self.scroll_v.abs() < 5.0 {
                self.scroll_v = 0.0;
            }
        }

        // Menu.
        if let Some(m) = &mut self.menu {
            let k = 1.0 - (-dt * 16.0).exp();
            if m.closing {
                m.t += (0.0 - m.t) * k * 1.4;
                if m.t < 0.02 {
                    self.menu = None;
                }
            } else {
                m.t += (1.0 - m.t) * k;
            }
        }

        // Retour visuel de pression.
        let pressing = self.touch.down && !self.touch.moved && !self.touch.long_fired;
        let goal = if pressing { 1.0 } else { 0.0 };
        self.press_amt += (goal - self.press_amt) * (1.0 - (-dt * 18.0).exp());
        if self.press_amt < 0.002 {
            self.press_amt = 0.0;
        }

        // Appui long.
        if pressing && now - self.touch.t0 > 0.45 {
            self.touch.long_fired = true;
            self.long_press(p);
        }

        if let Some((_, until)) = &self.toast {
            if now > *until {
                self.toast = None;
                self.redraw = true;
            }
        }

        if now - self.battery_at > 30.0 {
            self.battery_at = now;
            self.battery = p.battery();
        }

        if self.search_on && self.sheet_target == 0.0 {
            self.search_on = false;
            p.show_keyboard(false);
        }

        self.load_icons(p, r);
    }

    // ------------------------------------------------------------------ entrées

    fn hit(&self, x: f32, y: f32) -> Target {
        for (r, t) in self.hits.iter().rev() {
            if inside(r, x, y) {
                return *t;
            }
        }
        Target::None
    }

    pub fn pointer_down(&mut self, id: i32, x: f32, y: f32) {
        let now = self.now();
        self.touch_down(id, x, y, now);
        self.wake(4.0);
    }

    pub fn pointer_move(&mut self, id: i32, x: f32, y: f32, p: &dyn Platform) {
        if id == self.touch.id {
            let now = self.now();
            self.touch_move(x, y, now, p);
            self.wake(4.0);
        }
    }

    pub fn pointer_up(&mut self, id: i32, x: f32, y: f32, p: &dyn Platform) {
        if id == self.touch.id {
            let now = self.now();
            self.touch_up(x, y, now, p);
            self.wake(4.0);
        }
    }

    pub fn pointer_cancel(&mut self) {
        self.touch.down = false;
        self.touch.drag = Drag::None;
        self.scrub = None;
        self.swipe_dx = 0.0;
        self.sheet_target = if self.sheet_target > 0.5 || self.sheet > 0.5 { 1.0 } else { 0.0 };
        self.wake(2.0);
    }

    /// La recherche capte-t-elle le clavier ?
    pub fn searching(&self) -> bool {
        self.search_on
    }

    pub fn key_char(&mut self, c: char) {
        if self.search_on && !c.is_control() && self.search.chars().count() < 40 {
            self.search.push(c);
            self.scroll = 0.0;
            self.wake(2.0);
        }
    }

    pub fn key_backspace(&mut self) {
        self.search.pop();
        self.scroll = 0.0;
        self.wake(2.0);
    }

    pub fn key_enter(&mut self, p: &dyn Platform) {
        if let Some(&i) = self.matches().first() {
            let key = self.apps[i].key.clone();
            self.launch(p, &key);
        }
    }

    pub fn key_back(&mut self, p: &dyn Platform) {
        self.back(p);
    }

    fn back(&mut self, p: &dyn Platform) {
        if self.menu.is_some() {
            self.close_menu();
        } else if self.search_on && !self.search.is_empty() {
            self.search.clear();
        } else if self.search_on {
            self.search_on = false;
            p.show_keyboard(false);
        } else if self.sheet_target > 0.0 || self.sheet > 0.0 {
            self.close_sheet(p);
        }
        self.wake(1.0);
    }

    fn touch_down(&mut self, id: i32, x: f32, y: f32, now: f32) {
        let target = self.hit(x, y);
        self.touch = Touch {
            down: true,
            id,
            x0: x,
            y0: y,
            x,
            y,
            t0: now,
            target,
            moved: false,
            long_fired: false,
            drag: Drag::None,
            samples: VecDeque::from([(now, x, y)]),
            sheet0: self.sheet,
            scroll0: self.scroll,
        };
        self.scroll_v = 0.0;
        if target == Target::Scrubber && self.menu.is_none() {
            self.touch.drag = Drag::Scrub;
            self.touch.moved = true;
            self.scrub_to(y);
        }
    }

    fn scrub_to(&mut self, y: f32) {
        let secs = &self.lib.sections;
        if secs.is_empty() {
            return;
        }
        let (top, step) = self.scrubber_geom();
        let i = (((y - top) / step).floor().max(0.0) as usize).min(secs.len() - 1);
        let (c, sy) = secs[i];
        if self.scrub.map(|s| s.0) != Some(c) {
            self.scroll = sy.min(self.max_scroll()).max(0.0);
            self.scroll_v = 0.0;
        }
        self.scrub = Some((c, y));
    }

    fn scrubber_geom(&self) -> (f32, f32) {
        let n = self.lib.sections.len().max(1) as f32;
        let top = self.content_top() + 8.0 * self.dp;
        let bot = self.h - self.bottom - 12.0 * self.dp;
        let step = ((bot - top) / n).min(22.0 * self.dp);
        let start = top + ((bot - top) - step * n) * 0.5;
        (start, step)
    }

    fn touch_move(&mut self, x: f32, y: f32, now: f32, p: &dyn Platform) {
        if !self.touch.down {
            return;
        }
        self.touch.x = x;
        self.touch.y = y;
        self.touch.samples.push_back((now, x, y));
        while self.touch.samples.len() > 2 && now - self.touch.samples[0].0 > 0.1 {
            self.touch.samples.pop_front();
        }
        let (dx, dy) = (x - self.touch.x0, y - self.touch.y0);
        let slop = 9.0 * self.dp;
        if !self.touch.moved && (dx * dx + dy * dy).sqrt() > slop {
            self.touch.moved = true;
            if self.menu.is_some() {
                self.touch.drag = Drag::None;
            } else if self.sheet_target < 0.5 && self.sheet < 0.5 {
                if dy.abs() > dx.abs() {
                    self.touch.drag = if dy < 0.0 { Drag::Sheet } else { Drag::Notif };
                } else {
                    self.touch.drag = Drag::Swipe;
                }
                self.touch.sheet0 = self.sheet;
            } else if dy.abs() > dx.abs() {
                let in_list = y > self.content_top() * self.sheet.min(1.0);
                if dy > 0.0 && self.scroll <= 0.5 && in_list || self.touch.target == Target::SearchBar {
                    self.touch.drag = Drag::Sheet;
                    self.touch.sheet0 = self.sheet;
                    if self.search_on {
                        self.search_on = false;
                        p.show_keyboard(false);
                    }
                } else {
                    self.touch.drag = Drag::Scroll;
                    self.touch.scroll0 = self.scroll;
                    self.touch.y0 = y;
                }
            }
        }
        match self.touch.drag {
            Drag::Sheet => {
                let travel = self.h * 0.9;
                self.sheet = (self.touch.sheet0 - (y - self.touch.y0) / travel).clamp(0.0, 1.0);
            }
            Drag::Scroll => {
                let raw = self.touch.scroll0 - (y - self.touch.y0);
                let max = self.max_scroll();
                self.scroll = if raw < 0.0 {
                    raw * 0.35
                } else if raw > max {
                    max + (raw - max) * 0.35
                } else {
                    raw
                };
            }
            Drag::Scrub => self.scrub_to(y),
            Drag::Swipe => self.swipe_dx = dx,
            _ => {}
        }
    }

    fn velocity(&self) -> (f32, f32) {
        let s = &self.touch.samples;
        if s.len() < 2 || self.now() - s[s.len() - 1].0 > 0.08 {
            return (0.0, 0.0);
        }
        let (a, b) = (s[0], s[s.len() - 1]);
        let dt = (b.0 - a.0).max(0.008);
        ((b.1 - a.1) / dt, (b.2 - a.2) / dt)
    }

    fn touch_up(&mut self, x: f32, y: f32, now: f32, p: &dyn Platform) {
        if !self.touch.down {
            return;
        }
        self.touch_move(x, y, now, p);
        self.touch.down = false;
        let (_vx, vy) = self.velocity();
        let dp = self.dp;
        match self.touch.drag {
            Drag::Sheet => {
                let open = if vy < -500.0 * dp {
                    true
                } else if vy > 500.0 * dp {
                    false
                } else if self.touch.sheet0 < 0.5 {
                    self.sheet > 0.22
                } else {
                    self.sheet > 0.78
                };
                self.sheet_v = -vy / (self.h * 0.9);
                if open {
                    self.open_sheet();
                } else {
                    self.close_sheet(p);
                }
            }
            Drag::Scroll => self.scroll_v = -vy,
            Drag::Notif => {
                if y - self.touch.y0 > 60.0 * dp {
                    p.expand_notifications();
                }
            }
            Drag::Swipe => {
                let dx = x - self.touch.x0;
                if dx.abs() > 70.0 * dp {
                    let n = THEMES.len();
                    let t = if dx < 0.0 { self.theme + 1 } else { self.theme + n - 1 };
                    self.set_theme(t);
                }
                self.swipe_dx = 0.0;
            }
            Drag::Scrub => self.scrub = None,
            Drag::None => {
                if !self.touch.moved && !self.touch.long_fired {
                    let t = self.hit(x, y);
                    if t == self.touch.target {
                        self.tap(t, p);
                    }
                }
            }
        }
        self.touch.drag = Drag::None;
        self.wake(3.0);
    }

    fn tap(&mut self, t: Target, p: &dyn Platform) {
        match t {
            Target::Fav(i) => {
                if let Some(k) = self.favorites.get(i).cloned() {
                    self.launch(p, &k);
                }
            }
            Target::LibApp(i) => {
                let k = self.apps[i].key.clone();
                self.launch(p, &k);
            }
            Target::DockApps => self.open_sheet(),
            Target::DockSettings => {
                p.open("android.settings.SETTINGS", None);
            }
            Target::DockTheme => self.set_theme(self.theme + 1),
            Target::Clock => {
                p.open("android.intent.action.SHOW_ALARMS", None);
            }
            Target::Battery => {
                p.open("android.intent.action.POWER_USAGE_SUMMARY", None);
            }
            Target::SearchBar => {
                self.search_on = true;
                p.show_keyboard(true);
            }
            Target::SearchClear => {
                self.search.clear();
                self.scroll = 0.0;
            }
            Target::LibBg => {
                if self.search_on {
                    self.search_on = false;
                    p.show_keyboard(false);
                }
            }
            Target::MenuItem(i) => {
                let a = self.menu.as_ref().and_then(|m| m.items.get(i)).map(|it| it.1.clone());
                self.close_menu();
                if let Some(a) = a {
                    self.run(p, a);
                }
            }
            Target::MenuBg => self.close_menu(),
            _ => {}
        }
    }

    fn long_press(&mut self, p: &dyn Platform) {
        let (x, y) = (self.touch.x, self.touch.y);
        match self.touch.target {
            Target::Fav(i) => {
                if let Some(ai) = self.favorites.get(i).and_then(|k| self.app_index(k)) {
                    p.haptic(18);
                    self.app_menu(ai, x, y, true);
                }
            }
            Target::LibApp(i) => {
                p.haptic(18);
                self.app_menu(i, x, y, false);
            }
            Target::HomeBg | Target::Clock => {
                p.haptic(18);
                self.home_menu(x, y);
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ dessin

    pub fn draw(&mut self, r: &mut Renderer, t: &mut Text) {
        self.redraw = false;
        let key = (self.wall_time, self.colors, r.w, r.h);
        if key != self.last_wall {
            r.render_wallpaper(self.wall_time, &self.colors);
            self.last_wall = key;
        }
        self.hits.clear();
        self.lib = self.compute_lib();
        let p = self.sheet.clamp(0.0, 1.0);
        r.begin_frame(1.0 - 0.18 * ease_out(p));
        self.draw_home(r, t, p);
        self.draw_library(r, t, p);
        self.draw_menu(r, t);
        self.draw_toast(r, t);
        r.end_frame();
    }

    fn draw_home(&mut self, r: &mut Renderer, t: &mut Text, p: f32) {
        if p > 0.995 {
            return;
        }
        let dp = self.dp;
        let (w, h) = (self.w, self.h);
        r.alpha = (1.0 - p * 1.4).clamp(0.0, 1.0);
        r.xf = Xform { s: 1.0 - 0.07 * p, cx: w * 0.5, cy: h * 0.45, tx: self.swipe_dx * 0.08, ty: -36.0 * dp * p };
        let interactive = p < 0.02 && self.menu.is_none();
        if interactive {
            self.hits.push(([0.0, 0.0, w, h], Target::HomeBg));
        }

        // Horloge.
        let lt = local_time();
        let time = format!("{:02}:{:02}", lt.hour, lt.min);
        let clock_y = self.top + 34.0 * dp;
        t.draw_shadowed(r, &time, w * 0.5, clock_y, 92.0 * dp, LIGHT, WHITE, dp * 1.5);
        let date = format!("{} {} {}", DAYS[lt.wday], lt.mday, MONTHS[lt.mon]);
        let date = {
            let mut c = date.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        };
        let date_y = clock_y + 112.0 * dp;
        t.draw_shadowed(r, &date, w * 0.5, date_y, 18.0 * dp, MEDIUM, [1.0, 1.0, 1.0, 0.92], dp);
        if interactive {
            self.hits.push(([w * 0.5 - 150.0 * dp, clock_y, 300.0 * dp, 140.0 * dp], Target::Clock));
        }

        // Puce batterie en verre.
        let mut chip_bottom = date_y + 34.0 * dp;
        if let Some((pct, charging)) = self.battery {
            let label = format!("{pct}\u{202f}%");
            let tw = t.measure(&label, (13.0 * dp).round(), MEDIUM);
            let cw = tw + 52.0 * dp;
            let ch = 30.0 * dp;
            let cx = w * 0.5 - cw * 0.5;
            let cy = date_y + 36.0 * dp;
            let mut g = Glass::new(cx, cy, cw, ch, ch * 0.5, dp);
            g.bezel = 9.0 * dp;
            g.refract = 9.0 * dp;
            g.frost = 0.6;
            r.glass(&g);
            let bx = cx + 14.0 * dp;
            let by = cy + ch * 0.5 - 5.5 * dp;
            r.stroke(bx, by, 20.0 * dp, 11.0 * dp, 3.0 * dp, 1.3 * dp, [1.0, 1.0, 1.0, 0.85]);
            r.rect(bx + 20.5 * dp, by + 3.5 * dp, 2.0 * dp, 4.0 * dp, 1.0 * dp, [1.0, 1.0, 1.0, 0.85]);
            let fill = (pct.clamp(0, 100) as f32 / 100.0) * 16.0 * dp;
            let col = if charging {
                [0.45, 1.0, 0.55, 1.0]
            } else if pct <= 20 {
                [1.0, 0.4, 0.35, 1.0]
            } else {
                WHITE
            };
            r.rect(bx + 2.0 * dp, by + 2.0 * dp, fill, 7.0 * dp, 1.5 * dp, col);
            t.draw(r, &label, bx + 28.0 * dp, cy + ch * 0.5 - 8.0 * dp, 13.0 * dp, MEDIUM, WHITE);
            if interactive {
                self.hits.push(([cx, cy, cw, ch], Target::Battery));
            }
            chip_bottom = cy + ch;
        }

        // Dock.
        let dock_h = 70.0 * dp;
        let dock_y = h - self.bottom - 16.0 * dp - dock_h;
        let dock_x = 18.0 * dp;
        let dock_w = w - 36.0 * dp;

        // Favoris en nid d'abeille.
        let favs: Vec<(usize, usize)> = self
            .favorites
            .iter()
            .enumerate()
            .filter_map(|(fi, k)| self.app_index(k).map(|ai| (fi, ai)))
            .collect();
        let area_top = chip_bottom + 26.0 * dp;
        let area_bot = dock_y - 18.0 * dp;
        let d = (70.0 * dp).min(w / 5.2);
        let row_h = d + 34.0 * dp;
        let max_rows = (((area_bot - area_top) / row_h).floor() as usize).max(1);
        let mut rows: Vec<usize> = vec![];
        let mut left = favs.len();
        let mut wide = favs.len() > 3 && favs.len() % 7 != 3;
        while left > 0 && rows.len() < max_rows {
            let n = (if wide { 4 } else { 3 }).min(left);
            rows.push(n);
            left -= n;
            wide = !wide;
        }
        let total_h = rows.len() as f32 * row_h;
        // Bloc aligné vers le bas : les favoris restent à portée du pouce.
        let mut y = area_top + ((area_bot - area_top) - total_h).max(0.0) * 0.8;
        let spacing = d * 1.32;
        let mut k = 0;
        if favs.is_empty() {
            let gy = (area_top + area_bot) * 0.5 - 40.0 * dp;
            let mut g = Glass::new(36.0 * dp, gy, w - 72.0 * dp, 80.0 * dp, 26.0 * dp, dp);
            g.frost = 0.7;
            r.glass(&g);
            t.draw_centered(r, "Maintenez une app dans la bibliothèque", w * 0.5, gy + 20.0 * dp, 14.0 * dp, MEDIUM, WHITE);
            t.draw_centered(r, "pour l'épingler ici", w * 0.5, gy + 42.0 * dp, 14.0 * dp, MEDIUM, WHITE);
        }
        for n in rows {
            let row_w = (n as f32 - 1.0) * spacing;
            for j in 0..n {
                let (fi, ai) = favs[k];
                k += 1;
                let cx = w * 0.5 - row_w * 0.5 + j as f32 * spacing;
                let bob = (self.wall_time * 0.9 + fi as f32 * 1.7).sin() * 2.0 * dp;
                let cy = y + d * 0.5 + bob;
                let pressed = self.touch.target == Target::Fav(fi) && self.menu.is_none();
                let pa = if pressed { self.press_amt } else { 0.0 };
                let dd = d * (1.0 + 0.08 * pa);
                r.shadow(cx - dd * 0.5, cy - dd * 0.5 + 6.0 * dp, dd, dd, dd * 0.5, 14.0 * dp, [0.0, 0.0, 0.0, 0.22]);
                let mut g = Glass::new(cx - dd * 0.5, cy - dd * 0.5, dd, dd, dd * 0.5, dp);
                g.bezel = dd * 0.32;
                g.refract = 11.0 * dp + 10.0 * dp * pa;
                g.frost = 0.2;
                g.tint = [1.0, 1.0, 1.0, 0.04 + 0.06 * pa];
                r.glass(&g);
                let isz = dd * 0.68;
                self.draw_app_icon(r, t, ai, cx - isz * 0.5, cy - isz * 0.5, isz);
                let label = t.ellipsize(&self.apps[ai].label, (12.0 * dp).round(), MEDIUM, spacing - 4.0 * dp);
                t.draw_shadowed(r, &label, cx, cy + dd * 0.5 + 6.0 * dp, 12.0 * dp, MEDIUM, WHITE, dp);
                if interactive {
                    self.hits.push(([cx - spacing * 0.5, cy - d * 0.5, spacing, row_h], Target::Fav(fi)));
                }
            }
            y += row_h;
        }

        // Dock flottant.
        r.shadow(dock_x, dock_y + 8.0 * dp, dock_w, dock_h, dock_h * 0.5, 22.0 * dp, [0.0, 0.0, 0.0, 0.25]);
        let mut g = Glass::new(dock_x, dock_y, dock_w, dock_h, dock_h * 0.5, dp);
        g.bezel = 22.0 * dp;
        g.refract = 26.0 * dp;
        g.frost = 0.45;
        r.glass(&g);
        let btn = 52.0 * dp;
        let by = dock_y + (dock_h - btn) * 0.5;
        // Bouton réglages.
        let sx = dock_x + 9.0 * dp;
        let pr = |tg: Target, s: &Ui| if s.touch.target == tg { s.press_amt } else { 0.0 };
        let p_set = pr(Target::DockSettings, self);
        r.rect(sx, by, btn, btn, btn * 0.5, [1.0, 1.0, 1.0, 0.10 + 0.12 * p_set]);
        let (ix, iy) = (sx + btn * 0.5, by + btn * 0.5);
        for (row, knob) in [(-5.0f32, 4.0f32), (5.0, -4.0)] {
            r.rect(ix - 10.0 * dp, iy + row * dp - 1.0 * dp, 20.0 * dp, 2.0 * dp, 1.0 * dp, WHITE);
            r.rect(ix + knob * dp - 3.5 * dp, iy + row * dp - 3.5 * dp, 7.0 * dp, 7.0 * dp, 3.5 * dp, WHITE);
        }
        // Bouton thème : trois pastilles du thème suivant.
        let tx = dock_x + dock_w - 9.0 * dp - btn;
        let p_th = pr(Target::DockTheme, self);
        r.rect(tx, by, btn, btn, btn * 0.5, [1.0, 1.0, 1.0, 0.10 + 0.12 * p_th]);
        let next = THEMES[(self.theme + 1) % THEMES.len()].1;
        let (qx, qy) = (tx + btn * 0.5, by + btn * 0.5);
        for (i, (ox, oy)) in [(-5.5f32, 4.0f32), (5.5, 4.0), (0.0, -5.0)].iter().enumerate() {
            let c = next[i + 1];
            r.rect(qx + ox * dp - 5.5 * dp, qy + oy * dp - 5.5 * dp, 11.0 * dp, 11.0 * dp, 5.5 * dp, [c[0], c[1], c[2], 1.0]);
            r.stroke(qx + ox * dp - 5.5 * dp, qy + oy * dp - 5.5 * dp, 11.0 * dp, 11.0 * dp, 5.5 * dp, 1.0 * dp, [1.0, 1.0, 1.0, 0.8]);
        }
        // Pilule centrale « Apps ».
        let ax = sx + btn + 8.0 * dp;
        let aw = tx - 8.0 * dp - ax;
        let p_ap = pr(Target::DockApps, self);
        r.rect(ax, by, aw, btn, btn * 0.5, [1.0, 1.0, 1.0, 0.14 + 0.12 * p_ap]);
        let label = "Toutes les apps";
        let lw = t.measure(label, (15.0 * dp).round(), BOLD);
        let gx = ax + aw * 0.5 - (lw + 26.0 * dp) * 0.5;
        let gy = by + btn * 0.5 - 8.0 * dp;
        for (ox, oy) in [(0.0f32, 0.0f32), (9.0, 0.0), (0.0, 9.0), (9.0, 9.0)] {
            r.rect(gx + ox * dp, gy + oy * dp, 7.0 * dp, 7.0 * dp, 2.2 * dp, WHITE);
        }
        t.draw(r, label, gx + 26.0 * dp, by + btn * 0.5 - 10.0 * dp, 15.0 * dp, BOLD, WHITE);
        if interactive {
            self.hits.push(([sx, by, btn, btn], Target::DockSettings));
            self.hits.push(([tx, by, btn, btn], Target::DockTheme));
            self.hits.push(([ax, by, aw, btn], Target::DockApps));
        }

        // Poignée « glisser vers le haut ».
        let hy = dock_y - 12.0 * dp;
        r.rect(w * 0.5 - 18.0 * dp, hy, 36.0 * dp, 4.0 * dp, 2.0 * dp, [1.0, 1.0, 1.0, 0.45]);

        r.alpha = 1.0;
        r.xf = Xform::ID;
    }

    fn draw_app_icon(&self, r: &mut Renderer, t: &mut Text, ai: usize, x: f32, y: f32, size: f32) {
        let a = &self.apps[ai];
        if let Some(slot) = self.icons.get(&a.key) {
            r.icon(*slot, x, y, size, size * 0.5, 1.0);
        } else {
            r.rect(x, y, size, size, size * 0.5, [1.0, 1.0, 1.0, 0.22]);
            let s = a.label.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            t.draw_centered(r, &s, x + size * 0.5, y + size * 0.5 - size * 0.27, size * 0.42, BOLD, WHITE);
        }
    }

    fn compute_lib(&self) -> LibLayout {
        let dp = self.dp;
        let pad = 12.0 * dp;
        let scrub_w = 30.0 * dp;
        let cols = 4;
        let cw = (self.w - pad - scrub_w) / cols as f32;
        let ch = 100.0 * dp;
        let hh = 36.0 * dp;
        let mut l = LibLayout::default();
        let mut y = 4.0 * dp;
        let grid = |l: &mut LibLayout, y: &mut f32, idx: &[usize]| {
            for (n, &i) in idx.iter().enumerate() {
                let (c, rr) = (n % cols, n / cols);
                l.items.push(LibItem {
                    kind: LibKind::App(i),
                    x: pad + c as f32 * cw,
                    y: *y + rr as f32 * ch,
                    w: cw,
                    h: ch,
                });
            }
            *y += idx.len().div_ceil(cols) as f32 * ch;
        };
        if self.search_on && !self.search.trim().is_empty() {
            let m = self.matches();
            grid(&mut l, &mut y, &m);
        } else {
            let sug = self.suggestions();
            if !sug.is_empty() {
                l.sections.push(('★', 0.0));
                l.items.push(LibItem { kind: LibKind::Header("Suggestions".into()), x: pad, y, w: 0.0, h: hh });
                y += hh;
                grid(&mut l, &mut y, &sug);
                y += 6.0 * dp;
            }
            let mut i = 0;
            while i < self.apps.len() {
                let letter = self.apps[i].letter;
                let mut j = i;
                while j < self.apps.len() && self.apps[j].letter == letter {
                    j += 1;
                }
                l.sections.push((letter, y));
                l.items.push(LibItem { kind: LibKind::Header(letter.to_string()), x: pad, y, w: 0.0, h: hh });
                y += hh;
                let idx: Vec<usize> = (i..j).collect();
                grid(&mut l, &mut y, &idx);
                y += 6.0 * dp;
                i = j;
            }
        }
        l.total = y + self.bottom + 24.0 * dp;
        l
    }

    fn draw_library(&mut self, r: &mut Renderer, t: &mut Text, p: f32) {
        if p < 0.001 {
            return;
        }
        let dp = self.dp;
        let (w, h) = (self.w, self.h);
        let sy = h * (1.0 - p);
        let interactive = p > 0.98 && self.menu.is_none();

        // Feuille de verre.
        let mut g = Glass::new(0.0, sy, w, h + 60.0 * dp, 38.0 * dp, dp);
        g.bezel = 28.0 * dp;
        g.refract = 34.0 * dp;
        g.frost = 0.92;
        g.tint = [0.04, 0.04, 0.08, 0.30];
        g.alpha = (p * 3.0).min(1.0);
        r.glass(&g);
        if interactive {
            self.hits.push(([0.0, 0.0, w, h], Target::LibBg));
        }
        r.rect(w * 0.5 - 20.0 * dp, sy + 8.0 * dp, 40.0 * dp, 4.0 * dp, 2.0 * dp, [1.0, 1.0, 1.0, 0.35]);

        // Barre de recherche.
        let bx = 16.0 * dp;
        let by = sy + self.top + 10.0 * dp;
        let bw = w - 32.0 * dp;
        let bh = 48.0 * dp;
        let mut sg = Glass::new(bx, by, bw, bh, bh * 0.5, dp);
        sg.bezel = 14.0 * dp;
        sg.refract = 14.0 * dp;
        sg.frost = 0.5;
        sg.tint = [1.0, 1.0, 1.0, if self.search_on { 0.16 } else { 0.10 }];
        r.glass(&sg);
        let (mx, my) = (bx + 18.0 * dp, by + bh * 0.5 - 8.0 * dp);
        r.stroke(mx, my, 13.0 * dp, 13.0 * dp, 6.5 * dp, 2.0 * dp, [1.0, 1.0, 1.0, 0.85]);
        for k in 0..3 {
            let o = (11.0 + k as f32 * 1.8) * dp;
            r.rect(mx + o, my + o, 3.0 * dp, 3.0 * dp, 1.5 * dp, [1.0, 1.0, 1.0, 0.85]);
        }
        let tx = mx + 26.0 * dp;
        let ty = by + bh * 0.5 - 10.0 * dp;
        let fs = 16.0 * dp;
        if self.search.is_empty() {
            let ph = format!("Rechercher parmi {} apps", self.apps.len());
            t.draw(r, &ph, tx, ty, fs, MEDIUM, [1.0, 1.0, 1.0, 0.55]);
        } else {
            let shown = t.ellipsize(&self.search, fs.round(), MEDIUM, bw - 90.0 * dp);
            t.draw(r, &shown, tx, ty, fs, MEDIUM, WHITE);
        }
        if self.search_on && (self.now() * 2.0).fract() < 0.6 {
            let cw = if self.search.is_empty() { 0.0 } else { t.measure(&self.search, fs.round(), MEDIUM).min(bw - 90.0 * dp) };
            r.rect(tx + cw + 1.0 * dp, by + 13.0 * dp, 2.0 * dp, bh - 26.0 * dp, 1.0 * dp, [0.6, 0.85, 1.0, 1.0]);
        }
        if interactive {
            self.hits.push(([bx, by, bw, bh], Target::SearchBar));
        }
        if !self.search.is_empty() {
            let cx = bx + bw - 40.0 * dp;
            let cyy = by + bh * 0.5 - 13.0 * dp;
            r.rect(cx, cyy, 26.0 * dp, 26.0 * dp, 13.0 * dp, [1.0, 1.0, 1.0, 0.25]);
            t.draw_centered(r, "×", cx + 13.0 * dp, cyy + 2.0 * dp, 18.0 * dp, MEDIUM, WHITE);
            if interactive {
                self.hits.push(([cx - 8.0 * dp, by, 42.0 * dp, bh], Target::SearchClear));
            }
        }

        // Contenu défilant.
        let top = sy + self.content_top();
        r.set_clip(Some([0.0, top, w, h - top]));
        let isz = 56.0 * dp;
        let lfs = (12.0 * dp).round();
        let items = std::mem::take(&mut self.lib.items);
        for it in &items {
            let y = top + it.y - self.scroll;
            if y > h || y + it.h < top {
                continue;
            }
            match &it.kind {
                LibKind::Header(s) => {
                    let ww = t.draw(r, s, it.x + 8.0 * dp, y + 10.0 * dp, 15.0 * dp, BOLD, [1.0, 1.0, 1.0, 0.7]);
                    let lx = it.x + 8.0 * dp + ww + 10.0 * dp;
                    r.rect(lx, y + 19.0 * dp, w - 40.0 * dp - lx, 1.0 * dp.max(1.0) * 0.6, 0.0, [1.0, 1.0, 1.0, 0.12]);
                }
                LibKind::App(i) => {
                    let i = *i;
                    let pressed = self.touch.target == Target::LibApp(i) && self.menu.is_none();
                    let s = isz * (1.0 - 0.08 * if pressed { self.press_amt } else { 0.0 });
                    let ix = it.x + it.w * 0.5 - s * 0.5;
                    let iy = y + 10.0 * dp + (isz - s) * 0.5;
                    r.shadow(ix, iy + 4.0 * dp, s, s, s * 0.5, 10.0 * dp, [0.0, 0.0, 0.0, 0.25]);
                    self.draw_app_icon(r, t, i, ix, iy, s);
                    let label = t.ellipsize(&self.apps[i].label, lfs, MEDIUM, it.w - 8.0 * dp);
                    t.draw_centered(r, &label, it.x + it.w * 0.5, y + 10.0 * dp + isz + 7.0 * dp, lfs, MEDIUM, [1.0, 1.0, 1.0, 0.95]);
                    if interactive && y + it.h > top {
                        let y0 = y.max(top);
                        self.hits.push(([it.x, y0, it.w, y + it.h - y0], Target::LibApp(i)));
                    }
                }
            }
        }
        self.lib.items = items;
        if self.search_on && !self.search.trim().is_empty() && self.lib.items.is_empty() {
            t.draw_centered(r, "Aucun résultat", w * 0.5, top + 40.0 * dp, 16.0 * dp, MEDIUM, [1.0, 1.0, 1.0, 0.7]);
        }
        r.set_clip(None);

        // Index alphabétique latéral.
        let searching = self.search_on && !self.search.trim().is_empty();
        if !searching && self.lib.sections.len() > 1 {
            let (s0, step) = self.scrubber_geom();
            let n = self.lib.sections.len() as f32;
            let sx = w - 28.0 * dp;
            let mut sg = Glass::new(sx, sy + s0 - 6.0 * dp, 22.0 * dp, step * n + 12.0 * dp, 11.0 * dp, dp);
            sg.bezel = 8.0 * dp;
            sg.refract = 6.0 * dp;
            sg.frost = 0.6;
            sg.tint = [1.0, 1.0, 1.0, if self.scrub.is_some() { 0.18 } else { 0.06 }];
            r.glass(&sg);
            let cur = self.scrub.map(|s| s.0).or_else(|| {
                self.lib.sections.iter().rev().find(|(_, y)| *y <= self.scroll + 1.0).map(|s| s.0)
            });
            for (k, (c, _)) in self.lib.sections.iter().enumerate() {
                let ly = sy + s0 + k as f32 * step + step * 0.5 - 6.5 * dp;
                let active = Some(*c) == cur;
                let col = if active { WHITE } else { [1.0, 1.0, 1.0, 0.6] };
                t.draw_centered(r, &c.to_string(), sx + 11.0 * dp, ly, 11.0 * dp, if active { BOLD } else { MEDIUM }, col);
            }
            if interactive {
                self.hits.push(([w - 40.0 * dp, sy + s0 - 10.0 * dp, 40.0 * dp, step * n + 20.0 * dp], Target::Scrubber));
            }
            if let Some((c, fy)) = self.scrub {
                let d = 78.0 * dp;
                let gx = w - 120.0 * dp;
                let gy = (fy - d * 0.5).clamp(top, h - d - self.bottom);
                r.shadow(gx, gy + 6.0 * dp, d, d, d * 0.5, 16.0 * dp, [0.0, 0.0, 0.0, 0.3]);
                let mut bg = Glass::new(gx, gy, d, d, d * 0.5, dp);
                bg.bezel = d * 0.35;
                bg.refract = 18.0 * dp;
                bg.frost = 0.35;
                r.glass(&bg);
                t.draw_centered(r, &c.to_string(), gx + d * 0.5, gy + d * 0.5 - 21.0 * dp, 36.0 * dp, BOLD, WHITE);
            }
        }
    }

    fn draw_menu(&mut self, r: &mut Renderer, t: &mut Text) {
        let Some(m) = &self.menu else { return };
        let closing = m.closing;
        let dp = self.dp;
        let (w, h) = (self.w, self.h);
        let a = ease_out(m.t);
        r.rect(0.0, 0.0, w, h, 0.0, [0.0, 0.0, 0.0, 0.30 * a]);
        let mw = 264.0 * dp;
        let ih = 52.0 * dp;
        let th = 58.0 * dp;
        let mh = th + ih * m.items.len() as f32 + 8.0 * dp;
        let mut x = (m.ax - mw * 0.5).clamp(14.0 * dp, w - mw - 14.0 * dp);
        let mut y = m.ay + 24.0 * dp;
        if y + mh > h - self.bottom - 14.0 * dp {
            y = m.ay - 24.0 * dp - mh;
        }
        y = y.max(self.top + 8.0 * dp);
        x = x.max(0.0);
        let sc = lerp(0.86, 1.0, a);
        r.xf = Xform { s: sc, cx: m.ax.clamp(x, x + mw), cy: m.ay, tx: 0.0, ty: 0.0 };
        r.alpha = a;
        r.shadow(x, y + 10.0 * dp, mw, mh, 26.0 * dp, 28.0 * dp, [0.0, 0.0, 0.0, 0.35]);
        let mut g = Glass::new(x, y, mw, mh, 26.0 * dp, dp);
        g.bezel = 20.0 * dp;
        g.refract = 24.0 * dp;
        g.frost = 0.85;
        g.tint = [0.08, 0.08, 0.12, 0.35];
        r.glass(&g);
        let title_x = if let Some(k) = &m.icon {
            if let Some(ai) = self.app_index(k) {
                let s = 32.0 * dp;
                self.draw_app_icon(r, t, ai, x + 16.0 * dp, y + 13.0 * dp, s);
            }
            x + 58.0 * dp
        } else {
            x + 20.0 * dp
        };
        let title = t.ellipsize(&m.title, (16.0 * dp).round(), BOLD, x + mw - title_x - 16.0 * dp);
        t.draw(r, &title, title_x, y + 19.0 * dp, 16.0 * dp, BOLD, WHITE);
        r.rect(x + 14.0 * dp, y + th - 1.0, mw - 28.0 * dp, 1.0, 0.0, [1.0, 1.0, 1.0, 0.15]);
        let mut hits = vec![([0.0, 0.0, w, h], Target::MenuBg)];
        let menu_target = if self.touch.down { self.touch.target } else { Target::None };
        for (i, (label, _, danger)) in m.items.iter().enumerate() {
            let iy = y + th + 4.0 * dp + i as f32 * ih;
            if menu_target == Target::MenuItem(i) {
                r.rect(x + 8.0 * dp, iy + 2.0 * dp, mw - 16.0 * dp, ih - 4.0 * dp, 16.0 * dp, [1.0, 1.0, 1.0, 0.14]);
            }
            let col = if *danger { [1.0, 0.45, 0.42, 1.0] } else { WHITE };
            t.draw(r, label, x + 20.0 * dp, iy + ih * 0.5 - 10.0 * dp, 16.0 * dp, MEDIUM, col);
            hits.push(([x, iy, mw, ih], Target::MenuItem(i)));
        }
        r.xf = Xform::ID;
        r.alpha = 1.0;
        if !closing {
            self.hits.extend(hits);
        }
    }

    fn draw_toast(&mut self, r: &mut Renderer, t: &mut Text) {
        let Some((msg, until)) = &self.toast else { return };
        let dp = self.dp;
        let left = until - self.now();
        let a = (left / 0.3).clamp(0.0, 1.0) * ((2.2 - left) / 0.2).clamp(0.0, 1.0);
        let fs = (14.0 * dp).round();
        let tw = t.measure(msg, fs, MEDIUM);
        let cw = tw + 40.0 * dp;
        let ch = 40.0 * dp;
        let x = self.w * 0.5 - cw * 0.5;
        let y = self.h - self.bottom - 16.0 * dp - 70.0 * dp - 34.0 * dp - ch + (1.0 - a) * 16.0 * dp;
        r.alpha = a;
        r.shadow(x, y + 6.0 * dp, cw, ch, ch * 0.5, 16.0 * dp, [0.0, 0.0, 0.0, 0.3]);
        let mut g = Glass::new(x, y, cw, ch, ch * 0.5, dp);
        g.bezel = 12.0 * dp;
        g.refract = 12.0 * dp;
        g.frost = 0.8;
        g.tint = [0.05, 0.05, 0.08, 0.35];
        r.glass(&g);
        t.draw(r, msg, x + 20.0 * dp, y + ch * 0.5 - 9.0 * dp, fs, MEDIUM, WHITE);
        r.alpha = 1.0;
    }
}

impl Ui {
    /// Position actuelle de la bibliothèque (0 = fermée, 1 = ouverte).
    pub fn debug_sheet(&self) -> f32 {
        self.sheet
    }
}
