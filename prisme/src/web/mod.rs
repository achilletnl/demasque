//! Prisme Web : un navigateur à l'interface en verre liquide.
//!
//! Les pages sont affichées par le WebView du système (Chromium, le moteur de
//! Chrome). Tout le reste est ici, en Rust : barre flottante qui réfracte la page
//! (capture de la zone sous la barre), onglets, page d'accueil, saisie d'adresse,
//! suggestions, historique, favoris.
//!
//! Comme le clavier, ce module ne connaît pas Android : il reçoit des événements
//! (page chargée, défilement, touchers, texte) et produit des [`Cmd`].

pub mod url;

#[cfg(target_os = "android")]
pub mod jni;

use crate::render::{Glass, Renderer, Rgba};
use crate::text::{Text, BOLD, LIGHT, MEDIUM};
use crate::ui::{THEMES, WHITE};
use crate::util::{clock, ease_out, ease_out_back, fold, inside, lerp, spring};
use std::path::PathBuf;

/// Capture de la page demandée au système.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Snap {
    /// Bande sous la barre flottante (réfraction en direct).
    Bar,
    /// Toute la page, floutée derrière un menu ou la saisie.
    Full,
    /// Vignette d'un onglet.
    Thumb(i32),
}

impl Snap {
    pub fn code(self) -> i32 {
        match self {
            Snap::Bar => 0,
            Snap::Full => 1,
            Snap::Thumb(id) => 100 + id,
        }
    }
    pub fn from_code(c: i32) -> Snap {
        match c {
            0 => Snap::Bar,
            1 => Snap::Full,
            n => Snap::Thumb(n - 100),
        }
    }
}

/// Ce que le navigateur demande au système.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    NewTab(i32),
    CloseTab(i32),
    /// Affiche l'onglet (-1 : aucun).
    ShowTab(i32),
    Load(i32, String),
    Back(i32),
    Forward(i32),
    Reload(i32),
    Stop(i32),
    Keyboard(bool),
    Share(String, String),
    Snapshot { tag: Snap, rect: [f32; 4], scale: f32 },
    WebVisible(bool),
    Haptic,
    /// Plus rien à revenir en arrière : l'appli passe en arrière-plan.
    Leave,
}

pub struct Tab {
    pub id: i32,
    pub url: String,
    pub title: String,
    pub progress: f32,
    pub can_back: bool,
    pub can_fwd: bool,
    /// Adresse à charger quand l'onglet sera affiché (onglets restaurés).
    pending: Option<String>,
    thumb: Option<glow::Texture>,
}

impl Tab {
    fn blank(&self) -> bool {
        self.url.is_empty() || self.url == "about:blank"
    }
}

struct Visit {
    url: String,
    title: String,
    visits: u32,
    last: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Browse,
    Edit,
    Tabs,
    Menu,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Back,
    Address,
    TabsBtn,
    MenuBtn,
    Collapsed,
    StartSearch,
    Tile(usize),
    Suggest(usize),
    EditClear,
    EditCancel,
    TabCard(usize),
    TabClose(usize),
    TabsNew,
    TabsDone,
    MenuItem(usize),
    MenuBg,
    Bg,
}

#[derive(Clone, Copy, PartialEq)]
enum MenuAction {
    NewTab,
    Reload,
    Forward,
    Favorite,
    Share,
    Theme,
    ClearHistory,
}

