//! Prisme Clavier : un clavier AZERTY en verre liquide.
//!
//! Ce module ne connaît ni Android ni JNI. Il reçoit les touchers et le texte
//! situé avant le curseur, et produit des [`Output`] (texte à insérer, effacement,
//! action « Entrée »…) que la couche plateforme applique au champ de saisie.
//!
//! - Touches en verre, bulle d'aperçu qui sort de la touche comme une goutte.
//! - Appui long : accents (é è ê ë, à â, ç, œ…) dans une bulle de verre.
//! - Maj : un appui = une majuscule, deux appuis = verrouillage. Majuscule
//!   automatique en début de phrase, « . » sur double espace.
//! - Glisser sur la barre d'espace : déplace le curseur.
//! - Effacer : maintien = répétition, puis mot par mot.
//! - Suggestions de mots (dictionnaire français, accents ignorés, fautes de frappe).

pub mod mots;

#[cfg(target_os = "android")]
pub mod jni;
pub mod reglages;

use crate::render::{Glass, Renderer, Rgba};
use crate::text::{Text, BOLD, LIGHT, MEDIUM};
use crate::ui::{THEMES, WHITE};
use crate::util::{clock, ease_out, ease_out_back, inside, lerp, spring};

/// Codes de touches Android utilisés.
pub const KEY_DEL: i32 = 67;
pub const KEY_LEFT: i32 = 21;
pub const KEY_RIGHT: i32 = 22;

/// Ce que le clavier demande au champ de saisie.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    /// Insère du texte au curseur.
    Commit(String),
    /// Efface `n` caractères avant le curseur.
    DeleteBefore(usize),
    /// Envoie une touche (code Android), ex. effacer ou flèches.
    Key(i32),
    /// Touche Entrée : action du champ (Aller, Envoyer…) ou retour à la ligne.
    EditorAction,
    /// Passe au clavier suivant (globe).
    NextIme,
    /// Liste des claviers (appui long sur le globe).
    ImePicker,
    /// Petite vibration de frappe.
    Haptic,
}

/// Type de champ, déduit de l'`EditorInfo` d'Android.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum FieldKind {
    #[default]
    Text,
    Email,
    Url,
    Number,
    Phone,
    Password,
}

/// Description du champ en cours de saisie.
#[derive(Clone, Debug, Default)]
pub struct Field {
    pub kind: FieldKind,
    /// Libellé de la touche Entrée (« Aller », « Envoyer »…), vide = retour à la ligne.
    pub action: String,
    /// Majuscule automatique en début de phrase.
    pub auto_caps: bool,
    /// Suggestions de mots autorisées.
    pub suggest: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Layer {
    Letters,
    Numbers,
    Symbols,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shift {
    Off,
    Once,
    Locked,
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Char(String),
    Shift,
    Backspace,
    Layer(Layer),
    Globe,
    Space,
    Enter,
}

impl Kind {
    fn special(&self) -> bool {
        !matches!(self, Kind::Char(_) | Kind::Space)
    }
}

/// Largeur d'une touche dans sa rangée.
#[derive(Clone, Copy)]
enum Size {
    /// Multiple de la largeur d'une lettre.
    Unit(f32),
    /// Se partage la place restante.
    Flex(f32),
}

struct Key {
    kind: Kind,
    rect: [f32; 4],
    /// Enfoncement animé par un ressort (0 = repos, 1 = enfoncée).
    press: f32,
    press_v: f32,
    down: bool,
}

#[derive(Clone, Debug)]
enum Mode {
    /// Appui simple sur une touche.
    Tap,
    /// Bulle d'accents ouverte : choix possibles et index sélectionné.
    Accents { choices: Vec<String>, sel: usize },
    /// Barre d'espace glissée : le curseur suit le doigt.
    Cursor { last_x: f32 },
    /// Effacement répété.
    Delete { next: f32, count: u32 },
    /// Doigt posé sur une suggestion.
    Suggestion(usize),
    /// Doigt hors de toute touche.
    Idle,
}

struct Finger {
    id: i32,
    key: Option<usize>,
    x0: f32,
    x: f32,
    y: f32,
    t0: f32,
    mode: Mode,
}

/// Accents proposés à l'appui long.
fn accents(c: &str) -> Option<&'static [&'static str]> {
    Some(match c {
        "e" => &["é", "è", "ê", "ë", "€"],
        "a" => &["à", "â", "æ", "ä", "á"],
        "c" => &["ç", "ć"],
        "u" => &["ù", "û", "ü", "ú"],
        "i" => &["î", "ï", "í", "ì"],
        "o" => &["ô", "œ", "ö", "ó", "ò"],
        "y" => &["ÿ"],
        "n" => &["ñ"],
        "s" => &["ß"],
        "." => &["…", ";", ":"],
        "'" => &["’", "\"", "«", "»"],
        "-" => &["–", "—", "_"],
        "€" => &["$", "£", "¥", "¢"],
        "?" => &["¿"],
        "!" => &["¡"],
        "\"" => &["«", "»", "“", "”"],
        "0" => &["°"],
        "&" => &["§"],
        _ => return None,
    })
}

fn row_spec(layer: Layer) -> [Vec<(Kind, Size)>; 4] {
    let chars = |s: &str, w: f32| -> Vec<(Kind, Size)> {
        s.split(' ').map(|c| (Kind::Char(c.to_string()), Size::Unit(w))).collect()
    };
    let bottom = |switch: Layer| -> Vec<(Kind, Size)> {
        vec![
            (Kind::Layer(switch), Size::Unit(1.3)),
            (Kind::Globe, Size::Unit(1.15)),
            (Kind::Space, Size::Flex(1.0)),
            (Kind::Char(".".into()), Size::Unit(1.0)),
            (Kind::Enter, Size::Unit(2.1)),
        ]
    };
    match layer {
        Layer::Letters => [
            chars("a z e r t y u i o p", 1.0),
            chars("q s d f g h j k l m", 1.0),
            {
                let mut r = vec![(Kind::Shift, Size::Flex(1.0))];
                r.extend(chars("w x c v b n '", 1.0));
                r.push((Kind::Backspace, Size::Flex(1.0)));
                r
            },
            bottom(Layer::Numbers),
        ],
        Layer::Numbers => [
            chars("1 2 3 4 5 6 7 8 9 0", 1.0),
            chars("- / : ; ( ) € & @ \"", 1.0),
            {
                let mut r = vec![(Kind::Layer(Layer::Symbols), Size::Flex(1.0))];
                r.extend(chars(". , ? ! '", 1.38));
                r.push((Kind::Backspace, Size::Flex(1.0)));
                r
            },
            bottom(Layer::Letters),
        ],
        Layer::Symbols => [
            chars("[ ] { } # % ^ * + =", 1.0),
            chars("_ \\ | ~ < > $ £ ¥ •", 1.0),
            {
                let mut r = vec![(Kind::Layer(Layer::Numbers), Size::Flex(1.0))];
                r.extend(chars(". , ? ! '", 1.38));
                r.push((Kind::Backspace, Size::Flex(1.0)));
                r
            },
            bottom(Layer::Letters),
        ],
    }
}

pub struct Keyboard {
    pub dp: f32,
    pub w: f32,
    pub h: f32,
    /// Marge basse (barre de navigation / poignée de geste), en px.
    pub bottom: f32,
    pub theme: usize,
    pub field: Field,
    layer: Layer,
    shift: Shift,
    last_shift_tap: f32,
    keys: Vec<Key>,
    layout_for: (f32, f32, f32, Layer),
    fingers: Vec<Finger>,
    /// Texte situé juste avant le curseur.
    ctx: String,
    suggestions: Vec<String>,
    /// Mot en cours de frappe (fin de `ctx`).
    word: String,
    last_space: f32,
    ripples: Vec<[f32; 4]>,
    agitation: f32,
    out: Vec<Output>,
    awake_until: f32,
    cursor_glow: f32,
}

impl Keyboard {
    pub fn new(dp: f32) -> Self {
        Keyboard {
            dp,
            w: 1.0,
            h: 1.0,
            bottom: 0.0,
            theme: 0,
            field: Field { auto_caps: true, suggest: true, ..Default::default() },
            layer: Layer::Letters,
            shift: Shift::Once,
            last_shift_tap: -10.0,
            keys: vec![],
            layout_for: (0.0, 0.0, 0.0, Layer::Letters),
            fingers: vec![],
            ctx: String::new(),
            suggestions: vec![],
            word: String::new(),
            last_space: -10.0,
            ripples: vec![],
            agitation: 0.0,
            out: vec![],
            awake_until: 0.0,
            cursor_glow: 0.0,
        }
    }

