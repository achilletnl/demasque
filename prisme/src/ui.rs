//! Interface du launcher Prisme.
//!
//! - Accueil : grande horloge, puce batterie, apps favorites en « orbes » de verre
//!   disposées en nid d'abeille, et un dock flottant en verre liquide.
//! - Bibliothèque : feuille de verre qui monte du bas (glisser vers le haut),
//!   recherche, suggestions (apps les plus utilisées), sections A–Z et index latéral.
//! - Appui long : menus contextuels en verre (épingler, déplacer, infos, désinstaller).
//! - Gestes : haut = bibliothèque, bas = notifications, gauche/droite = changer de fond.
//!   Compatible navigation par gestes d'Android : marges réelles, bords laissés au
//!   geste « retour », geste « accueil » qui referme proprement la bibliothèque.

use crate::platform::Platform;
use crate::render::{Glass, IconSlot, Renderer, Rgba, Xform, ICON_PX};
use crate::text::{Text, BOLD, LIGHT, MEDIUM};
use crate::util::{ease_in_out, ease_out, ease_out_back, fold, inside, lerp};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Instant;

pub const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];
const MAX_FAVS: usize = 24;
const DOCK: usize = 3;
/// Version de la disposition de l'accueil : une nouvelle version remet l'accueil
/// par défaut (une fois) après une mise à jour.
const LAYOUT_VERSION: u32 = 2;
const GOOGLE: &str = "com.google.android.googlequicksearchbox";

/// Accueil par défaut : le dock (Appel, Messages, Caméra) puis la grille.
/// Chaque place liste des paquets possibles, du préféré au plus générique.
const HOME_LAYOUT: [&[&str]; 10] = [
    &["com.google.android.dialer", "com.samsung.android.dialer", "com.android.dialer", "*dialer"],
    &["com.google.android.apps.messaging", "com.samsung.android.messaging", "com.android.mms", "*messaging"],
    &["com.google.android.GoogleCamera", "com.sec.android.app.camera", "com.android.camera2", "com.android.camera", "*camera"],
    &["com.instagram.android"],
    &["com.zhiliaoapp.musically", "com.ss.android.ugc.trill"],
    &["com.discord"],
    &["com.google.android.apps.walletnfcrel"],
    &["com.android.vending"],
    &["com.snapchat.android"],
    &["com.whatsapp"],
];