/// Sites proposés sur la page d'accueil avant que l'historique ne parle.
const DEFAULT_SITES: [(&str, &str); 8] = [
    ("Google", "https://www.google.com"),
    ("YouTube", "https://m.youtube.com"),
    ("Wikipédia", "https://fr.wikipedia.org"),
    ("Gmail", "https://mail.google.com"),
    ("Maps", "https://maps.google.com"),
    ("Le Monde", "https://www.lemonde.fr"),
    ("Amazon", "https://www.amazon.fr"),
    ("Leboncoin", "https://www.leboncoin.fr"),
];

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn hue_color(s: &str) -> Rgba {
    let h = s.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    let hue = (h % 360) as f32 / 360.0;
    let f = |n: f32| {
        let k = (n + hue * 12.0) % 12.0;
        0.62 - 0.42 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    [f(0.0), f(8.0), f(4.0), 1.0]
}

pub struct Browser {
    pub dp: f32,
    pub w: f32,
    pub h: f32,
    top: f32,
    bottom: f32,
    ime: f32,
    tabs: Vec<Tab>,
    cur: usize,
    next_id: i32,
    mode: Mode,
    mode_t0: f32,
    // Saisie d'adresse.
    text: String,
    composing: String,
    select_all: bool,
    // Barre flottante : 0 = déployée, 1 = repliée.
    bar: f32,
    bar_v: f32,
    bar_target: f32,
    scroll_acc: f32,
    history: Vec<Visit>,
    favorites: Vec<(String, String)>,
    pub theme: usize,
    dir: Option<PathBuf>,
    // Toucher.
    hits: Vec<([f32; 4], Hit)>,
    down: Option<(i32, Hit, f32, f32, f32)>,
    press: f32,
    press_v: f32,
    tabs_scroll: f32,
    tabs_scroll0: f32,
    dragging: bool,
    ripples: Vec<[f32; 4]>,
    // Captures de la page.
    bar_snap: Option<(glow::Texture, [f32; 4])>,
    full_snap: Option<(glow::Texture, [f32; 4])>,
    snap_inflight: Option<f32>,
    /// Encre de la barre : 0 = blanche (page sombre), 1 = foncée (page claire).
    ink: f32,
    ink_target: f32,
    last_snap: f32,
    lively_until: f32,
    wall_for: (usize, i32, i32),
    awake_until: f32,
    /// Textures de vignettes à libérer au prochain dessin.
    trash: Vec<glow::Texture>,
    pub redraw: bool,
    out: Vec<Cmd>,
}

impl Browser {
    pub fn new(dir: Option<PathBuf>, dp: f32) -> Self {
        let mut b = Browser {
            dp,
            w: 1.0,
            h: 1.0,
            top: 24.0 * dp,
            bottom: 16.0 * dp,
            ime: 0.0,
            tabs: vec![],
            cur: 0,
            next_id: 1,
            mode: Mode::Browse,
            mode_t0: 0.0,
            text: String::new(),
            composing: String::new(),
            select_all: false,
            bar: 0.0,
            bar_v: 0.0,
            bar_target: 0.0,
            scroll_acc: 0.0,
            history: vec![],
            favorites: vec![],
            theme: 1,
            dir,
            hits: vec![],
            down: None,
            press: 0.0,
            press_v: 0.0,
            tabs_scroll: 0.0,
            tabs_scroll0: 0.0,
            dragging: false,
            ripples: vec![],
            bar_snap: None,
            full_snap: None,
            snap_inflight: None,
            ink: 0.0,
            ink_target: 0.0,
            last_snap: -10.0,
            lively_until: 0.0,
            wall_for: (usize::MAX, 0, 0),
            awake_until: 0.0,
            trash: vec![],
            redraw: true,
            out: vec![],
        };
        b.load();
        b
    }

    // ------------------------------------------------------------ fichiers

    fn path(&self, name: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(name))
    }

    fn load(&mut self) {
        if let Some(s) = self.path("web.cfg").and_then(|p| std::fs::read_to_string(p).ok()) {
            for l in s.lines() {
                if let Some(v) = l.strip_prefix("theme=") {
                    self.theme = v.parse().unwrap_or(1) % THEMES.len();
                }
            }
        }
        if let Some(s) = self.path("web_historique.txt").and_then(|p| std::fs::read_to_string(p).ok()) {
            for l in s.lines() {
                let f: Vec<&str> = l.splitn(4, '\t').collect();
                if f.len() == 4 {
                    self.history.push(Visit {
                        visits: f[0].parse().unwrap_or(1),
                        last: f[1].parse().unwrap_or(0),
                        url: f[2].to_string(),
                        title: f[3].to_string(),
                    });
                }
            }
        }
        if let Some(s) = self.path("web_favoris.txt").and_then(|p| std::fs::read_to_string(p).ok()) {
            self.favorites = s.lines().filter_map(|l| l.split_once('\t')).map(|(t, u)| (t.into(), u.into())).collect();
        }
        let mut cur = 0;
        let mut urls = vec![];
        if let Some(s) = self.path("web_onglets.txt").and_then(|p| std::fs::read_to_string(p).ok()) {
            for l in s.lines() {
                match l.strip_prefix("cur=") {
                    Some(v) => cur = v.parse().unwrap_or(0),
                    None => urls.push(l.to_string()),
                }
            }
        }
        if urls.is_empty() {
            urls.push(String::new());
        }
        for u in urls {
            let id = self.add_tab();
            let t = self.tabs.last_mut().unwrap();
            t.pending = (!u.is_empty()).then(|| u.clone());
            t.url = u;
            let _ = id;
        }
        self.cur = cur.min(self.tabs.len() - 1);
        self.show_current();
    }

    fn save(&self) {
        let write = |name: &str, s: String| {
            if let Some(p) = self.path(name) {
                let tmp = p.with_extension("tmp");
                if std::fs::write(&tmp, s).is_ok() {
                    let _ = std::fs::rename(tmp, p);
                }
            }
        };
        write("web.cfg", format!("theme={}\n", self.theme));
        let mut tabs = format!("cur={}\n", self.cur);
        for t in &self.tabs {
            tabs += &format!("{}\n", t.url.replace('\n', ""));
        }
        write("web_onglets.txt", tabs);
        let clean = |s: &str| s.replace(['\t', '\n'], " ");
        let hist: String = self
            .history
            .iter()
            .map(|v| format!("{}\t{}\t{}\t{}\n", v.visits, v.last, clean(&v.url), clean(&v.title)))
            .collect();
        write("web_historique.txt", hist);
        let favs: String = self.favorites.iter().map(|(t, u)| format!("{}\t{}\n", clean(t), clean(u))).collect();
        write("web_favoris.txt", favs);
    }

    // ------------------------------------------------------------ onglets

    fn add_tab(&mut self) -> i32 {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(Tab {
            id,
            url: String::new(),
            title: String::new(),
            progress: 1.0,
            can_back: false,
            can_fwd: false,
            pending: None,
            thumb: None,
        });
        self.out.push(Cmd::NewTab(id));
        id
    }

    fn tab_mut(&mut self, id: i32) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    fn current(&self) -> &Tab {
        &self.tabs[self.cur]
    }

    /// Vrai si une page (et non la page d'accueil Prisme) est affichée.
    fn page_shown(&self) -> bool {
        !self.current().blank()
    }

    fn show_current(&mut self) {
        let id = self.current().id;
        if let Some(u) = self.tabs[self.cur].pending.take() {
            self.out.push(Cmd::Load(id, u));
        }
        self.out.push(Cmd::ShowTab(id));
        self.sync_web_visible();
        self.bar_target = 0.0;
        self.bar_snap = None;
        self.request_snap_soon();
        self.save();
    }

    fn sync_web_visible(&mut self) {
        let vis = self.page_shown() && self.mode != Mode::Tabs;
        self.out.push(Cmd::WebVisible(vis));
    }

    fn new_tab(&mut self, url: Option<String>) {
        self.add_tab();
        self.cur = self.tabs.len() - 1;
        if let Some(u) = url {
            self.tabs[self.cur].pending = Some(u.clone());
            self.tabs[self.cur].url = u;
        }
        self.show_current();
    }

    fn close_tab(&mut self, i: usize) {
        let t = self.tabs.remove(i);
        self.trash.extend(t.thumb);
        self.out.push(Cmd::CloseTab(t.id));
        if self.tabs.is_empty() {
            self.add_tab();
        }
        if self.cur >= i && self.cur > 0 {
            self.cur -= 1;
        }
        self.cur = self.cur.min(self.tabs.len() - 1);
        self.show_current();
    }

    pub fn navigate(&mut self, input: &str) {
        let u = url::resolve(input);
        if u.is_empty() {
            return;
        }
        let id = self.current().id;
        self.tabs[self.cur].url = u.clone();
        self.tabs[self.cur].progress = 0.05;
        self.out.push(Cmd::Load(id, u));
        self.set_mode(Mode::Browse);
        self.sync_web_visible();
        self.save();
    }

    /// Ouverture d'un lien venu d'une autre appli.
    pub fn open_url(&mut self, u: &str) {
        if self.current().blank() {
            self.navigate(u);
        } else {
            self.new_tab(Some(u.to_string()));
            self.set_mode(Mode::Browse);
        }
    }

    // ------------------------------------------------------------ événements de page

    pub fn page_started(&mut self, id: i32, u: &str) {
        if let Some(t) = self.tab_mut(id) {
            t.url = u.to_string();
            t.progress = t.progress.min(0.1);
        }
        self.lively();
    }

    pub fn page_finished(&mut self, id: i32, u: &str, title: &str) {
        if let Some(t) = self.tab_mut(id) {
            t.url = u.to_string();
            t.progress = 1.0;
            if !title.is_empty() {
                t.title = title.to_string();
            }
        }
        if !u.is_empty() && u.starts_with("http") {
            let title = if title.is_empty() { url::host(u) } else { title.to_string() };
            match self.history.iter_mut().find(|v| v.url == u) {
                Some(v) => {
                    v.visits += 1;
                    v.last = now_secs();
                    v.title = title;
                }
                None => self.history.push(Visit { url: u.to_string(), title, visits: 1, last: now_secs() }),
            }
            if self.history.len() > 600 {
                self.history.sort_by_key(|v| std::cmp::Reverse((v.last, v.visits)));
                self.history.truncate(500);
            }
            self.save();
        }
        self.lively();
    }

    pub fn url_changed(&mut self, id: i32, u: &str, can_back: bool, can_fwd: bool) {
        if let Some(t) = self.tab_mut(id) {
            t.url = u.to_string();
            t.can_back = can_back;
            t.can_fwd = can_fwd;
        }
        self.redraw = true;
    }

    pub fn progress(&mut self, id: i32, p: f32) {
        if let Some(t) = self.tab_mut(id) {
            t.progress = (p / 100.0).clamp(0.0, 1.0);
        }
        self.lively();
    }

    pub fn title(&mut self, id: i32, title: &str) {
        if let Some(t) = self.tab_mut(id) {
            t.title = title.to_string();
        }
        self.redraw = true;
    }

    /// La page a défilé de `dy` px : la barre se replie en descendant.
    pub fn scrolled(&mut self, id: i32, dy: f32) {
        if self.current().id != id || self.mode != Mode::Browse {
            return;
        }
        if dy.signum() != self.scroll_acc.signum() {
            self.scroll_acc = 0.0;
        }
        self.scroll_acc += dy;
        let th = 18.0 * self.dp;
        if self.scroll_acc > th {
            self.bar_target = 1.0;
        } else if self.scroll_acc < -th {
            self.bar_target = 0.0;
        }
        self.lively();
    }

    pub fn set_metrics(&mut self, w: f32, h: f32, dp: f32) {
        if (w - self.w).abs() > 0.5 || (h - self.h).abs() > 0.5 {
            self.bar_snap = None;
            self.full_snap = None;
        }
        self.w = w.max(1.0);
        self.h = h.max(1.0);
        self.dp = dp;
        self.redraw = true;
    }

    pub fn set_insets(&mut self, top: f32, bottom: f32, ime: f32) {
        self.top = top.max(0.0);
        self.bottom = bottom.max(8.0 * self.dp);
        let was = self.ime;
        self.ime = ime.max(0.0);
        if was > 0.0 && self.ime == 0.0 && self.mode == Mode::Edit {
            // Clavier fermé par l'utilisateur : on quitte la saisie.
            self.set_mode(Mode::Browse);
        }
        self.wake(0.6);
    }

    /// Une capture de la page est prête (texture déjà envoyée au GPU).
    pub fn on_snapshot(&mut self, r: &mut Renderer, tag: Snap, rgba: &[u8], w: i32, h: i32, rect: [f32; 4]) {
        self.snap_inflight = None;
        match tag {
            Snap::Bar => {
                let tex = r.upload_texture(self.bar_snap.map(|s| s.0), w, h, rgba);
                self.bar_snap = Some((tex, rect));
                // Luminance moyenne derrière la barre (hystérésis pour éviter le clignotement).
                let (mut sum, mut n) = (0.0f32, 0u32);
                for px in rgba.chunks_exact(4).step_by(7) {
                    sum += 0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32;
                    n += 1;
                }
                let lum = sum / n.max(1) as f32 / 255.0;
                if lum > 0.62 {
                    self.ink_target = 1.0;
                } else if lum < 0.48 {
                    self.ink_target = 0.0;
                }
            }
            Snap::Full => {
                let tex = r.upload_texture(self.full_snap.map(|s| s.0), w, h, rgba);
                self.full_snap = Some((tex, rect));
            }
            Snap::Thumb(id) => {
                let old = self.tab_mut(id).and_then(|t| t.thumb);
                let tex = r.upload_texture(old, w, h, rgba);
                if let Some(t) = self.tab_mut(id) {
                    t.thumb = Some(tex);
                }
            }
        }
        self.redraw = true;
    }

    pub fn snapshot_failed(&mut self) {
        self.snap_inflight = None;
    }

    // ------------------------------------------------------------ boucle

    /// Nouvelle surface : tout redessiner (y compris le fond d'écran).
    pub fn redraw_all(&mut self) {
        self.wall_for = (usize::MAX, 0, 0);
        self.wake(0.3);
    }

    fn wake(&mut self, s: f32) {
        self.awake_until = self.awake_until.max(clock() + s);
        self.redraw = true;
    }

    /// La page bouge (chargement, défilement) : captures plus fréquentes.
    fn lively(&mut self) {
        self.lively_until = clock() + 0.8;
        self.redraw = true;
    }

    fn request_snap_soon(&mut self) {
        self.last_snap = -10.0;
    }

    fn snap(&mut self, tag: Snap) {
        let (w, h) = (self.w, self.h);
        let (rect, scale) = match tag {
            Snap::Bar => {
                let zone = self.bottom + 110.0 * self.dp;
                ([0.0, h - zone, w, zone], 0.5)
            }
            Snap::Full => ([0.0, 0.0, w, h], 0.25),
            Snap::Thumb(_) => ([0.0, self.top, w, h - self.top], 0.3),
        };
        self.snap_inflight = Some(clock());
        self.last_snap = clock();
        self.out.push(Cmd::Snapshot { tag, rect, scale });
    }

    pub fn take_cmds(&mut self) -> Vec<Cmd> {
        std::mem::take(&mut self.out)
    }

    pub fn needs_frame(&self) -> bool {
        let now = clock();
        self.redraw
            || self.down.is_some()
            || now < self.awake_until
            || (self.bar - self.bar_target).abs() > 0.002
            || self.bar_v.abs() > 0.01
            || self.press.abs() > 0.003
            || self.mode == Mode::Edit && self.ime > 0.0
            || !self.ripples.is_empty()
    }

    pub fn update(&mut self, dt: f32) {
        let now = clock();
        let dt = dt.clamp(0.0, 0.05);
        spring(&mut self.bar, &mut self.bar_v, self.bar_target, 260.0, 0.78, dt);
        let ink_goal = if self.page_shown() && self.mode == Mode::Browse { self.ink_target } else { 0.0 };
        if (self.ink - ink_goal).abs() > 0.002 {
            self.ink += (ink_goal - self.ink) * (dt * 8.0).min(1.0);
            self.redraw = true;
        } else {
            self.ink = ink_goal;
        }
        let pressing = self.down.is_some_and(|d| !self.dragging && d.1 != Hit::Bg);
        spring(&mut self.press, &mut self.press_v, if pressing { 1.0 } else { 0.0 }, 420.0, 0.45, dt);
        self.ripples.retain(|r| now - r[2] < 2.0);
        if self.snap_inflight.is_some_and(|t| now - t > 1.0) {
            self.snap_inflight = None;
        }
        // Capture de la bande sous la barre : souvent quand la page bouge, rarement sinon.
        if self.mode == Mode::Browse && self.page_shown() && self.snap_inflight.is_none() {
            let every = if now < self.lively_until || self.current().progress < 1.0 { 1.0 / 30.0 } else { 0.7 };
            if now - self.last_snap > every {
                self.snap(Snap::Bar);
            }
        }
    }

    // ------------------------------------------------------------ modes

    fn set_mode(&mut self, m: Mode) {
        if self.mode == m {
            return;
        }
        let was = self.mode;
        self.mode = m;
        self.mode_t0 = clock();
        match m {
            Mode::Edit => {
                let cur = self.current();
                self.text = url::google_query(&cur.url).unwrap_or_else(|| if cur.blank() { String::new() } else { cur.url.clone() });
                self.composing.clear();
                self.select_all = !self.text.is_empty();
                if self.page_shown() {
                    self.snap(Snap::Full);
                }
                self.out.push(Cmd::Keyboard(true));
            }
            Mode::Menu => {
                if self.page_shown() {
                    self.snap(Snap::Full);
                }
            }
            Mode::Tabs => {
                if self.page_shown() {
                    let id = self.current().id;
                    self.snap(Snap::Thumb(id));
                }
                self.tabs_scroll = 0.0;
            }
            Mode::Browse => {
                self.request_snap_soon();
            }
        }
        if was == Mode::Edit {
            self.composing.clear();
            self.out.push(Cmd::Keyboard(false));
        }
        self.sync_web_visible();
        self.wake(0.8);
    }

    /// Bouton « retour » / geste retour. Faux = le système peut quitter l'appli.
    pub fn back(&mut self) -> bool {
        match self.mode {
            Mode::Edit | Mode::Menu | Mode::Tabs => {
                self.set_mode(Mode::Browse);
                true
            }
            Mode::Browse => {
                let t = self.current();
                if t.can_back {
                    self.out.push(Cmd::Back(t.id));
                    true
                } else if !t.blank() {
                    // Début de l'historique de l'onglet : retour à la page d'accueil Prisme.
                    self.tabs[self.cur].url.clear();
                    self.tabs[self.cur].title.clear();
                    self.sync_web_visible();
                    self.save();
                    self.wake(0.5);
                    true
                } else {
                    self.out.push(Cmd::Leave);
                    true
                }
            }
        }
    }

    // ------------------------------------------------------------ saisie de texte

    fn take_selection(&mut self) {
        if self.select_all {
            self.text.clear();
            self.select_all = false;
        }
    }

    pub fn text_commit(&mut self, s: &str) {
        if self.mode != Mode::Edit {
            return;
        }
        self.take_selection();
        self.composing.clear();
        self.text.push_str(s);
        self.wake(0.3);
    }

    pub fn text_composing(&mut self, s: &str) {
        if self.mode != Mode::Edit {
            return;
        }
        self.take_selection();
        self.composing = s.to_string();
        self.wake(0.3);
    }

    pub fn text_finish_composing(&mut self) {
        let c = std::mem::take(&mut self.composing);
        self.text.push_str(&c);
    }

    pub fn text_delete(&mut self, n: usize) {
        if self.mode != Mode::Edit {
            return;
        }
        if self.select_all {
            self.take_selection();
            return;
        }
        if !self.composing.is_empty() {
            self.composing.clear();
            return;
        }
        for _ in 0..n.max(1) {
            self.text.pop();
        }
        self.wake(0.3);
    }

    pub fn text_enter(&mut self) {
        if self.mode != Mode::Edit {
            return;
        }
        self.text_finish_composing();
        let q = self.text.clone();
        self.navigate(&q);
    }

    pub fn text_before(&self) -> String {
        if self.select_all {
            return String::new();
        }
        format!("{}{}", self.text, self.composing)
    }

    fn typed(&self) -> String {
        format!("{}{}", self.text, self.composing)
    }

    /// Suggestions : (titre, adresse) dans l'historique et les favoris.
    fn suggestions(&self) -> Vec<(String, String)> {
        let q = fold(self.typed().trim());
        let mut out: Vec<(String, String)> = vec![];
        if q.is_empty() {
            return out;
        }
        let mut cands: Vec<(u32, &str, &str)> = self
            .favorites
            .iter()
            .map(|(t, u)| (1000, t.as_str(), u.as_str()))
            .chain(self.history.iter().map(|v| (v.visits, v.title.as_str(), v.url.as_str())))
            .filter(|(_, t, u)| fold(t).contains(&q) || fold(&url::host(u)).contains(&q))
            .collect();
        cands.sort_by_key(|c| std::cmp::Reverse(c.0));
        for (_, t, u) in cands {
            if out.len() >= 4 {
                break;
            }
            if !out.iter().any(|(_, x)| x == u) {
                out.push((t.to_string(), u.to_string()));
            }
        }
        out
    }

    fn start_tiles(&self) -> Vec<(String, String)> {
        let mut tiles: Vec<(String, String)> = self.favorites.clone();
        let mut hist: Vec<&Visit> = self.history.iter().filter(|v| v.visits >= 2).collect();
        hist.sort_by_key(|v| std::cmp::Reverse(v.visits));
        for v in hist {
            if tiles.len() >= 8 {
                break;
            }
            let h = url::host(&v.url);
            if !tiles.iter().any(|(_, u)| url::host(u) == h) {
                let root = v.url.split_once("://").map_or(v.url.clone(), |(s, r)| {
                    format!("{s}://{}", r.split('/').next().unwrap_or(r))
                });
                let name = h.split('.').next().unwrap_or(&h).to_string();
                let name = name[..1].to_uppercase() + &name[1..];
                tiles.push((name, root));
            }
        }
        for (t, u) in DEFAULT_SITES {
            if tiles.len() >= 8 {
                break;
            }
            if !tiles.iter().any(|(_, x)| url::host(x) == url::host(u)) {
                tiles.push((t.into(), u.into()));
            }
        }
        tiles.truncate(8);
        tiles
    }

    fn menu_items(&self) -> Vec<(String, MenuAction)> {
        let t = self.current();
        let fav = self.favorites.iter().any(|(_, u)| *u == t.url);
        let mut v = vec![("Nouvel onglet".to_string(), MenuAction::NewTab)];
        if !t.blank() {
            let reload = if t.progress < 1.0 { "Arrêter" } else { "Actualiser" };
            v.push((reload.into(), MenuAction::Reload));
        }
        if t.can_fwd {
            v.push(("Page suivante".into(), MenuAction::Forward));
        }
        if !t.blank() {
            let f = if fav { "Retirer des favoris" } else { "Ajouter aux favoris" };
            v.push((f.into(), MenuAction::Favorite));
            v.push(("Partager".into(), MenuAction::Share));
        }
        v.push((format!("Thème : {}", THEMES[(self.theme + 1) % THEMES.len()].0), MenuAction::Theme));
        v.push(("Effacer l'historique".into(), MenuAction::ClearHistory));
        v
    }

    fn menu_action(&mut self, a: MenuAction) {
        let (id, u, title) = {
            let t = self.current();
            (t.id, t.url.clone(), t.title.clone())
        };
        self.set_mode(Mode::Browse);
        match a {
            MenuAction::NewTab => {
                self.new_tab(None);
                self.set_mode(Mode::Edit);
            }
            MenuAction::Reload => {
                if self.current().progress < 1.0 {
                    self.out.push(Cmd::Stop(id));
                } else {
                    self.out.push(Cmd::Reload(id));
                }
            }
            MenuAction::Forward => self.out.push(Cmd::Forward(id)),
            MenuAction::Favorite => {
                if let Some(i) = self.favorites.iter().position(|(_, x)| *x == u) {
                    self.favorites.remove(i);
                } else {
                    let name = if title.is_empty() { url::host(&u) } else { title };
                    self.favorites.insert(0, (name, u));
                }
                self.save();
            }
            MenuAction::Share => self.out.push(Cmd::Share(u, title)),
            MenuAction::Theme => {
                self.theme = (self.theme + 1) % THEMES.len();
                self.ripples.push([self.w * 0.5, self.h * 0.5, clock(), 2.0]);
                self.save();
            }
            MenuAction::ClearHistory => {
                self.history.clear();
                self.save();
            }
        }
    }

    // ------------------------------------------------------------ toucher

    /// Vrai si le toucher en (x, y) est pour l'interface (sinon il va à la page).
    pub fn wants_touch(&self, x: f32, y: f32) -> bool {
        if self.mode != Mode::Browse || !self.page_shown() {
            return true;
        }
        self.hits.iter().any(|(r, h)| *h != Hit::Bg && inside(r, x, y))
    }

    fn hit(&self, x: f32, y: f32) -> Hit {
        self.hits.iter().rev().find(|(r, _)| inside(r, x, y)).map_or(Hit::Bg, |(_, h)| *h)
    }

    pub fn touch_down(&mut self, id: i32, x: f32, y: f32) {
        let h = self.hit(x, y);
        self.down = Some((id, h, x, y, clock()));
        self.dragging = false;
        self.tabs_scroll0 = self.tabs_scroll;
        if self.ripples.len() >= 6 {
            self.ripples.remove(0);
        }
        self.ripples.push([x, y, clock(), 0.6]);
        self.wake(0.5);
    }

    pub fn touch_move(&mut self, id: i32, x: f32, y: f32) {
        let Some((did, _, x0, y0, _)) = self.down else { return };
        if did != id {
            return;
        }
        if (x - x0).hypot(y - y0) > 10.0 * self.dp {
            self.dragging = true;
        }
        if self.dragging && self.mode == Mode::Tabs {
            self.tabs_scroll = (self.tabs_scroll0 - (y - y0)).max(0.0);
        }
        self.redraw = true;
    }

    pub fn touch_up(&mut self, id: i32, x: f32, y: f32) {
        let Some((did, h, _, _, _)) = self.down.take() else { return };
        if did != id {
            return;
        }
        self.wake(0.6);
        if self.dragging || self.hit(x, y) != h {
            return;
        }
        self.out.push(Cmd::Haptic);
        self.tap(h);
    }

    pub fn touch_cancel(&mut self) {
        self.down = None;
    }

    fn tap(&mut self, h: Hit) {
        let id = self.current().id;
        match h {
            Hit::Back => {
                if self.current().can_back {
                    self.out.push(Cmd::Back(id));
                } else {
                    self.back();
                }
            }
            Hit::Address | Hit::StartSearch => self.set_mode(Mode::Edit),
            Hit::Collapsed => self.bar_target = 0.0,
            Hit::TabsBtn => self.set_mode(Mode::Tabs),
            Hit::MenuBtn => self.set_mode(Mode::Menu),
            Hit::Tile(i) => {
                if let Some((_, u)) = self.start_tiles().get(i).cloned() {
                    self.navigate(&u);
                }
            }
            Hit::Suggest(i) => {
                let s = self.suggestions();
                match s.get(i) {
                    Some((_, u)) => {
                        let u = u.clone();
                        self.navigate(&u);
                    }
                    None => {
                        let q = self.typed();
                        self.navigate(&format!("https://www.google.com/search?q={}", url::encode(q.trim())));
                    }
                }
            }
            Hit::EditClear => {
                self.text.clear();
                self.composing.clear();
                self.select_all = false;
            }
            Hit::EditCancel | Hit::MenuBg | Hit::TabsDone => self.set_mode(Mode::Browse),
            Hit::TabCard(i) => {
                self.cur = i;
                self.mode = Mode::Browse;
                self.mode_t0 = clock();
                self.show_current();
            }
            Hit::TabClose(i) => self.close_tab(i),
            Hit::TabsNew => {
                self.mode = Mode::Browse;
                self.new_tab(None);
                self.set_mode(Mode::Edit);
            }
            Hit::MenuItem(i) => {
                if let Some(a) = self.menu_items().get(i).map(|(_, a)| *a) {
                    self.menu_action(a);
                }
            }
            Hit::Bg => {}
        }
    }

    // ------------------------------------------------------------ dessin

    fn pressed(&self, h: Hit) -> f32 {
        match self.down {
            Some((_, d, ..)) if d == h && !self.dragging => self.press.max(0.0),
            _ => 0.0,
        }
    }

    fn glass_button(&self, r: &mut Renderer, rc: [f32; 4], rad: f32, h: Hit, tint: Rgba) -> f32 {
        let dp = self.dp;
        let p = self.pressed(h);
        let g0 = 1.0 + 0.08 * p;
        let (w, hh) = (rc[2] * g0, rc[3] * g0);
        let (x, y) = (rc[0] + (rc[2] - w) * 0.5, rc[1] + (rc[3] - hh) * 0.5);
        r.shadow(x, y + 6.0 * dp, w, hh, rad * g0, 16.0 * dp, [0.0, 0.0, 0.0, 0.22]);
        let mut g = Glass::new(x, y, w, hh, rad * g0, dp);
        g.bezel = (rad * 0.8).min(20.0 * dp);
        g.refract = 18.0 * dp + 10.0 * dp * p;
        g.frost = 0.55;
        g.wave = 1.6 * dp;
        g.tint = [tint[0], tint[1], tint[2], tint[3] + 0.08 * p];
        r.glass(&g);
        p
    }

    pub fn draw(&mut self, r: &mut Renderer, t: &mut Text) {
        self.redraw = false;
        for tex in self.trash.drain(..) {
            r.delete_texture(tex);
        }
        self.hits.clear();
        let dp = self.dp;
        let now = clock();
        let colors = THEMES[self.theme % THEMES.len()].1;
        r.dp = dp;
        r.time = now;
        r.tilt = [0.0; 2];
        r.parallax = [0.0; 2];
        r.wave_gain = 1.0;
        let th = 0.6 + 0.15 * (now * 0.3).sin();
        r.light_dir = [-th.sin(), th.cos()];
        r.ripples = [[0.0; 4]; 6];
        for (i, rp) in self.ripples.iter().enumerate().take(6) {
            r.ripples[i] = [rp[0], rp[1], now - rp[2], rp[3]];
        }
        let page = self.page_shown() && self.mode != Mode::Tabs;
        if page {
            // Calque transparent au-dessus de la page.
            let full = matches!(self.mode, Mode::Edit | Mode::Menu);
            r.backdrop = if full { self.full_snap.or(self.bar_snap) } else { self.bar_snap };
            r.begin_overlay();
        } else {
            r.backdrop = None;
            let key = (self.theme, self.w as i32, self.h as i32);
            if self.wall_for != key {
                self.wall_for = key;
                r.render_wallpaper(6.0, &colors);
            }
            r.begin_frame(if self.mode == Mode::Tabs { 0.45 } else { 0.9 });
        }
        match self.mode {
            Mode::Tabs => self.draw_tabs(r, t, colors[4]),
            _ => {
                if !self.page_shown() {
                    self.draw_start(r, t);
                }
                self.draw_bar(r, t, colors[4]);
                if self.mode == Mode::Edit {
                    self.draw_edit(r, t, colors[4]);
                }
                if self.mode == Mode::Menu {
                    self.draw_menu(r, t);
                }
            }
        }
        r.end_frame();
        r.backdrop = None;
    }

    fn draw_start(&mut self, r: &mut Renderer, t: &mut Text) {
        let dp = self.dp;
        let (w, h) = (self.w, self.h);
        let now = clock();
        let appear = |d: f32| ease_out_back(((now - self.mode_t0 - d) / 0.5).clamp(0.0, 1.0));
        let mut y = self.top + h * 0.12;
        t.draw_shadowed(r, "Prisme Web", w * 0.5, y, (38.0 * dp).round(), BOLD, WHITE, dp);
        y += 74.0 * dp;
        // Champ de recherche en verre.
        let fh = 56.0 * dp;
        let rc = [20.0 * dp, y, w - 40.0 * dp, fh];
        r.capture();
        self.glass_button(r, rc, fh * 0.5, Hit::StartSearch, [1.0, 1.0, 1.0, 0.12]);
        self.magnifier(r, rc[0] + 22.0 * dp, y + fh * 0.5 - 8.0 * dp, WHITE);
        let fs = (16.0 * dp).round();
        t.draw(r, "Rechercher ou saisir une adresse", rc[0] + 52.0 * dp, y + fh * 0.5 - fs * 0.64, fs, MEDIUM, [1.0, 1.0, 1.0, 0.85]);
        self.hits.push((rc, Hit::StartSearch));
        y += fh + 34.0 * dp;
        // Favoris et sites fréquents.
        t.draw(r, "Favoris", 24.0 * dp, y, (17.0 * dp).round(), BOLD, WHITE);
        y += 34.0 * dp;
        let tiles = self.start_tiles();
        let cw = (w - 24.0 * dp) / 4.0;
        let isz = 58.0 * dp;
        r.capture();
        for (i, (title, u)) in tiles.iter().enumerate() {
            let (row, col) = (i / 4, i % 4);
            let x = 12.0 * dp + col as f32 * cw;
            let yy = y + row as f32 * 104.0 * dp;
            let a = appear(0.05 + i as f32 * 0.03);
            let s = isz * (0.6 + 0.4 * a);
            let ix = x + cw * 0.5 - s * 0.5;
            let iy = yy + (isz - s) * 0.5;
            r.alpha = a.min(1.0);
            self.glass_button(r, [ix, iy, s, s], s * 0.3, Hit::Tile(i), [1.0, 1.0, 1.0, 0.10]);
            let c = hue_color(&url::host(u));
            let d = s * 0.56;
            r.rect(ix + (s - d) * 0.5, iy + (s - d) * 0.5, d, d, d * 0.5, c);
            let letter = title.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            let lf = (d * 0.5).round();
            t.draw_centered(r, &letter, ix + s * 0.5, iy + s * 0.5 - lf * 0.66, lf, BOLD, WHITE);
            let lfs = (12.0 * dp).round();
            let label = t.ellipsize(title, lfs, MEDIUM, cw - 8.0 * dp);
            t.draw_shadowed(r, &label, x + cw * 0.5, yy + isz + 8.0 * dp, lfs, MEDIUM, WHITE, dp);
            r.alpha = 1.0;
            self.hits.push(([x, yy, cw, isz + 30.0 * dp], Hit::Tile(i)));
        }
    }

    /// Barre flottante : déployée (retour, adresse, onglets, menu) ou repliée
    /// (petite capsule avec le domaine) quand on descend dans la page.
    fn draw_bar(&mut self, r: &mut Renderer, t: &mut Text, accent: [f32; 3]) {
        let dp = self.dp;
        let (w, h) = (self.w, self.h);
        let k = self.bar.clamp(0.0, 1.2);
        let e = ease_out(k.min(1.0));
        let bh = lerp(54.0 * dp, 36.0 * dp, e);
        let by = h - self.bottom - lerp(14.0, 8.0, e) * dp - bh;
        let btn = 54.0 * dp;
        let gap = 8.0 * dp;
        let side = 12.0 * dp;
        let cap_x0 = side + btn + gap;
        let cap_x1 = w - side - 2.0 * btn - 2.0 * gap;
        let small_w = 190.0 * dp;
        let (cx0, cx1) = (lerp(cap_x0, w * 0.5 - small_w * 0.5, e), lerp(cap_x1, w * 0.5 + small_w * 0.5, e));
        let cap = [cx0, by, cx1 - cx0, bh];
        let tab = self.current();
        let (u, progress, can_back, n_tabs) = (tab.url.clone(), tab.progress, tab.can_back, self.tabs.len());
        let ink = lerp_rgba(WHITE, [0.07, 0.07, 0.09, 1.0], self.ink);
        let ink_dim = [ink[0], ink[1], ink[2], 0.8];
        // Sur une page claire, le verre se teinte de blanc laiteux (comme iOS).
        let tint = [1.0, 1.0, 1.0, lerp(0.10, 0.42, self.ink)];
        r.capture();
        // Boutons ronds : ils rentrent dans la capsule comme des gouttes absorbées.
        let bs = btn * (1.0 - e);
        if bs > 2.0 * dp {
            let alpha = 1.0 - e;
            r.alpha = alpha;
            let y = by + bh * 0.5 - bs * 0.5;
            let back = [lerp(side, cx0, e), y, bs, bs];
            let tabs = [lerp(w - side - 2.0 * btn - gap, cx1 - bs, e), y, bs, bs];
            let menu = [lerp(w - side - btn, cx1 - bs, e), y, bs, bs];
            for (rc, hit) in [(back, Hit::Back), (tabs, Hit::TabsBtn), (menu, Hit::MenuBtn)] {
                self.glass_button(r, rc, rc[2] * 0.5, hit, tint);
                if e < 0.3 {
                    self.hits.push((rc, hit));
                }
            }
            let c = [ink[0], ink[1], ink[2], if can_back || !self.current().blank() { 1.0 } else { 0.4 }];
            let (bx, bcy) = (back[0] + bs * 0.5, back[1] + bs * 0.5);
            let s = 7.0 * dp * (1.0 - e);
            r.line(bx + s * 0.4, bcy - s, bx - s * 0.6, bcy, 2.6 * dp, c);
            r.line(bx - s * 0.6, bcy, bx + s * 0.4, bcy + s, 2.6 * dp, c);
            // Onglets : carré arrondi + nombre.
            let (tx, ty) = (tabs[0] + bs * 0.5, tabs[1] + bs * 0.5);
            let q = 19.0 * dp * (1.0 - e);
            r.stroke(tx - q * 0.5, ty - q * 0.5, q, q, 5.0 * dp, 2.0 * dp, ink);
            let fs = (12.0 * dp * (1.0 - e)).round().max(1.0);
            t.draw_centered(r, &n_tabs.min(99).to_string(), tx, ty - fs * 0.66, fs, BOLD, ink);
            // Menu : trois points.
            let (mx, my) = (menu[0] + bs * 0.5, menu[1] + bs * 0.5);
            for i in -1..=1 {
                let d = 4.6 * dp * (1.0 - e);
                r.rect(mx + i as f32 * 7.0 * dp * (1.0 - e) - d * 0.5, my - d * 0.5, d, d, d * 0.5, ink);
            }
            r.alpha = 1.0;
        }
        // Capsule d'adresse.
        let hit = if e > 0.5 { Hit::Collapsed } else { Hit::Address };
        self.glass_button(r, cap, bh * 0.5, hit, tint);
        self.hits.push((cap, hit));
        let label = if u.is_empty() { "Rechercher ou saisir une adresse".to_string() } else { url::google_query(&u).unwrap_or_else(|| url::host(&u)) };
        let fs = (lerp(15.0, 13.0, e) * dp).round();
        let label = t.ellipsize(&label, fs, MEDIUM, cap[2] - 36.0 * dp);
        let secure = u.starts_with("https://");
        let tw = t.measure(&label, fs, MEDIUM);
        let lx = cap[0] + cap[2] * 0.5 - tw * 0.5;
        if secure && e < 0.5 {
            // Petit cadenas.
            let (px, py) = (lx - 14.0 * dp, by + bh * 0.5);
            r.rect(px - 5.0 * dp, py - 2.0 * dp, 10.0 * dp, 8.0 * dp, 2.0 * dp, ink_dim);
            r.stroke(px - 3.5 * dp, py - 8.0 * dp, 7.0 * dp, 9.0 * dp, 3.5 * dp, 1.6 * dp, ink_dim);
        }
        t.draw(r, &label, lx, by + bh * 0.5 - fs * 0.64, fs, MEDIUM, ink);
        // Progression : un filet de lumière en bas de la capsule.
        if progress < 0.999 && !u.is_empty() {
            let pw = (cap[2] - bh) * progress.max(0.05);
            r.rect(cap[0] + bh * 0.5, cap[1] + cap[3] - 4.0 * dp, pw, 2.5 * dp, 1.25 * dp, [accent[0], accent[1], accent[2], 0.95]);
        }
    }

    fn draw_edit(&mut self, r: &mut Renderer, t: &mut Text, accent: [f32; 3]) {
        let dp = self.dp;
        let (w, h) = (self.w, self.h);
        let now = clock();
        let a = ease_out(((now - self.mode_t0) / 0.3).clamp(0.0, 1.0));
        // Le fond se floute entièrement.
        r.capture();
        let mut bg = Glass::new(0.0, 0.0, w, h, 0.0, dp);
        bg.bezel = 1.0;
        bg.refract = 0.0;
        bg.frost = 1.0;
        bg.light = 0.0;
        bg.tint = [0.02, 0.02, 0.05, 0.42];
        bg.alpha = a;
        r.glass(&bg);
        self.hits.push(([0.0, 0.0, w, h], Hit::EditCancel));
        // Champ au-dessus du clavier.
        let fh = 52.0 * dp;
        let bottom = self.bottom.max(self.ime);
        let fy = h - bottom - 12.0 * dp - fh;
        let cancel_w = 92.0 * dp;
        let field = [12.0 * dp, fy, w - 24.0 * dp - cancel_w - 8.0 * dp, fh];
        let e = ease_out_back(((now - self.mode_t0) / 0.45).clamp(0.0, 1.0));
        r.capture();
        let mut g = Glass::new(field[0], field[1], field[2] * lerp(0.7, 1.0, e), fh, fh * 0.5, dp);
        g.bezel = 20.0 * dp;
        g.refract = 20.0 * dp;
        g.frost = 0.6;
        g.wave = 2.0 * dp;
        g.tint = [1.0, 1.0, 1.0, 0.14];
        r.glass(&g);
        self.hits.push((field, Hit::Bg));
        let cancel = [w - 12.0 * dp - cancel_w, fy, cancel_w, fh];
        self.glass_button(r, cancel, fh * 0.5, Hit::EditCancel, [1.0, 1.0, 1.0, 0.10]);
        let fs = (15.0 * dp).round();
        t.draw_centered(r, "Annuler", cancel[0] + cancel_w * 0.5, fy + fh * 0.5 - fs * 0.64, fs, MEDIUM, WHITE);
        self.hits.push((cancel, Hit::EditCancel));
        // Texte (sélection complète = surlignage), curseur.
        let fs = (16.0 * dp).round();
        let tx = field[0] + 20.0 * dp;
        let max_w = field[2] - 60.0 * dp;
        let shown_full = self.typed();
        let shown: String = {
            let rev: String = shown_full.chars().rev().collect();
            t.ellipsize(&rev, fs, MEDIUM, max_w).chars().rev().collect()
        };
        let ty = fy + fh * 0.5 - fs * 0.64;
        if shown.is_empty() {
            t.draw(r, "Rechercher ou saisir une adresse", tx, ty, fs, MEDIUM, [1.0, 1.0, 1.0, 0.55]);
        } else {
            let tw = t.measure(&shown, fs, MEDIUM);
            if self.select_all {
                r.rect(tx - 3.0 * dp, fy + 12.0 * dp, tw + 6.0 * dp, fh - 24.0 * dp, 6.0 * dp, [accent[0], accent[1], accent[2], 0.45]);
            }
            t.draw(r, &shown, tx, ty, fs, MEDIUM, WHITE);
            if !self.composing.is_empty() {
                let cw = t.measure(&self.composing, fs, MEDIUM).min(tw);
                r.rect(tx + tw - cw, fy + fh * 0.5 + 11.0 * dp, cw, 1.5 * dp, 0.0, WHITE);
            }
        }
        if !self.select_all && (now * 2.0).fract() < 0.6 {
            let cx = tx + t.measure(&shown, fs, MEDIUM) + 2.0 * dp;
            r.rect(cx, fy + 14.0 * dp, 2.0 * dp, fh - 28.0 * dp, 1.0 * dp, [accent[0], accent[1], accent[2], 1.0]);
        }
        if !shown_full.is_empty() {
            let cx = field[0] + field[2] - 26.0 * dp;
            let cy = fy + fh * 0.5;
            r.rect(cx - 10.0 * dp, cy - 10.0 * dp, 20.0 * dp, 20.0 * dp, 10.0 * dp, [1.0, 1.0, 1.0, 0.3]);
            let s = 4.0 * dp;
            r.line(cx - s, cy - s, cx + s, cy + s, 1.8 * dp, WHITE);
            r.line(cx - s, cy + s, cx + s, cy - s, 1.8 * dp, WHITE);
            self.hits.push(([cx - 22.0 * dp, fy, 44.0 * dp, fh], Hit::EditClear));
        }
        // Suggestions au-dessus du champ.
        let q = shown_full.trim().to_string();
        if q.is_empty() {
            return;
        }
        let sugg = self.suggestions();
        let rows = sugg.len() + 1;
        let rh = 56.0 * dp;
        let ph = rows as f32 * rh;
        let py = fy - 12.0 * dp - ph;
        let panel = [12.0 * dp, py, w - 24.0 * dp, ph];
        r.capture();
        let mut g = Glass::new(panel[0], panel[1], panel[2], panel[3], 26.0 * dp, dp);
        g.bezel = 20.0 * dp;
        g.refract = 22.0 * dp;
        g.frost = 0.75;
        g.wave = 1.5 * dp;
        g.tint = [0.04, 0.04, 0.08, 0.40];
        r.glass(&g);
        for i in 0..rows {
            let y = py + i as f32 * rh;
            if self.pressed(Hit::Suggest(i)) > 0.05 {
                r.rect(panel[0] + 6.0 * dp, y + 4.0 * dp, panel[2] - 12.0 * dp, rh - 8.0 * dp, 18.0 * dp, [1.0, 1.0, 1.0, 0.14]);
            }
            if i > 0 {
                r.rect(panel[0] + 52.0 * dp, y, panel[2] - 68.0 * dp, (0.7 * dp).max(1.0), 0.0, [1.0, 1.0, 1.0, 0.12]);
            }
            let ix = panel[0] + 26.0 * dp;
            let (title, sub) = match sugg.get(i) {
                Some((tt, u)) => {
                    self.globe(r, ix, y + rh * 0.5, [1.0, 1.0, 1.0, 0.85]);
                    (tt.clone(), url::host(u))
                }
                None => {
                    self.magnifier(r, ix - 7.0 * dp, y + rh * 0.5 - 8.0 * dp, WHITE);
                    (format!("« {q} »"), "Rechercher sur Google".to_string())
                }
            };
            let fs = (15.0 * dp).round();
            let tt = t.ellipsize(&title, fs, MEDIUM, panel[2] - 70.0 * dp);
            t.draw(r, &tt, panel[0] + 52.0 * dp, y + 9.0 * dp, fs, MEDIUM, WHITE);
            let fs2 = (12.0 * dp).round();
            t.draw(r, &sub, panel[0] + 52.0 * dp, y + 31.0 * dp, fs2, MEDIUM, [1.0, 1.0, 1.0, 0.6]);
            self.hits.push(([panel[0], y, panel[2], rh], Hit::Suggest(i)));
        }
    }

    fn draw_menu(&mut self, r: &mut Renderer, t: &mut Text) {
        let dp = self.dp;
        let (w, h) = (self.w, self.h);
        let now = clock();
        let a = ease_out(((now - self.mode_t0) / 0.28).clamp(0.0, 1.0));
        let e = ease_out_back(((now - self.mode_t0) / 0.42).clamp(0.0, 1.0));
        r.capture();
        let mut bg = Glass::new(0.0, 0.0, w, h, 0.0, dp);
        bg.bezel = 1.0;
        bg.refract = 0.0;
        bg.frost = 1.0;
        bg.light = 0.0;
        bg.tint = [0.0, 0.0, 0.02, 0.28];
        bg.alpha = a;
        r.glass(&bg);
        self.hits.push(([0.0, 0.0, w, h], Hit::MenuBg));
        let items = self.menu_items();
        let ih = 52.0 * dp;
        let mw = 260.0 * dp;
        let mh = ih * items.len() as f32;
        let btn = 54.0 * dp;
        let anchor = [w - 12.0 * dp - btn, h - self.bottom - 14.0 * dp - btn, btn, btn];
        let fx = w - 12.0 * dp - mw;
        let fy = anchor[1] - 12.0 * dp - mh;
        // Le menu coule hors du bouton « … ».
        let (x, y) = (lerp(anchor[0], fx, e), lerp(anchor[1], fy, e));
        let (mw2, mh2) = (lerp(btn, mw, e).max(8.0), lerp(btn, mh, e).max(8.0));
        r.capture();
        r.shadow(x, y + 12.0 * dp, mw2, mh2, 26.0 * dp, 30.0 * dp, [0.0, 0.0, 0.0, 0.35 * a]);
        let mut g = Glass::new(x, y, mw2, mh2, 26.0 * dp, dp);
        g.bezel = 20.0 * dp;
        g.refract = 24.0 * dp + 26.0 * dp * (1.0 - a);
        g.frost = 0.6;
        g.wave = 3.0 * dp;
        g.tint = [0.10, 0.10, 0.13, 0.5];
        g.blob = Some([anchor[0], anchor[1], btn, btn, btn * 0.5, 30.0 * dp * (1.0 - a * 0.7)]);
        r.glass(&g);
        r.alpha = ((a - 0.4) / 0.6).clamp(0.0, 1.0);
        for (i, (label, _)) in items.iter().enumerate() {
            let iy = fy + i as f32 * ih;
            if self.pressed(Hit::MenuItem(i)) > 0.05 {
                r.rect(fx + 6.0 * dp, iy + 3.0 * dp, mw - 12.0 * dp, ih - 6.0 * dp, 18.0 * dp, [1.0, 1.0, 1.0, 0.16]);
            }
            if i > 0 {
                r.rect(fx + 16.0 * dp, iy, mw - 32.0 * dp, (0.7 * dp).max(1.0), 0.0, [1.0, 1.0, 1.0, 0.13]);
            }
            let fs = (16.0 * dp).round();
            t.draw(r, label, fx + 20.0 * dp, iy + ih * 0.5 - fs * 0.64, fs, MEDIUM, WHITE);
            self.hits.push(([fx, iy, mw, ih], Hit::MenuItem(i)));
        }
        r.alpha = 1.0;
    }

    fn draw_tabs(&mut self, r: &mut Renderer, t: &mut Text, accent: [f32; 3]) {
        let dp = self.dp;
        let (w, h) = (self.w, self.h);
        let now = clock();
        let fs = (28.0 * dp).round();
        t.draw_shadowed(r, "Onglets", w * 0.5, self.top + 18.0 * dp, fs, BOLD, WHITE, dp);
        let cols = 2;
        let gap = 14.0 * dp;
        let cw = (w - 2.0 * 16.0 * dp - gap) / cols as f32;
        let ch = cw * 1.42;
        let top = self.top + 70.0 * dp - self.tabs_scroll;
        r.capture();
        let n = self.tabs.len();
        for i in 0..n {
            let (row, col) = (i / cols, i % cols);
            let x = 16.0 * dp + col as f32 * (cw + gap);
            let y = top + row as f32 * (ch + gap);
            if y > h || y + ch < 0.0 {
                continue;
            }
            let a = ease_out_back(((now - self.mode_t0 - i as f32 * 0.04) / 0.45).clamp(0.0, 1.0));
            let s = 0.7 + 0.3 * a;
            let (bw, bh) = (cw * s, ch * s);
            let (bx, by) = (x + (cw - bw) * 0.5, y + (ch - bh) * 0.5);
            let sel = i == self.cur;
            r.alpha = a.min(1.0);
            self.glass_button(r, [bx, by, bw, bh], 22.0 * dp, Hit::TabCard(i), [0.05, 0.05, 0.1, 0.3]);
            let tab = &self.tabs[i];
            let inner = [bx + 6.0 * dp, by + 6.0 * dp, bw - 12.0 * dp, bh - 46.0 * dp];
            match tab.thumb {
                Some(tex) if !tab.blank() => {
                    // Vignette : haut de la page, recadré à la carte.
                    let ar = inner[3] / inner[2];
                    let snap_ar = (self.h - self.top) / self.w;
                    r.image(tex, inner[0], inner[1], inner[2], inner[3], 16.0 * dp, [0.0, 0.0, 1.0, (ar / snap_ar).min(1.0)], 1.0);
                }
                _ => {
                    let c = if tab.blank() { [accent[0], accent[1], accent[2], 0.35] } else { hue_color(&url::host(&tab.url)) };
                    r.rect(inner[0], inner[1], inner[2], inner[3], 16.0 * dp, [c[0], c[1], c[2], 0.55]);
                    let letter = if tab.blank() { "+".to_string() } else { url::host(&tab.url).chars().next().unwrap_or('?').to_uppercase().to_string() };
                    let lf = (44.0 * dp).round();
                    t.draw_centered(r, &letter, inner[0] + inner[2] * 0.5, inner[1] + inner[3] * 0.5 - lf * 0.66, lf, LIGHT, WHITE);
                }
            }
            if sel {
                r.stroke(bx - 3.0 * dp, by - 3.0 * dp, bw + 6.0 * dp, bh + 6.0 * dp, 25.0 * dp, 2.5 * dp, [accent[0], accent[1], accent[2], 1.0]);
            }
            let title = if tab.blank() { "Nouvel onglet".to_string() } else if tab.title.is_empty() { url::host(&tab.url) } else { tab.title.clone() };
            let fs = (13.0 * dp).round();
            let title = t.ellipsize(&title, fs, MEDIUM, bw - 44.0 * dp);
            t.draw(r, &title, bx + 14.0 * dp, by + bh - 31.0 * dp, fs, MEDIUM, WHITE);
            // Fermer.
            let (cx, cy) = (bx + bw - 20.0 * dp, by + bh - 21.0 * dp);
            r.rect(cx - 11.0 * dp, cy - 11.0 * dp, 22.0 * dp, 22.0 * dp, 11.0 * dp, [1.0, 1.0, 1.0, 0.22]);
            let q = 4.0 * dp;
            r.line(cx - q, cy - q, cx + q, cy + q, 1.8 * dp, WHITE);
            r.line(cx - q, cy + q, cx + q, cy - q, 1.8 * dp, WHITE);
            r.alpha = 1.0;
            self.hits.push(([bx, by, bw, bh], Hit::TabCard(i)));
            self.hits.push(([cx - 22.0 * dp, cy - 22.0 * dp, 44.0 * dp, 44.0 * dp], Hit::TabClose(i)));
        }
        let rows = n.div_ceil(cols) as f32;
        let max_scroll = (rows * (ch + gap) + 170.0 * dp - h).max(0.0);
        self.tabs_scroll = self.tabs_scroll.min(max_scroll);
        // Barre du bas : nouvel onglet + OK.
        let bh = 54.0 * dp;
        let by = h - self.bottom - 14.0 * dp - bh;
        r.capture();
        let plus = [w * 0.5 - bh * 0.5, by, bh, bh];
        self.glass_button(r, plus, bh * 0.5, Hit::TabsNew, [1.0, 1.0, 1.0, 0.16]);
        let (px, py) = (w * 0.5, by + bh * 0.5);
        r.line(px - 9.0 * dp, py, px + 9.0 * dp, py, 2.6 * dp, WHITE);
        r.line(px, py - 9.0 * dp, px, py + 9.0 * dp, 2.6 * dp, WHITE);
        self.hits.push((plus, Hit::TabsNew));
        let ok = [w - 16.0 * dp - 92.0 * dp, by, 92.0 * dp, bh];
        self.glass_button(r, ok, bh * 0.5, Hit::TabsDone, [accent[0], accent[1], accent[2], 0.45]);
        let fs = (16.0 * dp).round();
        t.draw_centered(r, "OK", ok[0] + ok[2] * 0.5, by + bh * 0.5 - fs * 0.64, fs, BOLD, WHITE);
        self.hits.push((ok, Hit::TabsDone));
    }

    fn magnifier(&self, r: &mut Renderer, x: f32, y: f32, col: Rgba) {
        let dp = self.dp;
        r.stroke(x, y, 13.0 * dp, 13.0 * dp, 6.5 * dp, 2.0 * dp, col);
        r.line(x + 10.5 * dp, y + 10.5 * dp, x + 16.0 * dp, y + 16.0 * dp, 2.4 * dp, col);
    }

    fn globe(&self, r: &mut Renderer, cx: f32, cy: f32, c: Rgba) {
        let d = self.dp;
        let rad = 9.0 * d;
        r.stroke(cx - rad, cy - rad, rad * 2.0, rad * 2.0, rad, 1.7 * d, c);
        r.stroke(cx - rad * 0.45, cy - rad, rad * 0.9, rad * 2.0, rad * 0.45, 1.5 * d, c);
        r.line(cx - rad, cy, cx + rad, cy, 1.5 * d, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saisie_et_navigation() {
        let mut b = Browser::new(None, 2.0);
        b.set_metrics(1080.0, 2400.0, 2.75);
        let _ = b.take_cmds();
        b.tap(Hit::Address);
        assert_eq!(b.mode, Mode::Edit);
        b.text_composing("lemon");
        b.text_commit("lemonde.fr");
        b.text_enter();
        let cmds = b.take_cmds();
        assert!(cmds.iter().any(|c| matches!(c, Cmd::Load(_, u) if u == "https://lemonde.fr")), "{cmds:?}");
        assert_eq!(b.mode, Mode::Browse);
    }

    #[test]
    fn retour_jusqu_a_l_accueil() {
        let mut b = Browser::new(None, 2.0);
        b.navigate("rust");
        let id = b.current().id;
        b.url_changed(id, "https://www.google.com/search?q=rust", false, false);
        assert!(b.back());
        assert!(b.current().blank());
        let _ = b.take_cmds();
        assert!(b.back());
        assert!(b.take_cmds().contains(&Cmd::Leave));
    }
}

fn lerp_rgba(a: Rgba, b: Rgba, k: f32) -> Rgba {
    [lerp(a[0], b[0], k), lerp(a[1], b[1], k), lerp(a[2], b[2], k), lerp(a[3], b[3], k)]
}