    // ------------------------------------------------------------ géométrie

    fn strip_h(&self) -> f32 {
        44.0 * self.dp
    }

    fn row_pitch(&self) -> f32 {
        56.0 * self.dp
    }

    /// Hauteur du clavier (sans la marge basse du système), en px.
    pub fn content_height(&self) -> f32 {
        self.strip_h() + 4.0 * self.row_pitch() + 6.0 * self.dp
    }

    pub fn set_size(&mut self, w: f32, h: f32, dp: f32, bottom: f32) {
        self.w = w.max(1.0);
        self.h = h.max(1.0);
        self.dp = dp.max(0.75);
        self.bottom = bottom.max(0.0);
        self.wake();
    }

    fn layout(&mut self) {
        let key = (self.w, self.h, self.bottom, self.layer);
        if self.layout_for == key && !self.keys.is_empty() {
            return;
        }
        self.layout_for = key;
        let dp = self.dp;
        let margin = 4.0 * dp;
        let gap = 6.0 * dp;
        let pitch = self.row_pitch();
        let kh = pitch - 10.0 * dp;
        let avail = self.w - 2.0 * margin;
        // Largeur d'une lettre : dix touches dans la rangée du haut.
        let unit = (avail - 9.0 * gap) / 10.0;
        let top = self.h - self.bottom - 4.0 * pitch - 2.0 * dp;
        self.keys.clear();
        for (ri, row) in row_spec(self.layer).into_iter().enumerate() {
            let fixed: f32 = row.iter().map(|(_, s)| if let Size::Unit(u) = s { u * unit } else { 0.0 }).sum();
            let flex: f32 = row.iter().map(|(_, s)| if let Size::Flex(f) = s { *f } else { 0.0 }).sum();
            let gaps = gap * (row.len() as f32 - 1.0);
            let left = (avail - fixed - gaps).max(0.0);
            let total = fixed + gaps + if flex > 0.0 { left } else { 0.0 };
            let mut x = margin + (avail - total) * 0.5;
            let y = top + ri as f32 * pitch + 5.0 * dp;
            for (kind, size) in row {
                let kw = match size {
                    Size::Unit(u) => u * unit,
                    Size::Flex(f) => left * f / flex.max(1e-3),
                };
                self.keys.push(Key { kind, rect: [x, y, kw, kh], press: 0.0, press_v: 0.0, down: false });
                x += kw + gap;
            }
        }
        self.fingers.retain(|f| f.key.is_none());
    }