/// Thèmes : fond profond + 4 couleurs de couches.
pub const THEMES: [(&str, [[f32; 3]; 5]); 6] = [
    ("Aurore", [[0.04, 0.02, 0.12], [0.33, 0.12, 0.82], [0.86, 0.22, 0.62], [1.00, 0.45, 0.32], [1.00, 0.74, 0.36]]),
    ("Océan", [[0.01, 0.03, 0.10], [0.04, 0.22, 0.62], [0.00, 0.50, 0.86], [0.08, 0.78, 0.80], [0.55, 0.95, 0.88]]),
    ("Braise", [[0.08, 0.01, 0.03], [0.50, 0.04, 0.14], [0.92, 0.18, 0.14], [1.00, 0.50, 0.10], [1.00, 0.80, 0.32]]),
    ("Jade", [[0.01, 0.06, 0.05], [0.02, 0.32, 0.28], [0.06, 0.58, 0.40], [0.42, 0.80, 0.34], [0.86, 0.95, 0.52]]),
    ("Minuit", [[0.01, 0.01, 0.04], [0.09, 0.07, 0.30], [0.24, 0.11, 0.55], [0.46, 0.20, 0.78], [0.78, 0.46, 0.96]]),
    ("Rosé", [[0.12, 0.03, 0.09], [0.68, 0.22, 0.50], [0.95, 0.45, 0.58], [1.00, 0.66, 0.62], [1.00, 0.86, 0.76]]),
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
    DateWidget,
    Fav(usize),
    /// Barre de recherche Google (et son micro).
    GoogleBar,
    GoogleMic,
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
    /// Icône « soulevée » au-dessus du flou : (rectangle, index de l'app).
    lift: Option<([f32; 4], usize)>,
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

/// Lancement d'app animé : une goutte de verre grossit depuis l'icône.
struct Launching {
    key: String,
    rect: [f32; 4],
    t0: f32,
    fired: bool,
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
    colors: [[f32; 3]; 5],
    icon_rects: Vec<(Target, [f32; 4])>,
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
    press_v: f32,
    /// Gouttes : x, y, instant de départ, force.
    ripples: Vec<[f32; 4]>,
    /// Agitation du liquide (monte au toucher, retombe doucement).
    agitation: f32,
    launching: Option<Launching>,
    appear_t0: f32,
    lib_t0: f32,
    from_pill: bool,
    pill_rect: [f32; 4],
    pull: f32,
    tilt: (f32, f32),
    start: Instant,
    wall_time: f32,
    awake_until: f32,
    battery: Option<(i32, bool)>,
    battery_at: f32,
    toast: Option<(String, f32)>,
    scrub: Option<(char, f32)>,
    swipe_dx: f32,
    /// Bords réservés au geste « retour » (navigation par gestes), en px.
    edge_l: f32,
    edge_r: f32,
    /// Navigation par gestes active.
    pub gestures: bool,
    insets_ok: bool,
    layout_ver: u32,
    /// Inclinaison utilisée à la dernière image (on ne redessine que si elle bouge vraiment).
    tilt_drawn: (f32, f32),
    blink_on: bool,
    last_minute: i32,
    last_wall: (f32, [[f32; 3]; 5], i32, i32),
    launched: bool,
    metrics_ok: bool,
    pub redraw: bool,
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
            icon_rects: vec![],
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
            press_v: 0.0,
            ripples: vec![],
            agitation: 0.0,
            launching: None,
            appear_t0: 0.0,
            lib_t0: -10.0,
            from_pill: false,
            pill_rect: [0.0; 4],
            pull: 0.0,
            tilt: (0.0, 0.6),
            start: Instant::now(),
            wall_time: 0.0,
            awake_until: 4.0,
            battery: None,
            battery_at: -100.0,
            toast: None,
            scrub: None,
            swipe_dx: 0.0,
            edge_l: 0.0,
            edge_r: 0.0,
            gestures: false,
            insets_ok: false,
            layout_ver: 0,
            tilt_drawn: (0.0, 0.6),
            blink_on: false,
            last_minute: -1,
            last_wall: (-1.0, [[0.0; 3]; 5], 0, 0),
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
            } else if let Some(v) = line.strip_prefix("layout=") {
                self.layout_ver = v.trim().parse().unwrap_or(0);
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
        let mut s = format!("theme={}\nlayout={}\n", self.theme, self.layout_ver);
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
        if self.layout_ver < LAYOUT_VERSION {
            self.default_favorites();
            self.layout_ver = LAYOUT_VERSION;
            self.has_cfg = true;
            self.save_cfg();
        } else if before != self.favorites.len() {
            self.save_cfg();
        }
        self.redraw = true;
    }

    /// Recherche Google (texte ou voix), avec des solutions de repli si l'appli
    /// Google n'est pas installée.
    fn google_search(&mut self, p: &dyn Platform, voice: bool) {
        let ok = if voice {
            p.open_pkg("android.speech.action.WEB_SEARCH", Some(GOOGLE), None)
                || p.open_pkg("android.intent.action.VOICE_COMMAND", None, None)
        } else {
            p.open_pkg("android.search.action.GLOBAL_SEARCH", Some(GOOGLE), None)
                || p.open_pkg("android.intent.action.WEB_SEARCH", Some(GOOGLE), None)
        };
        if !ok {
            p.open("android.intent.action.VIEW", Some("https://www.google.com"));
        }
        p.haptic(8);
        self.launched = true;
    }

    /// Accueil par défaut (premier lancement ou nouvelle disposition).
    fn default_favorites(&mut self) {
        self.favorites.clear();
        for place in HOME_LAYOUT {
            let found = place.iter().find_map(|want| {
                self.apps.iter().find(|a| match want.strip_prefix('*') {
                    Some(part) => a.pkg.to_lowercase().contains(part),
                    None => a.pkg == *want,
                })
            });
            if let Some(a) = found {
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
            self.launching = None;
            self.toast("Impossible d'ouvrir cette app");
        }
    }

    /// Lance l'app après l'animation de goutte qui envahit l'écran.
    fn start_launch(&mut self, p: &dyn Platform, key: String, tg: Target) {
        let now = self.now();
        let rect = self
            .icon_rects
            .iter()
            .rev()
            .find(|(t, _)| *t == tg)
            .map(|(_, r)| *r)
            .unwrap_or([self.touch.x - 30.0, self.touch.y - 30.0, 60.0, 60.0]);
        self.add_ripple(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5, 1.3);
        p.haptic(10);
        self.launching = Some(Launching { key, rect, t0: now, fired: false });
        self.wake(3.0);
    }

    fn add_ripple(&mut self, x: f32, y: f32, strength: f32) {
        let now = self.now();
        if self.ripples.len() >= 6 {
            self.ripples.remove(0);
        }
        self.ripples.push([x, y, now, strength]);
        self.agitation = (self.agitation + 0.5 * strength).min(2.0);
        self.wake(3.5);
    }

    fn set_theme(&mut self, t: usize) {
        let (cx, cy) = (self.w * 0.5, self.h * 0.45);
        self.add_ripple(cx, cy, 2.0);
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

    fn open_menu(&mut self, lift: Option<([f32; 4], usize)>, items: Vec<(String, Action, bool)>, x: f32, y: f32) {
        self.menu = Some(Menu { lift, items, ax: x, ay: y, t: 0.0, closing: false });
        self.wake(1.0);
    }

    fn close_menu(&mut self) {
        if let Some(m) = &mut self.menu {
            m.closing = true;
        }
        self.wake(1.0);
    }

    fn open_sheet(&mut self) {
        if self.sheet_target < 1.0 {
            self.lib_t0 = self.now();
        }
        self.sheet_target = 1.0;
        self.wake(1.5);
    }

    fn close_sheet(&mut self, p: &dyn Platform) {
        self.sheet_target = 0.0;
        self.from_pill = false;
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
        let target = self.touch.target;
        let lift = self.icon_rects.iter().rev().find(|(t, _)| *t == target).map(|(_, r)| (*r, i));
        self.open_menu(lift, items, x, y);
    }

    fn home_menu(&mut self, x: f32, y: f32) {
        let items = vec![
            ("Fond suivant".to_string(), Action::NextTheme, false),
            ("Toutes les apps".to_string(), Action::OpenLibrary, false),
            ("Launcher par défaut".to_string(), Action::HomeSettings, false),
            ("Réglages du téléphone".to_string(), Action::Settings, false),
        ];
        self.open_menu(None, items, x, y);
    }

    // ------------------------------------------------------------------ cycle de vie

    pub fn on_resume(&mut self, p: &dyn Platform) {
        self.refresh_apps(p);
        // Retour à l'accueil (bouton, geste « balayer vers le haut » ou retour d'une app) :
        // on retrouve toujours l'écran d'accueil propre, comme sur iOS.
        // Les marges sont relues : le mode de navigation a pu changer.
        self.insets_ok = false;
        self.metrics_ok = false;
        if self.launched {
            // Retour d'une app : l'accueil est déjà là, sans animation de fermeture.
            self.sheet = 0.0;
            self.sheet_v = 0.0;
            self.scroll = 0.0;
        }
        // Appui sur Accueil (ou geste) alors que Prisme est déjà devant : la
        // bibliothèque redescend en douceur.
        self.launched = false;
        self.sheet_target = 0.0;
        self.from_pill = false;
        self.search.clear();
        if self.search_on {
            self.search_on = false;
            p.show_keyboard(false);
        }
        self.menu = None;
        self.launching = None;
        self.touch.down = false;
        self.battery_at = -100.0;
        // Les icônes rebondissent en place au retour sur l'accueil.
        self.appear_t0 = self.now();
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
        if !self.insets_ok {
            if let Some(i) = p.insets() {
                self.insets_ok = true;
                if i.top > 0.0 {
                    self.top = i.top;
                }
                // En mode gestes la barre est une simple poignée : on garde un peu d'air.
                self.bottom = if i.gestures { i.bottom.max(16.0 * self.dp) } else { i.bottom.max(8.0 * self.dp) };
                self.edge_l = i.edge_left;
                self.edge_r = i.edge_right;
                self.gestures = i.gestures;
                self.redraw = true;
            }
        }
    }

    /// Vrai si le toucher commence dans une bande de bord réservée au geste « retour ».
    fn in_back_edge(&self, x: f32) -> bool {
        self.gestures && (x < self.edge_l || x > self.w - self.edge_r)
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
            || self.press_amt.abs() > 0.002
            || self.press_v.abs() > 0.01
            || !self.ripples.is_empty()
            || self.agitation > 0.02
            || self.launching.is_some()
            || now - self.appear_t0 < 1.3
            || now - self.lib_t0 < 1.0
            || self.pull > 0.005
            || now < self.awake_until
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
        // Ressort sous-amorti : pression « gélatineuse » qui rebondit au relâcher.
        let (k, c) = (420.0f32, 2.0 * 420f32.sqrt() * 0.38);
        for _ in 0..4 {
            let a = k * (goal - self.press_amt) - c * self.press_v;
            self.press_v += a * dt / 4.0;
            self.press_amt += self.press_v * dt / 4.0;
        }
        if !pressing && self.press_amt.abs() < 0.002 && self.press_v.abs() < 0.01 {
            self.press_amt = 0.0;
            self.press_v = 0.0;
        }

        // Gouttes, agitation du liquide, traction de la feuille.
        self.ripples.retain(|r| now - r[2] < 3.0);
        self.agitation *= (-dt * 1.1).exp();
        self.agitation = (self.agitation + self.sheet_v.abs() * dt * 0.6 + self.scroll_v.abs() / self.h * dt * 0.8).min(2.0);
        let pull_goal = if self.touch.drag == Drag::Sheet { 1.0 } else { 0.0 };
        self.pull += (pull_goal - self.pull) * (1.0 - (-dt * 10.0).exp());

        // Inclinaison du téléphone (lissée).
        let (tx, ty) = p.tilt();
        let (ox, oy) = self.tilt;
        self.tilt = (ox + (tx - ox) * (1.0 - (-dt * 6.0).exp()), oy + (ty - oy) * (1.0 - (-dt * 6.0).exp()));
        // Zone morte : les petits tremblements de la main ne relancent pas le rendu.
        let (dx, dy) = (self.tilt.0 - self.tilt_drawn.0, self.tilt.1 - self.tilt_drawn.1);
        if dx.abs() + dy.abs() > 0.07 {
            self.tilt_drawn = self.tilt;
            self.wake(0.6);
        }
        // Curseur de recherche : une image à chaque clignotement, pas 60 par seconde.
        let blink = self.search_on && (now * 2.0).fract() < 0.6;
        if blink != self.blink_on {
            self.blink_on = blink;
            self.redraw = true;
        }

        // Lancement différé après l'animation.
        if let Some(l) = &mut self.launching {
            let age = now - l.t0;
            if !l.fired && age > 0.32 {
                l.fired = true;
                let key = l.key.clone();
                self.launch(p, &key);
            } else if age > 2.2 {
                self.launching = None;
            }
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
        if self.launching.is_none() {
            let bg = matches!(self.touch.target, Target::HomeBg | Target::LibBg);
            self.add_ripple(x, y, if bg { 1.0 } else { 0.55 });
        }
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
                } else if !self.in_back_edge(self.touch.x0) {
                    // Glisser horizontal = changer de fond, sauf depuis les bords
                    // (le système y lit le geste « retour »).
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
                    self.start_launch(p, k, t);
                }
            }
            Target::LibApp(i) => {
                let k = self.apps[i].key.clone();
                self.start_launch(p, k, t);
            }
            Target::GoogleBar => self.google_search(p, false),
            Target::GoogleMic => self.google_search(p, true),
            Target::DateWidget => {
                if let Some(a) = self.apps.iter().find(|a| a.pkg.contains("calendar")) {
                    let k = a.key.clone();
                    self.launch(p, &k);
                }
            }
            Target::Clock => {
                p.open("android.intent.action.SHOW_ALARMS", None);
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
            Target::HomeBg | Target::Clock | Target::DateWidget => {
                p.haptic(18);
                self.home_menu(x, y);
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ dessin

    pub fn draw(&mut self, r: &mut Renderer, t: &mut Text) {
        self.redraw = false;
        // Le fond bouge lentement : 12 images par seconde suffisent.
        let wall_t = (self.wall_time * 12.0).floor() / 12.0;
        let key = (wall_t, self.colors, r.w, r.h);
        if key != self.last_wall {
            r.render_wallpaper(wall_t, &self.colors);
            self.last_wall = key;
        }
        self.hits.clear();
        self.icon_rects.clear();
        self.lib = self.compute_lib();
        let p = self.sheet.clamp(0.0, 1.0);
        r.dp = self.dp;
        // La lumière suit l'inclinaison du téléphone et respire doucement.
        let (tx, ty) = self.tilt;
        let th = 0.55 + 0.18 * (self.wall_time * 0.35).sin() - 0.4 * p + tx * 0.9;
        r.light_dir = [-th.sin(), th.cos() + (ty - 0.6) * 0.5];
        r.time = self.wall_time;
        r.tilt = [tx, ty - 0.6];
        r.parallax = [tx * 0.012, (ty - 0.6) * 0.010];
        r.wave_gain = 1.0 + 2.2 * self.agitation;
        let now = self.now();
        r.ripples = [[0.0; 4]; 6];
        for (i, rp) in self.ripples.iter().enumerate().take(6) {
            r.ripples[i] = [rp[0], rp[1], now - rp[2], rp[3]];
        }
        r.begin_frame(1.0);
        self.draw_home(r, t, p);
        self.draw_library(r, t, p);
        self.draw_menu(r, t);
        self.draw_launch(r, t);
        self.draw_toast(r, t);
        r.end_frame();
    }

    fn accent(&self) -> Rgba {
        let c = self.colors[4];
        [c[0], c[1], c[2], 1.0]
    }

    /// Apparition en cascade : (échelle, opacité) pour un élément retardé de `delay` s.
    fn appear(&self, t0: f32, delay: f32, dur: f32) -> (f32, f32) {
        let t = ((self.now() - t0 - delay) / dur).clamp(0.0, 1.0);
        (0.55 + 0.45 * ease_out_back(t), (t * 2.5).min(1.0))
    }

    fn press_of(&self, tg: Target) -> f32 {
        if self.touch.target == tg && self.menu.is_none() {
            self.press_amt
        } else {
            0.0
        }
    }

    /// Icône d'app : forme « squircle », ombre douce et liseré de verre.
    #[allow(clippy::too_many_arguments)]
    fn draw_icon(&mut self, r: &mut Renderer, t: &mut Text, ai: usize, x: f32, y: f32, size: f32, tg: Option<Target>) {
        if let Some(tg) = tg {
            self.icon_rects.push((tg, [x, y, size, size]));
        }
        let rad = size * 0.235;
        r.shadow(x, y + size * 0.07, size, size, rad, size * 0.16, [0.0, 0.0, 0.0, 0.30]);
        let a = &self.apps[ai];
        if let Some(slot) = self.icons.get(&a.key) {
            r.icon(*slot, x, y, size, rad, 1.0);
        } else {
            r.rect(x, y, size, size, rad, [1.0, 1.0, 1.0, 0.25]);
            let s = a.label.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            t.draw_centered(r, &s, x + size * 0.5, y + size * 0.5 - size * 0.27, size * 0.42, BOLD, WHITE);
        }
        r.stroke(x, y, size, size, rad, (0.9 * self.dp).max(1.0), [1.0, 1.0, 1.0, 0.22]);
    }

    fn magnifier(&self, r: &mut Renderer, x: f32, y: f32, k: f32, col: Rgba) {
        let dp = self.dp * k;
        r.stroke(x, y, 13.0 * dp, 13.0 * dp, 6.5 * dp, 2.0 * dp, col);
        r.line(x + 10.5 * dp, y + 10.5 * dp, x + 16.0 * dp, y + 16.0 * dp, 2.4 * dp, col);
    }

    /// « G » de Google en quatre couleurs, dessiné par petits segments d'arc.
    fn google_g(&self, r: &mut Renderer, cx: f32, cy: f32, rad: f32) {
        const BLUE: Rgba = [0.26, 0.52, 0.96, 1.0];
        const GREEN: Rgba = [0.20, 0.66, 0.33, 1.0];
        const YELLOW: Rgba = [0.98, 0.74, 0.02, 1.0];
        const RED: Rgba = [0.92, 0.26, 0.21, 1.0];
        let lw = rad * 0.42;
        r.rect(cx - rad * 1.55, cy - rad * 1.55, rad * 3.1, rad * 3.1, rad * 1.55, [1.0, 1.0, 1.0, 0.96]);
        // Angles en degrés, sens horaire depuis « 3 h ».
        let n = 28;
        for i in 0..n {
            let a0 = 8.0 + 300.0 * i as f32 / n as f32;
            let a1 = 8.0 + 300.0 * (i + 1) as f32 / n as f32;
            let mid = (a0 + a1) * 0.5;
            let col = match mid {
                m if m < 50.0 => BLUE,
                m if m < 135.0 => GREEN,
                m if m < 215.0 => YELLOW,
                _ => RED,
            };
            let (r0, r1) = (a0.to_radians(), a1.to_radians());
            r.line(cx + rad * r0.cos(), cy + rad * r0.sin(), cx + rad * r1.cos(), cy + rad * r1.sin(), lw, col);
        }
        r.line(cx + rad * 0.05, cy, cx + rad * 1.02, cy, lw, BLUE);
    }

    /// Icône micro.
    fn mic(&self, r: &mut Renderer, cx: f32, cy: f32, c: Rgba) {
        let d = self.dp;
        r.rect(cx - 3.6 * d, cy - 9.5 * d, 7.2 * d, 12.5 * d, 3.6 * d, c);
        let lw = 1.8 * d;
        let n = 10;
        for i in 0..n {
            let a0 = std::f32::consts::PI * i as f32 / n as f32;
            let a1 = std::f32::consts::PI * (i + 1) as f32 / n as f32;
            let rr = 6.5 * d;
            let oy = cy - 1.0 * d;
            r.line(cx + rr * a0.cos(), oy + rr * a0.sin(), cx + rr * a1.cos(), oy + rr * a1.sin(), lw, c);
        }
        r.line(cx, cy + 5.5 * d, cx, cy + 9.0 * d, lw, c);
        r.line(cx - 4.0 * d, cy + 9.0 * d, cx + 4.0 * d, cy + 9.0 * d, lw, c);
    }

    fn draw_home(&mut self, r: &mut Renderer, t: &mut Text, p: f32) {
        if p > 0.995 {
            return;
        }
        let dp = self.dp;
        let (w, h) = (self.w, self.h);
        let sc = 1.0 - 0.05 * ease_out(p);
        r.xf = Xform { s: sc, cx: w * 0.5, cy: h * 0.5, tx: self.swipe_dx * 0.1, ty: 0.0 };
        let interactive = p < 0.02 && self.menu.is_none();
        if interactive {
            self.hits.push(([0.0, 0.0, w, h], Target::HomeBg));
        }

        // --- Widgets en verre --------------------------------------------
        let pad = 20.0 * dp;
        let gap = 16.0 * dp;
        let ws = ((w - 2.0 * pad - gap) * 0.5).min(200.0 * dp);
        let wx0 = w * 0.5 - ws - gap * 0.5;
        let wx1 = w * 0.5 + gap * 0.5;
        let wy = self.top + 14.0 * dp;
        let wrad = 28.0 * dp;
        let home_xf = r.xf;
        let lt = local_time();
        for (wi, (x, tg)) in [(wx0, Target::Clock), (wx1, Target::DateWidget)].into_iter().enumerate() {
            let (asc, aal) = self.appear(self.appear_t0, wi as f32 * 0.06, 0.6);
            r.xf = Xform { s: sc * asc, cx: x + ws * 0.5, cy: wy + ws * 0.5, tx: home_xf.tx, ty: 0.0 };
            r.alpha = aal;
            let pa = self.press_of(tg);
            let grow = 1.0 + 0.04 * pa;
            let (gx, gy, gs) = (x - ws * (grow - 1.0) * 0.5, wy - ws * (grow - 1.0) * 0.5, ws * grow);
            r.shadow(gx, gy + 10.0 * dp, gs, gs, wrad, 26.0 * dp, [0.0, 0.0, 0.0, 0.22]);
            let mut g = Glass::new(gx, gy, gs, gs, wrad, dp);
            g.bezel = 24.0 * dp;
            g.refract = 22.0 * dp + 10.0 * dp * pa;
            g.frost = 0.72;
            g.tint = [0.0, 0.0, 0.03, 0.14];
            r.glass(&g);
            if interactive {
                self.hits.push(([x, wy, ws, ws], tg));
            }
            if wi == 0 {
                self.draw_clock(r, wx0 + ws * 0.5, wy + ws * 0.5, ws * 0.40, &lt);
            } else {
                self.draw_date(r, t, wx1, wy, ws, &lt);
            }
        }
        r.xf = home_xf;
        r.alpha = 1.0;

        // --- Géométrie dock / barre Google ------------------------------------
        // Dock compact : Appel, Messages, Caméra.
        let dock_h = 90.0 * dp;
        let dock_y = h - self.bottom - 12.0 * dp - dock_h;
        let spacing = 92.0 * dp;
        let dock_w = (spacing * DOCK as f32 + 26.0 * dp).min(w - 20.0 * dp);
        let dock_x = w * 0.5 - dock_w * 0.5;
        let pill_h = 56.0 * dp;
        let pill_y = dock_y - 22.0 * dp - pill_h;

        // --- Grille d'apps -------------------------------------------------
        let favs: Vec<(usize, usize)> = self
            .favorites
            .iter()
            .enumerate()
            .filter_map(|(fi, k)| self.app_index(k).map(|ai| (fi, ai)))
            .collect();
        let gx0 = 14.0 * dp;
        let cw = (w - 28.0 * dp) / 4.0;
        let ch = 102.0 * dp;
        let isz = 62.0 * dp;
        // Apps calées au-dessus de la barre Google : à portée de pouce.
        let top_min = wy + ws + 28.0 * dp;
        let max_rows = (((pill_y - 8.0 * dp - top_min) / ch).floor()).max(0.0) as usize;
        let rows = favs.len().saturating_sub(DOCK).div_ceil(4).min(max_rows);
        let gy0 = (pill_y - 14.0 * dp - rows as f32 * ch).max(top_min);
        if favs.is_empty() {
            let gy = gy0 + 20.0 * dp;
            r.capture();
            let mut g = Glass::new(28.0 * dp, gy, w - 56.0 * dp, 84.0 * dp, 28.0 * dp, dp);
            g.frost = 0.7;
            g.tint = [0.0, 0.0, 0.03, 0.14];
            r.glass(&g);
            t.draw_centered(r, "Maintenez une app dans la bibliothèque", w * 0.5, gy + 20.0 * dp, 14.0 * dp, MEDIUM, WHITE);
            t.draw_centered(r, "pour l'ajouter à l'accueil", w * 0.5, gy + 44.0 * dp, 14.0 * dp, MEDIUM, [1.0, 1.0, 1.0, 0.75]);
        }
        let lfs = (12.0 * dp).round();
        let grid_n = favs.len().saturating_sub(DOCK);
        for (n, &(fi, ai)) in favs.iter().skip(DOCK).enumerate() {
            let (row, col) = (n / 4, n % 4);
            if row >= max_rows {
                break;
            }
            // Rangée incomplète centrée (ex. 4 + 3 apps).
            let in_row = (grid_n - row * 4).min(4);
            let x = gx0 + (4 - in_row) as f32 * cw * 0.5 + col as f32 * cw;
            let y = gy0 + row as f32 * ch;
            let (asc, aal) = self.appear(self.appear_t0, 0.10 + n as f32 * 0.03, 0.55);
            r.alpha = aal;
            let sz = isz * (1.0 - 0.12 * self.press_of(Target::Fav(fi))) * asc;
            let ix = x + cw * 0.5 - sz * 0.5;
            let iy = y + 4.0 * dp + (isz - sz) * 0.5;
            self.draw_icon(r, t, ai, ix, iy, sz, Some(Target::Fav(fi)));
            let label = t.ellipsize(&self.apps[ai].label, lfs, MEDIUM, cw - 8.0 * dp);
            t.draw_shadowed(r, &label, x + cw * 0.5, y + 4.0 * dp + isz + 7.0 * dp, lfs, MEDIUM, WHITE, dp);
            r.alpha = 1.0;
            if interactive {
                self.hits.push(([x, y, cw, ch], Target::Fav(fi)));
            }
        }

        // --- Barre de recherche Google en verre liquide -----------------------
        let pill_x = 20.0 * dp;
        let pill_w = w - 40.0 * dp;
        self.pill_rect = [pill_x, pill_y, pill_w, pill_h];
        let pa = self.press_of(Target::GoogleBar).max(self.press_of(Target::GoogleMic) * 0.4);
        let (asc, aal) = self.appear(self.appear_t0, 0.18, 0.6);
        r.xf = Xform { s: sc * (0.9 + 0.1 * asc) * (1.0 + 0.02 * pa), cx: w * 0.5, cy: pill_y + pill_h * 0.5, tx: home_xf.tx, ty: 0.0 };
        r.alpha = aal;
        r.shadow(pill_x, pill_y + 8.0 * dp, pill_w, pill_h, pill_h * 0.5, 20.0 * dp, [0.0, 0.0, 0.0, 0.22]);
        let mut g = Glass::new(pill_x, pill_y, pill_w, pill_h, pill_h * 0.5, dp);
        g.bezel = 22.0 * dp;
        g.refract = 22.0 * dp + 10.0 * dp * pa;
        g.frost = 0.5;
        g.wave = 1.8 * dp;
        g.tint = [1.0, 1.0, 1.0, 0.10 + 0.08 * pa];
        r.glass(&g);
        let gcx = pill_x + 32.0 * dp;
        let gcy = pill_y + pill_h * 0.5;
        self.google_g(r, gcx, gcy, 11.0 * dp);
        let fs = (16.0 * dp).round();
        t.draw(r, "Rechercher sur Google", pill_x + 56.0 * dp, gcy - fs * 0.64, fs, MEDIUM, [1.0, 1.0, 1.0, 0.92]);
        // Micro : petite bulle de verre dans la barre.
        let md = 40.0 * dp;
        let (mx, my) = (pill_x + pill_w - md - 8.0 * dp, gcy - md * 0.5);
        let mp = self.press_of(Target::GoogleMic);
        let mut mg = Glass::new(mx, my, md, md, md * 0.5, dp);
        mg.bezel = 14.0 * dp;
        mg.refract = 12.0 * dp + 8.0 * dp * mp;
        mg.frost = 0.3;
        mg.tint = [1.0, 1.0, 1.0, 0.14 + 0.14 * mp];
        r.capture();
        r.glass(&mg);
        self.mic(r, mx + md * 0.5, my + md * 0.5, WHITE);
        r.xf = home_xf;
        r.alpha = 1.0;
        if interactive {
            self.hits.push(([pill_x, pill_y - 6.0 * dp, pill_w, pill_h + 12.0 * dp], Target::GoogleBar));
            self.hits.push(([mx - 10.0 * dp, pill_y - 6.0 * dp, md + 18.0 * dp, pill_h + 12.0 * dp], Target::GoogleMic));
        }

        // --- Dock ------------------------------------------------------------
        let dock: Vec<(usize, usize)> = favs.iter().take(DOCK).copied().collect();
        let start = dock_x + (dock_w - spacing * dock.len() as f32) * 0.5;
        let (dsc, dal) = self.appear(self.appear_t0, 0.12, 0.7);
        r.xf = Xform { s: sc * (0.85 + 0.15 * dsc), cx: w * 0.5, cy: dock_y + dock_h * 0.5, tx: home_xf.tx, ty: 0.0 };
        r.alpha = dal;
        r.shadow(dock_x, dock_y + 12.0 * dp, dock_w, dock_h, 38.0 * dp, 30.0 * dp, [0.0, 0.0, 0.0, 0.25]);
        let mut g = Glass::new(dock_x, dock_y, dock_w, dock_h, 38.0 * dp, dp);
        g.bezel = 30.0 * dp;
        g.refract = 34.0 * dp;
        g.frost = 0.28;
        g.tint = [1.0, 1.0, 1.0, 0.05];
        // Bulle de liquide qui sort du dock sous l'icône pressée.
        for (k, (fi, _)) in dock.iter().enumerate() {
            let pa = self.press_of(Target::Fav(*fi)).max(0.0);
            if pa > 0.01 {
                let cx = start + spacing * (k as f32 + 0.5);
                let d = isz + 16.0 * dp * pa;
                let cy = dock_y + dock_h * 0.5 - 22.0 * dp * pa;
                g.blob = Some([cx - d * 0.5, cy - d * 0.5, d, d, d * 0.5, 22.0 * dp]);
                g.refract += 10.0 * dp * pa;
            }
        }
        r.glass(&g);
        r.alpha = 1.0;
        for (k, (fi, ai)) in dock.into_iter().enumerate() {
            let cx = start + spacing * (k as f32 + 0.5);
            let pa = self.press_of(Target::Fav(fi));
            let cy = dock_y + dock_h * 0.5 - 22.0 * dp * pa.max(0.0);
            let (asc, aal) = self.appear(self.appear_t0, 0.2 + k as f32 * 0.05, 0.55);
            r.alpha = aal;
            let sz = isz * (1.0 + 0.06 * pa) * asc;
            self.draw_icon(r, t, ai, cx - sz * 0.5, cy - sz * 0.5, sz, Some(Target::Fav(fi)));
            r.alpha = 1.0;
            if interactive {
                self.hits.push(([cx - spacing * 0.5, dock_y, spacing, dock_h], Target::Fav(fi)));
            }
        }
        r.xf = home_xf;

        r.alpha = 1.0;
        r.xf = Xform::ID;
    }

    /// Horloge analogique (widget de gauche).
    fn draw_clock(&self, r: &mut Renderer, cx: f32, cy: f32, rad: f32, lt: &LocalTime) {
        let dp = self.dp;
        let pi = std::f32::consts::PI;
        for i in 0..12 {
            let a = i as f32 * pi / 6.0;
            let major = i % 3 == 0;
            let (r0, r1) = (rad * 0.94, rad * if major { 0.74 } else { 0.83 });
            let (s, c) = (a.sin(), a.cos());
            r.line(
                cx + s * r1,
                cy - c * r1,
                cx + s * r0,
                cy - c * r0,
                if major { 3.4 * dp } else { 2.0 * dp },
                [1.0, 1.0, 1.0, if major { 0.95 } else { 0.5 }],
            );
        }
        let ah = ((lt.hour % 12) as f32 + lt.min as f32 / 60.0) * pi / 6.0;
        let am = lt.min as f32 * pi / 30.0;
        let hand = |r: &mut Renderer, a: f32, len: f32, wdt: f32, col: Rgba| {
            let (s, c) = (a.sin(), a.cos());
            let tail = rad * 0.10;
            r.line(cx - s * tail, cy + c * tail + 2.0 * dp, cx + s * len, cy - c * len + 2.0 * dp, wdt, [0.0, 0.0, 0.0, 0.25]);
            r.line(cx - s * tail, cy + c * tail, cx + s * len, cy - c * len, wdt, col);
        };
        hand(r, ah, rad * 0.50, 6.5 * dp, WHITE);
        hand(r, am, rad * 0.80, 4.5 * dp, WHITE);
        let d = 11.0 * dp;
        r.rect(cx - d * 0.5, cy - d * 0.5, d, d, d * 0.5, WHITE);
        let d2 = 4.5 * dp;
        r.rect(cx - d2 * 0.5, cy - d2 * 0.5, d2, d2, d2 * 0.5, self.accent());
    }

    /// Widget date + batterie (à droite).
    fn draw_date(&self, r: &mut Renderer, t: &mut Text, x: f32, y: f32, ws: f32, lt: &LocalTime) {
        let k = ws / (178.0 * self.dp);
        let dp = self.dp * k;
        let px = x + 18.0 * dp;
        t.draw(r, &DAYS[lt.wday].to_uppercase(), px, y + 18.0 * dp, 13.0 * dp, BOLD, self.accent());
        t.draw(r, &lt.mday.to_string(), px - 3.0 * dp, y + 30.0 * dp, 64.0 * dp, LIGHT, WHITE);
        let month = MONTHS[lt.mon];
        let month = month[..1].to_uppercase() + &month[1..];
        t.draw(r, &month, px, y + 106.0 * dp, 16.0 * dp, MEDIUM, [1.0, 1.0, 1.0, 0.85]);
        if let Some((pct, charging)) = self.battery {
            let (bx, by) = (px + 11.0 * dp, y + ws - 28.0 * dp);
            let col = if charging {
                [0.40, 0.95, 0.50, 1.0]
            } else if pct <= 20 {
                [1.0, 0.38, 0.33, 1.0]
            } else {
                WHITE
            };
            r.ring(bx, by, 10.0 * dp, 3.6 * dp, 1.0, [1.0, 1.0, 1.0, 0.22]);
            r.ring(bx, by, 10.0 * dp, 3.6 * dp, pct.clamp(0, 100) as f32 / 100.0, col);
            t.draw(r, &format!("{pct}\u{202f}%"), bx + 20.0 * dp, by - 9.5 * dp, 15.0 * dp, BOLD, WHITE);
        }
    }

    fn compute_lib(&self) -> LibLayout {
        let dp = self.dp;
        let pad = 12.0 * dp;
        let scrub_w = 26.0 * dp;
        let cols = 4;
        let cw = (self.w - pad - scrub_w) / cols as f32;
        let ch = 102.0 * dp;
        let hh = 44.0 * dp;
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

        // Feuille : verre dépoli qui floute l'accueil derrière elle.
        r.capture();
        r.shadow(0.0, sy, w, h, 40.0 * dp, 30.0 * dp, [0.0, 0.0, 0.0, 0.3 * p]);
        let mut g = Glass::new(0.0, sy, w, h + 80.0 * dp, 40.0 * dp, dp);
        g.bezel = 30.0 * dp;
        g.refract = 40.0 * dp;
        g.frost = 1.0;
        g.tint = [0.02, 0.02, 0.05, 0.30];
        g.alpha = (p * 3.0).min(1.0);
        g.wave = 2.0 * dp;
        // Le bord de la feuille est tiré par le doigt comme une goutte.
        if self.pull > 0.01 {
            let d = 90.0 * dp;
            let bx = self.touch.x - d * 0.5;
            let by = sy - 26.0 * dp * self.pull;
            g.blob = Some([bx, by, d, d, d * 0.5, 50.0 * dp * self.pull]);
        }
        r.glass(&g);
        if interactive {
            self.hits.push(([0.0, 0.0, w, h], Target::LibBg));
        }

        // Contenu défilant (passe sous la barre de recherche).
        let top = sy + self.content_top();
        let clip_top = sy + self.top;
        r.set_clip(Some([0.0, clip_top, w, h - clip_top]));
        let isz = 60.0 * dp;
        let lfs = (12.0 * dp).round();
        let items = std::mem::take(&mut self.lib.items);
        let lib_t0 = self.lib_t0;
        for it in &items {
            let y0 = top + it.y - self.scroll;
            if y0 > h || y0 + it.h + 60.0 * dp < clip_top {
                continue;
            }
            // Cascade à l'ouverture : chaque ligne monte avec un petit rebond.
            let delay = ((y0 - top) / h).clamp(0.0, 1.0) * 0.28;
            let ta = ((self.now() - lib_t0 - delay) / 0.5).clamp(0.0, 1.0);
            let y = y0 + (1.0 - ease_out_back(ta)) * 60.0 * dp;
            r.alpha = (ta * 2.5).min(1.0);
            match &it.kind {
                LibKind::Header(s) => {
                    t.draw(r, s, it.x + 8.0 * dp, y + 12.0 * dp, 22.0 * dp, BOLD, WHITE);
                }
                LibKind::App(i) => {
                    let i = *i;
                    let sz = isz * (1.0 - 0.1 * self.press_of(Target::LibApp(i)));
                    let ix = it.x + it.w * 0.5 - sz * 0.5;
                    let iy = y + 4.0 * dp + (isz - sz) * 0.5;
                    self.draw_icon(r, t, i, ix, iy, sz, Some(Target::LibApp(i)));
                    let label = t.ellipsize(&self.apps[i].label, lfs, MEDIUM, it.w - 8.0 * dp);
                    t.draw_centered(r, &label, it.x + it.w * 0.5, y + 4.0 * dp + isz + 7.0 * dp, lfs, MEDIUM, [1.0, 1.0, 1.0, 0.95]);
                    if interactive && y + it.h > top {
                        let yy = y.max(top);
                        self.hits.push(([it.x, yy, it.w, y + it.h - yy], Target::LibApp(i)));
                    }
                }
            }
            r.alpha = 1.0;
        }
        self.lib.items = items;
        if self.search_on && !self.search.trim().is_empty() && self.lib.items.is_empty() {
            t.draw_centered(r, "Aucun résultat", w * 0.5, top + 40.0 * dp, 17.0 * dp, MEDIUM, [1.0, 1.0, 1.0, 0.7]);
        }
        r.set_clip(None);

        // Barre de recherche en verre clair : les icônes se déforment dessous.
        r.capture();
        let (fx, fy, fw, fh) = (14.0 * dp, sy + self.top + 10.0 * dp, w - 28.0 * dp, 50.0 * dp);
        // Ouverte depuis la pilule : la pilule s'étire et devient la barre.
        let (bx, by, bw, bh) = if self.from_pill {
            let e = ease_out_back(p);
            let pr = self.pill_rect;
            (lerp(pr[0], fx, e), lerp(pr[1], fy, ease_out(p)), lerp(pr[2], fw, e).max(pr[3]), lerp(pr[3], fh, e))
        } else {
            (fx, fy, fw, fh)
        };
        let mut sg = Glass::new(bx, by, bw, bh, bh * 0.5, dp);
        sg.bezel = 18.0 * dp;
        sg.refract = 20.0 * dp;
        sg.frost = 0.62;
        sg.tint = [0.02, 0.02, 0.05, if self.search_on { 0.34 } else { 0.26 }];
        r.glass(&sg);
        self.magnifier(r, bx + 18.0 * dp, by + bh * 0.5 - 8.0 * dp, 1.0, [1.0, 1.0, 1.0, 0.85]);
        let tx = bx + 46.0 * dp;
        let fs = (17.0 * dp).round();
        let ty = by + bh * 0.5 - fs * 0.62;
        if self.search.is_empty() {
            let ph = format!("Rechercher dans {} apps", self.apps.len());
            t.draw(r, &ph, tx, ty, fs, MEDIUM, [1.0, 1.0, 1.0, 0.6]);
        } else {
            let shown = t.ellipsize(&self.search, fs, MEDIUM, bw - 100.0 * dp);
            t.draw(r, &shown, tx, ty, fs, MEDIUM, WHITE);
        }
        if self.search_on && (self.now() * 2.0).fract() < 0.6 {
            let cw = if self.search.is_empty() { 0.0 } else { t.measure(&self.search, fs, MEDIUM).min(bw - 100.0 * dp) };
            r.rect(tx + cw + 1.0 * dp, by + 14.0 * dp, 2.0 * dp, bh - 28.0 * dp, 1.0 * dp, self.accent());
        }
        if interactive {
            self.hits.push(([bx, by, bw, bh], Target::SearchBar));
        }
        if !self.search.is_empty() {
            let d = 24.0 * dp;
            let cx = bx + bw - 14.0 * dp - d;
            let cyy = by + bh * 0.5 - d * 0.5;
            r.rect(cx, cyy, d, d, d * 0.5, [1.0, 1.0, 1.0, 0.30]);
            let (mx, my, k) = (cx + d * 0.5, cyy + d * 0.5, 4.5 * dp);
            r.line(mx - k, my - k, mx + k, my + k, 2.0 * dp, [0.1, 0.1, 0.12, 0.9]);
            r.line(mx - k, my + k, mx + k, my - k, 2.0 * dp, [0.1, 0.1, 0.12, 0.9]);
            if interactive {
                self.hits.push(([cx - 10.0 * dp, by, d + 24.0 * dp, bh], Target::SearchClear));
            }
        }

        // Index alphabétique.
        let searching = self.search_on && !self.search.trim().is_empty();
        if !searching && self.lib.sections.len() > 1 {
            let (s0, step) = self.scrubber_geom();
            let n = self.lib.sections.len() as f32;
            let sx = w - 15.0 * dp;
            let cur = self.scrub.map(|s| s.0);
            for (k, (c, _)) in self.lib.sections.iter().enumerate() {
                let ly = sy + s0 + k as f32 * step + step * 0.5 - 6.5 * dp;
                let col = if Some(*c) == cur { WHITE } else { self.accent() };
                t.draw_centered(r, &c.to_string(), sx, ly, 11.0 * dp, BOLD, col);
            }
            if interactive {
                self.hits.push(([w - 36.0 * dp, sy + s0 - 10.0 * dp, 36.0 * dp, step * n + 20.0 * dp], Target::Scrubber));
            }
            if let Some((c, fy)) = self.scrub {
                r.capture();
                let d = 84.0 * dp;
                let gx = w - 124.0 * dp;
                let gy = (fy - d * 0.5).clamp(top, h - d - self.bottom);
                r.shadow(gx, gy + 8.0 * dp, d, d, d * 0.5, 20.0 * dp, [0.0, 0.0, 0.0, 0.3]);
                let mut bg = Glass::new(gx, gy, d, d, d * 0.5, dp);
                bg.bezel = d * 0.4;
                bg.refract = 26.0 * dp;
                bg.frost = 0.1;
                bg.tint = [1.0, 1.0, 1.0, 0.06];
                r.glass(&bg);
                t.draw_centered(r, &c.to_string(), gx + d * 0.5, gy + d * 0.5 - 22.0 * dp, 38.0 * dp, BOLD, WHITE);
            }
        }
    }

    fn draw_menu(&mut self, r: &mut Renderer, t: &mut Text) {
        let Some(m) = &self.menu else { return };
        let closing = m.closing;
        let lift = m.lift;
        let labels: Vec<(String, bool)> = m.items.iter().map(|(l, _, d)| (l.clone(), *d)).collect();
        let (ax, ay) = (m.ax, m.ay);
        let a = ease_out(m.t);
        let dp = self.dp;
        let (w, h) = (self.w, self.h);

        // Tout l'écran se floute derrière le menu.
        r.capture();
        let mut bg = Glass::new(0.0, 0.0, w, h, 0.0, dp);
        bg.bezel = 1.0;
        bg.refract = 0.0;
        bg.frost = 1.0;
        bg.light = 0.0;
        bg.tint = [0.0, 0.0, 0.02, 0.25];
        bg.alpha = a;
        r.glass(&bg);

        // Icône soulevée (dessinée après le panneau, au-dessus du liquide).
        let mut anchor = [ax - 1.0, ay - 1.0, 2.0, 2.0];
        if let Some((rc, _)) = lift {
            let sz = rc[2] * (1.0 + 0.12 * a);
            anchor = [rc[0] + rc[2] * 0.5 - sz * 0.5, rc[1] + rc[3] * 0.5 - sz * 0.5, sz, sz];
        }

        // Panneau du menu : il « coule » hors de l'icône comme une goutte
        // qui s'étire, puis se détache en gardant un pont liquide.
        r.capture();
        let mw = 250.0 * dp;
        let ih = 50.0 * dp;
        let mh = ih * labels.len() as f32;
        let x = if lift.is_some() { anchor[0] } else { anchor[0] - mw * 0.5 }.clamp(14.0 * dp, w - mw - 14.0 * dp);
        let mut y = anchor[1] + anchor[3] + 14.0 * dp;
        let mut oy = anchor[1] + anchor[3];
        if y + mh > h - self.bottom - 14.0 * dp {
            y = anchor[1] - 14.0 * dp - mh;
            oy = anchor[1];
        }
        y = y.max(self.top + 8.0 * dp);
        let _ = oy;
        let e = ease_out_back(m.t.clamp(0.0, 1.0));
        let seed = if lift.is_some() { anchor } else { [ax - 20.0 * dp, ay - 20.0 * dp, 40.0 * dp, 40.0 * dp] };
        let (px, py) = (lerp(seed[0], x, e), lerp(seed[1], y, e));
        let (pw, ph) = (lerp(seed[2], mw, e).max(8.0 * dp), lerp(seed[3], mh, e).max(8.0 * dp));
        let prad = lerp(seed[2] * 0.3, 26.0 * dp, a).min(ph * 0.5);
        r.alpha = (a * 3.0).min(1.0);
        r.shadow(px, py + 12.0 * dp, pw, ph, prad, 30.0 * dp, [0.0, 0.0, 0.0, 0.35 * a]);
        let mut g = Glass::new(px, py, pw, ph, prad, dp);
        g.bezel = 20.0 * dp;
        g.refract = 24.0 * dp + 30.0 * dp * (1.0 - a);
        g.frost = 0.55;
        g.tint = [0.10, 0.10, 0.13, 0.50];
        g.wave = 3.0 * dp;
        // Pont liquide vers l'icône (ou une goutte au point touché).
        g.blob = Some([seed[0], seed[1], seed[2], seed[3], seed[2] * 0.235, 34.0 * dp * (1.0 - a * 0.6)]);
        r.glass(&g);
        r.alpha = ((a - 0.45) / 0.55).clamp(0.0, 1.0);
        let mut hits = vec![([0.0, 0.0, w, h], Target::MenuBg)];
        let pressed = if self.touch.down { self.touch.target } else { Target::None };
        for (i, (label, danger)) in labels.iter().enumerate() {
            let iy = y + i as f32 * ih;
            if pressed == Target::MenuItem(i) {
                r.rect(x + 6.0 * dp, iy + 3.0 * dp, mw - 12.0 * dp, ih - 6.0 * dp, 18.0 * dp, [1.0, 1.0, 1.0, 0.16]);
            }
            if i > 0 {
                r.rect(x + 16.0 * dp, iy, mw - 32.0 * dp, (0.7 * dp).max(1.0), 0.0, [1.0, 1.0, 1.0, 0.13]);
            }
            let col = if *danger { [1.0, 0.42, 0.40, 1.0] } else { WHITE };
            t.draw(r, label, x + 20.0 * dp, iy + ih * 0.5 - 10.5 * dp, 16.0 * dp, MEDIUM, col);
            hits.push(([x, iy, mw, ih], Target::MenuItem(i)));
        }
        r.alpha = 1.0;
        if let Some((_, ai)) = lift {
            self.draw_icon(r, t, ai, anchor[0], anchor[1], anchor[2], None);
        }
        if !closing {
            self.hits.extend(hits);
        }
    }

    /// Lancement d'une app : une goutte d'eau jaillit de l'icône et engloutit l'écran.
    fn draw_launch(&mut self, r: &mut Renderer, t: &mut Text) {
        let Some(l) = &self.launching else { return };
        let (rc, key) = (l.rect, l.key.clone());
        let k = ((self.now() - l.t0) / 0.42).clamp(0.0, 1.0);
        let Some(ai) = self.apps.iter().position(|a| a.key == key) else { return };
        let dp = self.dp;
        let e = ease_in_out(k);
        let (cx, cy) = (rc[0] + rc[2] * 0.5, rc[1] + rc[3] * 0.5);
        let far = ((cx.max(self.w - cx)).powi(2) + (cy.max(self.h - cy)).powi(2)).sqrt();
        let rad = lerp(rc[2] * 0.5, far + 40.0 * dp, e);
        r.capture();
        let mut g = Glass::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0, rad, dp);
        g.bezel = lerp(18.0 * dp, 110.0 * dp, e);
        g.refract = lerp(26.0 * dp, 80.0 * dp, e);
        g.frost = lerp(0.15, 1.0, e);
        g.tint = [0.02, 0.02, 0.05, 0.50 * e];
        g.wave = lerp(2.0 * dp, 6.0 * dp, (k * 2.0).min(1.0)) * (1.0 - e * 0.5);
        r.glass(&g);
        let sz = rc[2] * lerp(1.0, 1.9, e);
        r.alpha = 1.0 - ((k - 0.35) / 0.65).clamp(0.0, 1.0);
        self.draw_icon(r, t, ai, cx - sz * 0.5, cy - sz * 0.5, sz, None);
        r.alpha = 1.0;
    }

    /// Notification brève en haut, façon île dynamique.
    fn draw_toast(&mut self, r: &mut Renderer, t: &mut Text) {
        let Some((msg, until)) = self.toast.clone() else { return };
        let dp = self.dp;
        let left = until - self.now();
        let a = (left / 0.3).clamp(0.0, 1.0) * ((2.2 - left) / 0.25).clamp(0.0, 1.0);
        let fs = (14.0 * dp).round();
        let tw = t.measure(&msg, fs, MEDIUM);
        let cw = tw + 44.0 * dp;
        let ch = 42.0 * dp;
        let x = self.w * 0.5 - cw * 0.5;
        let y = self.top + 8.0 * dp - (1.0 - ease_out(a)) * 24.0 * dp;
        r.capture();
        r.alpha = a;
        r.shadow(x, y + 8.0 * dp, cw, ch, ch * 0.5, 18.0 * dp, [0.0, 0.0, 0.0, 0.3]);
        let mut g = Glass::new(x, y, cw, ch, ch * 0.5, dp);
        g.bezel = 14.0 * dp;
        g.refract = 14.0 * dp;
        g.frost = 1.0;
        g.tint = [0.02, 0.02, 0.04, 0.55];
        r.glass(&g);
        t.draw(r, &msg, x + 22.0 * dp, y + ch * 0.5 - fs * 0.62, fs, MEDIUM, WHITE);
        r.alpha = 1.0;
    }
}

impl Ui {
    /// Position actuelle de la bibliothèque (0 = fermée, 1 = ouverte).
    pub fn debug_sheet(&self) -> f32 {
        self.sheet
    }
}