    /// Touche sous (x, y) : la plus proche, pour que les interstices comptent aussi.
    fn key_at(&self, x: f32, y: f32) -> Option<usize> {
        let first_top = self.keys.first().map_or(self.h, |k| k.rect[1]);
        if y < first_top - 6.0 * self.dp {
            return None;
        }
        let mut best = None;
        let mut bd = f32::MAX;
        for (i, k) in self.keys.iter().enumerate() {
            let r = k.rect;
            let dx = (r[0] - x).max(x - r[0] - r[2]).max(0.0);
            let dy = (r[1] - y).max(y - r[1] - r[3]).max(0.0);
            let d = dx * dx + dy * dy;
            if d < bd {
                bd = d;
                best = Some(i);
            }
        }
        best
    }

    fn strip_slots(&self) -> [[f32; 4]; 3] {
        let w3 = self.w / 3.0;
        let top = self.h - self.bottom - 4.0 * self.row_pitch() - 2.0 * self.dp - self.strip_h();
        [0, 1, 2].map(|i| [i as f32 * w3, top, w3, self.strip_h()])
    }

    /// Ordre d'affichage des suggestions : [mot tapé, meilleure, deuxième].
    fn slot_words(&self) -> [Option<String>; 3] {
        if self.word.is_empty() || self.suggestions.is_empty() {
            return [None, None, None];
        }
        let typed = Some(self.word.clone());
        [typed, self.suggestions.first().cloned(), self.suggestions.get(1).cloned()]
    }

    // ------------------------------------------------------------ état

    /// Nouveau champ de saisie.
    pub fn start(&mut self, field: Field) {
        self.layer = match field.kind {
            FieldKind::Number | FieldKind::Phone => Layer::Numbers,
            _ => Layer::Letters,
        };
        self.field = field;
        self.shift = Shift::Off;
        self.fingers.clear();
        self.ctx.clear();
        self.word.clear();
        self.suggestions.clear();
        self.wake();
    }

    /// Le texte avant le curseur a changé (frappe, déplacement, autre app…).
    pub fn set_context(&mut self, before: &str, caps: bool) {
        if before == self.ctx && !self.ctx.is_empty() {
            return;
        }
        self.ctx = before.to_string();
        if self.shift != Shift::Locked {
            let want = self.field.auto_caps && caps && self.layer == Layer::Letters;
            self.shift = if want { Shift::Once } else { Shift::Off };
        }
        self.word = self
            .ctx
            .chars()
            .rev()
            .take_while(|c| c.is_alphabetic() || *c == '-')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        self.suggestions = if self.field.suggest && !self.word.is_empty() && self.word.chars().count() <= 24 {
            mots::suggest(&self.word, 2)
        } else {
            vec![]
        };
        self.wake();
    }

    pub fn take_output(&mut self) -> Vec<Output> {
        std::mem::take(&mut self.out)
    }

    fn wake(&mut self) {
        self.awake_until = self.awake_until.max(clock() + 1.2);
    }

    pub fn needs_frame(&self) -> bool {
        !self.fingers.is_empty()
            || clock() < self.awake_until
            || self.keys.iter().any(|k| k.press.abs() > 0.002 || k.press_v.abs() > 0.01)
    }

    fn add_ripple(&mut self, x: f32, y: f32, s: f32) {
        if self.ripples.len() >= 6 {
            self.ripples.remove(0);
        }
        self.ripples.push([x, y, clock(), s]);
        self.agitation = (self.agitation + 0.25 * s).min(1.0);
    }

    // ------------------------------------------------------------ frappe

    fn emit(&mut self, o: Output) {
        self.out.push(o);
    }

    fn type_char(&mut self, s: &str) {
        let s = if self.shift != Shift::Off { s.to_uppercase() } else { s.to_string() };
        let apostrophe = s == "'";
        self.emit(Output::Commit(s));
        if self.shift == Shift::Once {
            self.shift = Shift::Off;
        }
        // Après une apostrophe (« l'ami »), on revient aux lettres.
        if self.layer != Layer::Letters && apostrophe {
            self.layer = Layer::Letters;
        }
    }

    fn type_space(&mut self) {
        let now = clock();
        let before: Vec<char> = self.ctx.chars().rev().take(2).collect();
        let after_word = before.len() == 2 && before[0] == ' ' && before[1].is_alphanumeric();
        if now - self.last_space < 0.45 && after_word {
            // Double espace = point.
            self.emit(Output::DeleteBefore(1));
            self.emit(Output::Commit(". ".into()));
            self.last_space = -10.0;
        } else {
            self.emit(Output::Commit(" ".into()));
            self.last_space = now;
        }
        if self.layer != Layer::Letters {
            self.layer = Layer::Letters;
        }
    }

    fn pick_suggestion(&mut self, slot: usize) {
        let words = self.slot_words();
        let Some(w) = words[slot].clone() else { return };
        let n = self.word.chars().count();
        if slot > 0 && n > 0 {
            self.emit(Output::DeleteBefore(n));
            self.emit(Output::Commit(format!("{w} ")));
        } else {
            self.emit(Output::Commit(" ".into()));
        }
        self.emit(Output::Haptic);
        self.last_space = -10.0;
    }

    /// Efface le mot précédent (et les espaces qui le suivent).
    fn delete_word(&mut self) {
        let chars: Vec<char> = self.ctx.chars().collect();
        let mut n = 0;
        let mut i = chars.len();
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
            n += 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
            n += 1;
        }
        if n > 0 {
            self.emit(Output::DeleteBefore(n));
        } else {
            self.emit(Output::Key(KEY_DEL));
        }
    }

    // ------------------------------------------------------------ toucher

    pub fn touch_down(&mut self, id: i32, x: f32, y: f32) {
        self.layout();
        let now = clock();
        self.wake();
        // Bande de suggestions.
        if let Some(slot) = self.strip_slots().iter().position(|r| inside(r, x, y)) {
            if self.slot_words()[slot].is_some() {
                self.fingers.push(Finger { id, key: None, x0: x, x, y, t0: now, mode: Mode::Suggestion(slot) });
            }
            return;
        }
        let key = self.key_at(x, y);
        let mut mode = if key.is_some() { Mode::Tap } else { Mode::Idle };
        if let Some(k) = key {
            self.keys[k].down = true;
            self.add_ripple(x, y, 0.4);
            self.emit(Output::Haptic);
            match self.keys[k].kind.clone() {
                // Effacer agit dès l'appui, puis se répète.
                Kind::Backspace => {
                    self.emit(Output::Key(KEY_DEL));
                    mode = Mode::Delete { next: now + 0.45, count: 0 };
                }
                Kind::Shift => {
                    self.shift = match self.shift {
                        Shift::Off if now - self.last_shift_tap < 0.35 => Shift::Locked,
                        Shift::Off => Shift::Once,
                        Shift::Once if now - self.last_shift_tap < 0.35 => Shift::Locked,
                        _ => Shift::Off,
                    };
                    self.last_shift_tap = now;
                }
                _ => {}
            }
        }
        self.fingers.push(Finger { id, key, x0: x, x, y, t0: now, mode });
    }

    pub fn touch_move(&mut self, id: i32, x: f32, y: f32) {
        let dp = self.dp;
        let Some(fi) = self.fingers.iter().position(|f| f.id == id) else { return };
        let (key, x0) = (self.fingers[fi].key, self.fingers[fi].x0);
        self.fingers[fi].x = x;
        self.fingers[fi].y = y;
        let mode = self.fingers[fi].mode.clone();
        match mode {
            Mode::Tap => {
                let Some(k) = key else { return };
                if self.keys[k].kind == Kind::Space && (x - x0).abs() > 14.0 * dp {
                    // La barre d'espace devient un pavé : le curseur suit le doigt.
                    self.fingers[fi].mode = Mode::Cursor { last_x: x };
                    self.emit(Output::Haptic);
                } else if !matches!(self.keys[k].kind, Kind::Space | Kind::Shift | Kind::Backspace) {
                    // Le doigt glisse vers une autre touche : elle prend le relais.
                    let nk = self.key_at(x, y);
                    if nk != key {
                        self.keys[k].down = false;
                        if let Some(n) = nk {
                            self.keys[n].down = true;
                            self.emit(Output::Haptic);
                        }
                        self.fingers[fi].key = nk;
                        self.fingers[fi].t0 = clock();
                    }
                }
            }
            Mode::Accents { choices, .. } => {
                let (bx, bw) = self.accent_geom(key.unwrap_or(0), choices.len());
                let cw = bw / choices.len() as f32;
                let sel = (((x - bx) / cw).floor().max(0.0) as usize).min(choices.len() - 1);
                if let Mode::Accents { sel: s, .. } = &mut self.fingers[fi].mode {
                    if *s != sel {
                        *s = sel;
                        self.out.push(Output::Haptic);
                    }
                }
            }
            Mode::Cursor { last_x } => {
                let step = 11.0 * dp;
                let mut lx = last_x;
                while x - lx > step {
                    self.emit(Output::Key(KEY_RIGHT));
                    lx += step;
                }
                while lx - x > step {
                    self.emit(Output::Key(KEY_LEFT));
                    lx -= step;
                }
                self.fingers[fi].mode = Mode::Cursor { last_x: lx };
            }
            _ => {}
        }
    }

    pub fn touch_up(&mut self, id: i32, x: f32, y: f32) {
        self.touch_move(id, x, y);
        let Some(fi) = self.fingers.iter().position(|f| f.id == id) else { return };
        let f = self.fingers.remove(fi);
        if let Some(k) = f.key {
            self.keys[k].down = false;
            self.keys[k].press_v -= 6.0;
        }
        self.wake();
        match f.mode {
            Mode::Tap => {
                let Some(k) = f.key else { return };
                match self.keys[k].kind.clone() {
                    Kind::Char(c) => self.type_char(&c),
                    Kind::Space => self.type_space(),
                    Kind::Enter => self.emit(Output::EditorAction),
                    Kind::Layer(l) => {
                        self.layer = l;
                        self.shift = Shift::Off;
                    }
                    Kind::Globe => self.emit(Output::NextIme),
                    Kind::Shift | Kind::Backspace => {}
                }
            }
            Mode::Accents { choices, sel } => {
                let c = choices[sel].clone();
                self.type_char(&c);
            }
            Mode::Suggestion(slot) => {
                if self.strip_slots().get(slot).is_some_and(|r| inside(r, x, y)) {
                    self.pick_suggestion(slot);
                }
            }
            _ => {}
        }
    }

    pub fn touch_cancel(&mut self) {
        self.fingers.clear();
        for k in &mut self.keys {
            k.down = false;
        }
    }

    /// Avance les minuteries (appui long, répétition) et les animations.
    pub fn update(&mut self, dt: f32) {
        self.layout();
        let now = clock();
        let dt = dt.clamp(0.0, 0.05);
        for i in 0..self.fingers.len() {
            let (key, t0) = (self.fingers[i].key, self.fingers[i].t0);
            let Some(k) = key else { continue };
            match self.fingers[i].mode.clone() {
                Mode::Tap if now - t0 > 0.38 => match self.keys[k].kind.clone() {
                    Kind::Char(c) => {
                        if let Some(list) = accents(&c) {
                            let upper = self.shift != Shift::Off;
                            let choices: Vec<String> =
                                list.iter().map(|s| if upper { s.to_uppercase() } else { s.to_string() }).collect();
                            self.fingers[i].mode = Mode::Accents { choices, sel: 0 };
                            self.out.push(Output::Haptic);
                            self.add_ripple(self.fingers[i].x, self.fingers[i].y, 0.8);
                        }
                    }
                    Kind::Globe => {
                        self.out.push(Output::ImePicker);
                        self.fingers[i].mode = Mode::Idle;
                    }
                    _ => {}
                },
                Mode::Delete { next, count } if now >= next => {
                    if count >= 14 {
                        self.delete_word();
                        self.fingers[i].mode = Mode::Delete { next: now + 0.16, count: count + 1 };
                    } else {
                        self.out.push(Output::Key(KEY_DEL));
                        self.fingers[i].mode = Mode::Delete { next: now + 0.065, count: count + 1 };
                    }
                    self.out.push(Output::Haptic);
                }
                _ => {}
            }
        }
        for k in &mut self.keys {
            let target = if k.down { 1.0 } else { 0.0 };
            spring(&mut k.press, &mut k.press_v, target, 520.0, 0.42, dt);
        }
        self.ripples.retain(|r| now - r[2] < 2.5);
        self.agitation = (self.agitation - dt * 0.6).max(0.0);
        let cursor = self.fingers.iter().any(|f| matches!(f.mode, Mode::Cursor { .. }));
        self.cursor_glow = lerp(self.cursor_glow, if cursor { 1.0 } else { 0.0 }, (dt * 14.0).min(1.0));
    }

    // ------------------------------------------------------------ dessin

    fn accent_geom(&self, k: usize, n: usize) -> (f32, f32) {
        let r = self.keys.get(k).map_or([0.0; 4], |k| k.rect);
        let cw = r[2].max(30.0 * self.dp) * 1.05;
        let bw = cw * n as f32 + 8.0 * self.dp;
        let bx = (r[0] + r[2] * 0.5 - cw * 0.5 - 4.0 * self.dp).clamp(4.0 * self.dp, self.w - bw - 4.0 * self.dp);
        (bx, bw)
    }

    fn label(&self, kind: &Kind) -> String {
        match kind {
            Kind::Char(c) => {
                if self.shift != Shift::Off && self.layer == Layer::Letters {
                    c.to_uppercase()
                } else {
                    c.clone()
                }
            }
            Kind::Layer(Layer::Letters) => "ABC".into(),
            Kind::Layer(Layer::Numbers) => "123".into(),
            Kind::Layer(Layer::Symbols) => "#+=".into(),
            Kind::Space => "espace".into(),
            Kind::Enter => {
                if self.field.action.is_empty() {
                    String::new()
                } else {
                    self.field.action.clone()
                }
            }
            _ => String::new(),
        }
    }

    pub fn draw(&mut self, r: &mut Renderer, t: &mut Text) {
        self.layout();
        let dp = self.dp;
        let now = clock();
        let (w, h) = (self.w, self.h);
        let colors = THEMES[self.theme % THEMES.len()].1;
        let accent = colors[4];
        r.dp = dp;
        r.time = now;
        r.tilt = [0.0, 0.0];
        r.parallax = [0.0, 0.0];
        r.wave_gain = 1.0 + 2.0 * self.agitation;
        let th = 0.55 + 0.15 * (now * 0.4).sin();
        r.light_dir = [-th.sin(), th.cos()];
        r.ripples = [[0.0; 4]; 6];
        for (i, rp) in self.ripples.iter().enumerate().take(6) {
            r.ripples[i] = [rp[0], rp[1], now - rp[2], rp[3]];
        }
        // Aucun fond : la surface est effacée en transparent, l'appli reste visible
        // derrière. Seules les touches en verre clair (liseré + reflet) sont dessinées.
        let _ = (w, h, &colors);
        r.backdrop = None;
        r.begin_overlay();
        r.capture();

        self.draw_strip(r, t, accent);
        self.draw_keys(r, t, accent);
        self.draw_popups(r, t, accent);
        r.end_frame();
    }

    fn draw_strip(&mut self, r: &mut Renderer, t: &mut Text, accent: [f32; 3]) {
        let dp = self.dp;
        let slots = self.strip_slots();
        let words = self.slot_words();
        let pressed = self.fingers.iter().find_map(|f| if let Mode::Suggestion(s) = f.mode { Some(s) } else { None });
        let fs = (16.0 * dp).round();
        for (i, rc) in slots.iter().enumerate() {
            let Some(word) = &words[i] else { continue };
            if pressed == Some(i) {
                let mut g = Glass::new(rc[0] + 6.0 * dp, rc[1] + 5.0 * dp, rc[2] - 12.0 * dp, rc[3] - 10.0 * dp, 17.0 * dp, dp);
                g.bezel = 12.0 * dp;
                g.refract = 10.0 * dp;
                g.frost = 0.4;
                g.tint = [1.0, 1.0, 1.0, 0.14];
                r.glass(&g);
            }
            let label = if i == 0 { format!("« {word} »") } else { word.clone() };
            let label = t.ellipsize(&label, fs, MEDIUM, rc[2] - 16.0 * dp);
            let col = if i == 1 { WHITE } else { [1.0, 1.0, 1.0, 0.78] };
            let font = if i == 1 { BOLD } else { MEDIUM };
            ink_text(t, r, &label, rc[0] + rc[2] * 0.5, rc[1] + rc[3] * 0.5 - fs * 0.66, fs, font, col, dp);
            if i > 0 {
                r.rect(rc[0], rc[1] + 12.0 * dp, (0.8 * dp).max(1.0), rc[3] - 24.0 * dp, 0.0, [1.0, 1.0, 1.0, 0.18]);
            }
        }
        if words.iter().all(|w| w.is_none()) {
            // Rien à proposer : une petite poignée de verre, signature Prisme.
            let c = [accent[0], accent[1], accent[2], 0.55];
            let rc = slots[1];
            r.rect(rc[0] + rc[2] * 0.5 - 18.0 * dp, rc[1] + rc[3] * 0.5 - 2.0 * dp, 36.0 * dp, 4.0 * dp, 2.0 * dp, c);
        }
    }

    fn draw_keys(&mut self, r: &mut Renderer, t: &mut Text, accent: [f32; 3]) {
        let dp = self.dp;
        let cursor = self.cursor_glow;
        let popup_key = self.popup_key();
        for i in 0..self.keys.len() {
            let k = &self.keys[i];
            let rc = k.rect;
            let p = k.press;
            let special = k.kind.special();
            let active = match k.kind {
                Kind::Shift => self.shift != Shift::Off,
                _ => false,
            };
            // La touche s'enfonce et s'élargit un peu, comme une goutte pressée.
            let grow = 1.0 + 0.05 * p;
            let (cw, ch) = (rc[2] * grow, rc[3] * (1.0 - 0.06 * p));
            let (x, y) = (rc[0] + rc[2] * 0.5 - cw * 0.5, rc[1] + rc[3] * 0.5 - ch * 0.5 + 1.5 * dp * p);
            // Ombre douce : donne du relief et garde les touches lisibles sur un fond clair.
            r.shadow(x, y + 1.0 * dp, cw, ch, 9.0 * dp, 2.5 * dp, [0.0, 0.0, 0.0, 0.13 * (1.0 - cursor * 0.7)]);
            let mut g = Glass::new(x, y, cw, ch, 9.0 * dp, dp);
            g.bezel = 9.0 * dp;
            g.refract = 9.0 * dp + 6.0 * dp * p;
            g.frost = 0.62;
            g.wave = 1.0 * dp;
            g.tint = if active {
                [accent[0], accent[1], accent[2], 0.55]
            } else if special {
                [0.0, 0.0, 0.02, 0.10 + 0.1 * p]
            } else {
                [1.0, 1.0, 1.0, 0.08 + 0.18 * p]
            };
            g.alpha = 1.0 - cursor * 0.55;
            r.glass(&g);
            if cursor > 0.5 && k.kind != Kind::Space {
                continue;
            }
            let kind = k.kind.clone();
            let la = if popup_key == Some(i) { 0.0 } else { 1.0 - cursor };
            let col = [1.0, 1.0, 1.0, la];
            let (cx, cy) = (x + cw * 0.5, y + ch * 0.5);
            // Contour sombre des icônes : lisibles sur une appli claire comme sombre.
            if !active || kind != Kind::Shift {
                let halo = [0.0, 0.0, 0.0, 0.40 * la];
                let o = 0.9 * dp;
                for (ox, oy) in [(o, 0.0), (-o, 0.0), (0.0, o), (0.0, -o)] {
                    match &kind {
                        Kind::Shift => self.icon_shift(r, cx + ox, cy + oy, halo),
                        Kind::Backspace => self.icon_backspace(r, cx + ox, cy + oy, halo),
                        Kind::Globe => self.icon_globe(r, cx + ox, cy + oy, halo),
                        Kind::Enter if self.field.action.is_empty() => self.icon_return(r, cx + ox, cy + oy, halo),
                        _ => {}
                    }
                }
            }
            match &kind {
                Kind::Shift => self.icon_shift(r, cx, cy, if active { [0.05, 0.05, 0.08, 1.0] } else { col }),
                Kind::Backspace => self.icon_backspace(r, cx, cy, col),
                Kind::Globe => self.icon_globe(r, cx, cy, col),
                Kind::Enter if self.field.action.is_empty() => self.icon_return(r, cx, cy, col),
                _ => {
                    let s = self.label(&kind);
                    let letters = matches!(kind, Kind::Char(_));
                    let fs = if letters { 23.0 * dp } else { 15.0 * dp }.round();
                    let font = if letters { LIGHT } else { MEDIUM };
                    let s = t.ellipsize(&s, fs, font, cw - 6.0 * dp);
                    let col = if kind == Kind::Space { [1.0, 1.0, 1.0, 0.6 * (1.0 - cursor) + cursor * 0.9] } else { col };
                    ink_text(t, r, &s, cx, cy - fs * 0.66, fs, font, col, dp);
                }
            }
        }
        if cursor > 0.01 {
            let fs = (14.0 * dp).round();
            let y = self.keys.first().map_or(0.0, |k| k.rect[1]) + 1.5 * self.row_pitch();
            ink_text(t, r, "‹   déplacer le curseur   ›", self.w * 0.5, y, fs, MEDIUM, [1.0, 1.0, 1.0, cursor * 0.85], dp);
        }
    }

    /// Touche dont la bulle d'aperçu est affichée.
    fn popup_key(&self) -> Option<usize> {
        self.fingers.iter().rev().find_map(|f| match (&f.mode, f.key) {
            (Mode::Tap | Mode::Accents { .. }, Some(k)) if matches!(self.keys[k].kind, Kind::Char(_)) => Some(k),
            _ => None,
        })
    }

    fn draw_popups(&mut self, r: &mut Renderer, t: &mut Text, accent: [f32; 3]) {
        let dp = self.dp;
        let now = clock();
        let Some(f) = self.fingers.iter().rev().find(|f| f.key.is_some_and(|k| matches!(self.keys[k].kind, Kind::Char(_)))) else {
            return;
        };
        let k = f.key.unwrap_or(0);
        let rc = self.keys[k].rect;
        let mode = f.mode.clone();
        let age = ((now - f.t0) / 0.16).clamp(0.0, 1.0);
        r.capture();
        match mode {
            Mode::Tap => {
                // Bulle qui sort de la touche : une goutte fusionnée avec elle.
                let e = ease_out_back(age);
                let bw = rc[2] * 1.45;
                let bh = rc[3] * 1.12 * lerp(0.6, 1.0, e);
                let bx = (rc[0] + rc[2] * 0.5 - bw * 0.5).clamp(2.0 * dp, self.w - bw - 2.0 * dp);
                let by = rc[1] - bh - 4.0 * dp * e;
                r.shadow(bx, by + 6.0 * dp, bw, bh, 16.0 * dp, 14.0 * dp, [0.0, 0.0, 0.0, 0.3]);
                let mut g = Glass::new(bx, by, bw, bh, 16.0 * dp, dp);
                g.bezel = 14.0 * dp;
                g.refract = 16.0 * dp;
                g.frost = 0.92;
                g.wave = 2.5 * dp;
                g.tint = [0.55, 0.55, 0.6, 0.55];
                g.blob = Some([rc[0], rc[1], rc[2], rc[3], 9.0 * dp, 14.0 * dp]);
                r.glass(&g);
                let s = self.label(&self.keys[k].kind);
                let fs = (34.0 * dp).round();
                t.draw_centered(r, &s, bx + bw * 0.5, by + bh * 0.5 - fs * 0.62, fs, LIGHT, [1.0, 1.0, 1.0, ease_out(age)]);
            }
            Mode::Accents { choices, sel } => {
                let n = choices.len();
                let (bx, bw) = self.accent_geom(k, n);
                let bh = rc[3] * 1.15;
                let by = rc[1] - bh - 6.0 * dp;
                let e = ease_out_back(age);
                r.shadow(bx, by + 8.0 * dp, bw, bh, 18.0 * dp, 18.0 * dp, [0.0, 0.0, 0.0, 0.35]);
                let mut g = Glass::new(bx, by, bw * lerp(0.4, 1.0, e).min(1.0), bh, 18.0 * dp, dp);
                g.bezel = 16.0 * dp;
                g.refract = 18.0 * dp;
                g.frost = 0.95;
                g.wave = 2.0 * dp;
                g.tint = [0.06, 0.06, 0.1, 0.72];
                g.blob = Some([rc[0], rc[1], rc[2], rc[3], 9.0 * dp, 18.0 * dp]);
                r.glass(&g);
                let cw = (bw - 8.0 * dp) / n as f32;
                let fs = (25.0 * dp).round();
                for (i, c) in choices.iter().enumerate() {
                    let x = bx + 4.0 * dp + i as f32 * cw;
                    if i == sel {
                        r.rect(x + 2.0 * dp, by + 5.0 * dp, cw - 4.0 * dp, bh - 10.0 * dp, 12.0 * dp, [accent[0], accent[1], accent[2], 0.9]);
                    }
                    let col = if i == sel { [0.04, 0.04, 0.07, 1.0] } else { WHITE };
                    t.draw_centered(r, c, x + cw * 0.5, by + bh * 0.5 - fs * 0.64, fs, MEDIUM, col);
                }
            }
            _ => {}
        }
    }

    fn icon_shift(&self, r: &mut Renderer, cx: f32, cy: f32, c: Rgba) {
        let d = self.dp;
        let lw = 2.0 * d;
        let (top, mid, bot) = (cy - 9.0 * d, cy + 0.5 * d, cy + 8.0 * d);
        r.line(cx, top, cx - 9.0 * d, mid, lw, c);
        r.line(cx, top, cx + 9.0 * d, mid, lw, c);
        r.line(cx - 9.0 * d, mid, cx - 4.0 * d, mid, lw, c);
        r.line(cx + 9.0 * d, mid, cx + 4.0 * d, mid, lw, c);
        r.line(cx - 4.0 * d, mid, cx - 4.0 * d, bot, lw, c);
        r.line(cx + 4.0 * d, mid, cx + 4.0 * d, bot, lw, c);
        r.line(cx - 4.0 * d, bot, cx + 4.0 * d, bot, lw, c);
        if self.shift == Shift::Locked {
            r.line(cx - 5.0 * d, bot + 4.0 * d, cx + 5.0 * d, bot + 4.0 * d, lw, c);
        }
    }

    fn icon_backspace(&self, r: &mut Renderer, cx: f32, cy: f32, c: Rgba) {
        let d = self.dp;
        let lw = 1.9 * d;
        let (l, rr, t, b) = (cx - 12.0 * d, cx + 11.0 * d, cy - 8.0 * d, cy + 8.0 * d);
        let tip = l - 0.0;
        let body = cx - 5.0 * d;
        r.line(tip, cy, body, t, lw, c);
        r.line(tip, cy, body, b, lw, c);
        r.line(body, t, rr, t, lw, c);
        r.line(body, b, rr, b, lw, c);
        r.line(rr, t, rr, b, lw, c);
        let (xc, s) = (cx + 3.5 * d, 3.6 * d);
        r.line(xc - s, cy - s, xc + s, cy + s, lw, c);
        r.line(xc - s, cy + s, xc + s, cy - s, lw, c);
    }

    fn icon_globe(&self, r: &mut Renderer, cx: f32, cy: f32, c: Rgba) {
        let d = self.dp;
        let rad = 9.5 * d;
        r.stroke(cx - rad, cy - rad, rad * 2.0, rad * 2.0, rad, 1.8 * d, c);
        r.stroke(cx - rad * 0.45, cy - rad, rad * 0.9, rad * 2.0, rad * 0.45, 1.6 * d, c);
        r.line(cx - rad, cy, cx + rad, cy, 1.6 * d, c);
        r.line(cx, cy - rad, cx, cy + rad, 1.4 * d, c);
    }

    fn icon_return(&self, r: &mut Renderer, cx: f32, cy: f32, c: Rgba) {
        let d = self.dp;
        let lw = 2.0 * d;
        r.line(cx + 9.0 * d, cy - 8.0 * d, cx + 9.0 * d, cy + 2.0 * d, lw, c);
        r.line(cx + 9.0 * d, cy + 2.0 * d, cx - 9.0 * d, cy + 2.0 * d, lw, c);
        r.line(cx - 9.0 * d, cy + 2.0 * d, cx - 4.0 * d, cy - 3.0 * d, lw, c);
        r.line(cx - 9.0 * d, cy + 2.0 * d, cx - 4.0 * d, cy + 7.0 * d, lw, c);
    }
}

impl Keyboard {
    /// Centre de la touche portant `label` (aperçu et tests).
    pub fn debug_key_center(&mut self, label: &str) -> Option<(f32, f32)> {
        self.layout();
        let k = self.keys.iter().find(|k| self.label(&k.kind).to_lowercase() == label.to_lowercase())?;
        Some((k.rect[0] + k.rect[2] * 0.5, k.rect[1] + k.rect[3] * 0.5))
    }
}

/// Réglages partagés entre le service de clavier et l'écran de réglages.
/// Texte blanc cerné d'un halo sombre : lisible sur n'importe quelle appli derrière
/// le clavier transparent (fond blanc comme photo sombre).
#[allow(clippy::too_many_arguments)]
fn ink_text(t: &mut Text, r: &mut Renderer, s: &str, cx: f32, y: f32, fs: f32, font: usize, col: Rgba, dp: f32) {
    let halo = [0.0, 0.0, 0.0, 0.40 * col[3]];
    let o = 0.9 * dp;
    for (ox, oy) in [(o, 0.0), (-o, 0.0), (0.0, o), (0.0, -o), (0.0, 1.6 * dp)] {
        t.draw_centered(r, s, cx + ox, y + oy, fs, font, halo);
    }
    t.draw_centered(r, s, cx, y, fs, font, col);
}

pub mod config {
    use std::path::Path;

    pub struct Config {
        pub theme: usize,
    }

    pub fn load(dir: &Path) -> Config {
        let mut c = Config { theme: 0 };
        if let Ok(s) = std::fs::read_to_string(dir.join("clavier.cfg")) {
            for line in s.lines() {
                if let Some(v) = line.strip_prefix("theme=") {
                    c.theme = v.trim().parse().unwrap_or(0);
                }
            }
        }
        c
    }

    pub fn save(dir: &Path, c: &Config) {
        let _ = std::fs::write(dir.join("clavier.cfg"), format!("theme={}\n", c.theme));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kb() -> Keyboard {
        let mut k = Keyboard::new(2.625);
        k.set_size(1080.0, k.content_height() + 60.0, 2.625, 60.0);
        k.start(Field { auto_caps: true, suggest: true, ..Default::default() });
        k.set_context("", true);
        k.layout();
        k
    }

    fn center(k: &Keyboard, c: &str) -> (f32, f32) {
        let key = k.keys.iter().find(|key| key.kind == Kind::Char(c.into())).expect(c);
        (key.rect[0] + key.rect[2] * 0.5, key.rect[1] + key.rect[3] * 0.5)
    }

    #[test]
    fn majuscule_automatique_puis_minuscule() {
        let mut k = kb();
        let (x, y) = center(&k, "b");
        k.touch_down(1, x, y);
        k.touch_up(1, x, y);
        k.touch_down(2, x, y);
        k.touch_up(2, x, y);
        let commits: Vec<_> = k.take_output().into_iter().filter(|o| matches!(o, Output::Commit(_))).collect();
        assert_eq!(commits, vec![Output::Commit("B".into()), Output::Commit("b".into())]);
    }

    #[test]
    fn rangees_dans_l_ecran() {
        let k = kb();
        for key in &k.keys {
            assert!(key.rect[0] >= 0.0 && key.rect[0] + key.rect[2] <= k.w + 0.5, "{:?}", key.kind);
            assert!(key.rect[1] > 0.0 && key.rect[1] + key.rect[3] <= k.h - k.bottom);
        }
        assert_eq!(k.keys.len(), 10 + 10 + 9 + 5);
    }

    #[test]
    fn suggestion_remplace_le_mot() {
        let mut k = kb();
        k.set_context("Il fait bonjoru", false);
        let slots = k.strip_slots();
        let (x, y) = (slots[1][0] + 10.0, slots[1][1] + 10.0);
        k.touch_down(1, x, y);
        k.touch_up(1, x, y);
        let out = k.take_output();
        assert!(out.contains(&Output::DeleteBefore(7)), "{out:?}");
        assert!(out.contains(&Output::Commit("bonjour ".into())), "{out:?}");
    }
}
