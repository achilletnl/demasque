//! Aperçu hors écran sur PC : fait tourner la vraie interface Prisme
//! (mêmes shaders, même code d'UI) avec ANGLE/SwiftShader et des apps simulées,
//! puis enregistre des captures (accueil, bibliothèque, index, menu, recherche).
//!
//! Usage : cargo run --release --bin preview -- <dossier de sortie>
//! (nécessite Mesa : paquets libegl1, libgles2, libegl-mesa0, libgl1-mesa-dri)

#[cfg(target_os = "android")]
fn main() {}

#[cfg(not(target_os = "android"))]
fn main() {
    desktop::run();
}

#[cfg(not(target_os = "android"))]
mod desktop {
    use glow::HasContext;
    use khronos_egl as egl;
    use prisme::platform::{AppInfo, Platform};
    use prisme::render::Renderer;
    use prisme::text::Text;
    use prisme::ui::Ui;
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    const W: i32 = 1080;
    const H: i32 = 2400;
    const DPI: u32 = 420;

    struct Fake {
        apps: Vec<(&'static str, &'static str)>,
    }

    fn hash(s: &str) -> u32 {
        s.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619))
    }

    fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
        let i = (h * 6.0).floor();
        let f = h * 6.0 - i;
        let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
        match i as i32 % 6 {
            0 => [v, t, p],
            1 => [q, v, p],
            2 => [p, v, t],
            3 => [p, q, v],
            4 => [t, p, v],
            _ => [v, p, q],
        }
    }

    impl Platform for Fake {
        fn own_package(&self) -> &str {
            "com.prisme.launcher"
        }
        fn list_apps(&self) -> Vec<AppInfo> {
            self.apps
                .iter()
                .map(|(l, p)| AppInfo { pkg: p.to_string(), cls: format!("{p}.Main"), label: l.to_string() })
                .collect()
        }
        /// Icône simulée : disque dégradé + motif blanc, façon icône adaptative.
        fn load_icon(&self, pkg: &str, _cls: &str, size: i32) -> Option<Vec<u8>> {
            let h = hash(pkg);
            let hue = (h % 360) as f32 / 360.0;
            let c0 = hsv(hue, 0.75, 0.95);
            let c1 = hsv((hue + 0.08) % 1.0, 0.85, 0.65);
            let shape = h / 360 % 3;
            let n = size as usize;
            let mut out = vec![0u8; n * n * 4];
            for y in 0..n {
                for x in 0..n {
                    let (u, v) = (x as f32 / n as f32 - 0.5, y as f32 / n as f32 - 0.5);
                    let r = (u * u + v * v).sqrt();
                    let a = ((0.5 - r) * n as f32).clamp(0.0, 1.0);
                    let t = (u + v + 1.0) * 0.5;
                    let mut c = [lerp(c0[0], c1[0], t), lerp(c0[1], c1[1], t), lerp(c0[2], c1[2], t)];
                    let inner = match shape {
                        0 => ((0.16 - r).abs() < 0.045) as i32 as f32,
                        1 => (u.abs() < 0.14 && v.abs() < 0.14) as i32 as f32,
                        _ => ((v + 0.12 > 0.0) && (v - 0.14 < 0.0) && u.abs() < (v + 0.14) * 0.7) as i32 as f32,
                    };
                    for k in 0..3 {
                        c[k] = lerp(c[k], 1.0, inner * 0.95);
                    }
                    let i = (y * n + x) * 4;
                    for k in 0..3 {
                        out[i + k] = (c[k] * a * 255.0) as u8;
                    }
                    out[i + 3] = (a * 255.0) as u8;
                }
            }
            Some(out)
        }
        fn launch(&self, pkg: &str, _cls: &str) -> bool {
            println!("lancement : {pkg}");
            true
        }
        fn open(&self, action: &str, uri: Option<&str>) -> bool {
            println!("ouverture : {action} {uri:?}");
            true
        }
        fn expand_notifications(&self) {
            println!("notifications");
        }
        fn battery(&self) -> Option<(i32, bool)> {
            Some((78, false))
        }
        fn haptic(&self, _ms: i64) {}
        fn system_dimen(&self, name: &str) -> i32 {
            match name {
                "status_bar_height" => 63,
                "navigation_bar_height" => 50,
                _ => 0,
            }
        }
        fn show_keyboard(&self, show: bool) {
            println!("clavier : {show}");
        }
    }

    fn lerp(a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * t
    }

    struct Ctx {
        ui: Ui,
        r: Renderer,
        text: Text,
        p: Fake,
        last: Instant,
        out: String,
    }

    impl Ctx {
        fn frames(&mut self, secs: f32) {
            let end = Instant::now() + Duration::from_secs_f32(secs);
            loop {
                let now = Instant::now();
                let dt = now.duration_since(self.last).as_secs_f32().min(0.05);
                self.last = now;
                self.ui.set_metrics(W, H, Some(DPI), &self.p);
                self.r.resize(W, H);
                self.ui.update(dt, &self.p, &mut self.r);
                self.ui.draw(&mut self.r, &mut self.text);
                if now >= end {
                    break;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        }

        fn shot(&mut self, name: &str) {
            save_ppm(&self.r.gl, W, H, &format!("{}/{name}.ppm", self.out));
        }

        fn dp(&self) -> f32 {
            self.ui.dp
        }
    }

    /// Contexte GLES 3 hors écran (Mesa « surfaceless », rendu logiciel llvmpipe).
    /// Le contexte EGL vit jusqu'à la fin du programme.
    pub fn make_gl(w: i32, h: i32) -> glow::Context {
        let lib = unsafe { libloading::Library::new("libEGL.so.1") }.expect("libEGL");
        let egl = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required_from(lib) }.expect("EGL 1.5");
        // Mesa « surfaceless » : rendu logiciel llvmpipe, sans serveur graphique.
        let attrs: [egl::Attrib; 1] = [egl::NONE as egl::Attrib];
        let display = unsafe { egl.get_platform_display(0x31DD, std::ptr::null_mut(), &attrs) }.expect("display");
        egl.initialize(display).expect("init");
        let cfg = egl
            .choose_first_config(
                display,
                &[
                    egl::RED_SIZE,
                    8,
                    egl::GREEN_SIZE,
                    8,
                    egl::BLUE_SIZE,
                    8,
                    egl::ALPHA_SIZE,
                    8,
                    egl::RENDERABLE_TYPE,
                    egl::OPENGL_ES3_BIT,
                    egl::SURFACE_TYPE,
                    egl::PBUFFER_BIT,
                    egl::NONE,
                ],
            )
            .unwrap()
            .expect("config");
        let surf = egl
            .create_pbuffer_surface(display, cfg, &[egl::WIDTH, w, egl::HEIGHT, h, egl::NONE])
            .expect("pbuffer");
        let ctx = egl
            .create_context(display, cfg, None, &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE])
            .expect("context");
        egl.make_current(display, Some(surf), Some(surf), Some(ctx)).unwrap();
        let gl = unsafe {
            glow::Context::from_loader_function(|n| {
                egl.get_proc_address(n).map_or(std::ptr::null(), |f| f as *const c_void)
            })
        };
        std::mem::forget(egl);
        gl
    }

    /// Enregistre l'image affichée (w × h) en PPM.
    pub fn save_ppm(gl: &glow::Context, w: i32, h: i32, path: &str) {
        let mut buf = vec![0u8; (w * h * 4) as usize];
        unsafe {
            gl.finish();
            gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut buf)));
        }
        let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
        for y in (0..h).rev() {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                ppm.extend_from_slice(&buf[i..i + 3]);
            }
        }
        std::fs::write(path, ppm).unwrap();
        println!("capture : {path}");
    }

    pub fn run() {
        let args: Vec<String> = std::env::args().collect();
        let out = args.get(1).cloned().unwrap_or_else(|| "apercu".into());
        std::fs::create_dir_all(&out).unwrap();
        match args.get(2).map(String::as_str) {
            Some("clavier") => clavier(&out),
            Some("web") => web(&out),
            _ => launcher(out),
        }
    }

    /// Pixels RGBA de l'image affichée, ligne du haut en premier.
    fn read_rgba(gl: &glow::Context, w: i32, h: i32) -> Vec<u8> {
        let mut buf = vec![0u8; (w * h * 4) as usize];
        unsafe {
            gl.finish();
            gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut buf)));
        }
        let row = (w * 4) as usize;
        let mut out = vec![0u8; buf.len()];
        for y in 0..h as usize {
            out[y * row..(y + 1) * row].copy_from_slice(&buf[(h as usize - 1 - y) * row..(h as usize - y) * row]);
        }
        out
    }

    /// Fausse page web (article de journal) dessinée avec le moteur Prisme.
    fn fake_page(r: &mut Renderer, t: &mut Text, dp: f32, top: f32) -> Vec<u8> {
        use prisme::render::Glass;
        let _ = Glass::new;
        let (w, h) = (W as f32, H as f32);
        r.backdrop = None;
        r.render_wallpaper(0.0, &[[1.0; 3]; 5]);
        r.begin_frame(1.0);
        r.rect(0.0, 0.0, w, h, 0.0, [0.98, 0.98, 0.97, 1.0]);
        r.rect(0.0, top, w, 64.0 * dp, 0.0, [0.08, 0.10, 0.16, 1.0]);
        t.draw(r, "Le Quotidien", 18.0 * dp, top + 16.0 * dp, 26.0 * dp, prisme::text::BOLD, [1.0; 4]);
        let mut y = top + 84.0 * dp;
        t.draw(r, "Le verre liquide envahit", 18.0 * dp, y, 30.0 * dp, prisme::text::BOLD, [0.1, 0.1, 0.12, 1.0]);
        y += 40.0 * dp;
        t.draw(r, "nos écrans de téléphone", 18.0 * dp, y, 30.0 * dp, prisme::text::BOLD, [0.1, 0.1, 0.12, 1.0]);
        y += 56.0 * dp;
        // Grande photo : dégradé coloré.
        let ph = 230.0 * dp;
        for i in 0..40 {
            let k = i as f32 / 40.0;
            r.rect(0.0, y + k * ph, w, ph / 40.0 + 1.0, 0.0, [0.95 - 0.5 * k, 0.45 + 0.3 * k, 0.25 + 0.6 * k, 1.0]);
        }
        r.rect(w * 0.55, y + 40.0 * dp, 120.0 * dp, 120.0 * dp, 60.0 * dp, [1.0, 0.9, 0.4, 1.0]);
        y += ph + 22.0 * dp;
        let words = "Les interfaces deviennent translucides et réfractent ce qui se trouve derrière elles comme une goutte";
        for line in 0..22 {
            let n = words.chars().count() - (line * 7) % 30;
            let l: String = words.chars().take(n).collect();
            let l = l.as_str();
            t.draw(r, l, 18.0 * dp, y, 16.0 * dp, prisme::text::MEDIUM, [0.2, 0.2, 0.22, 1.0]);
            y += 27.0 * dp;
            if line % 6 == 5 {
                y += 14.0 * dp;
                r.rect(18.0 * dp, y, w - 36.0 * dp, 120.0 * dp, 18.0 * dp, [0.2 + 0.1 * line as f32 % 0.6, 0.5, 0.85, 1.0]);
                y += 136.0 * dp;
            }
        }
        r.end_frame();
        read_rgba(&r.gl, W, H)
    }

    /// Recadre et réduit `page` (W×H) à `rect` × `scale` (au plus proche).
    fn crop(page: &[u8], rect: [f32; 4], scale: f32) -> (Vec<u8>, i32, i32) {
        let (dw, dh) = (((rect[2] * scale) as i32).max(1), ((rect[3] * scale) as i32).max(1));
        let mut out = vec![0u8; (dw * dh * 4) as usize];
        for y in 0..dh {
            for x in 0..dw {
                let sx = ((rect[0] + x as f32 / scale) as i32).clamp(0, W - 1);
                let sy = ((rect[1] + y as f32 / scale) as i32).clamp(0, H - 1);
                let si = ((sy * W + sx) * 4) as usize;
                let di = ((y * dw + x) * 4) as usize;
                out[di..di + 4].copy_from_slice(&page[si..si + 4]);
            }
        }
        (out, dw, dh)
    }

    /// Prisme Web : accueil, page avec barre en verre, saisie, menu, onglets.
    fn web(out: &str) {
        use prisme::web::{Browser, Cmd};
        let dp = DPI as f32 / 160.0;
        let gl = make_gl(W, H);
        let mut r = Renderer::new(gl);
        r.resize(W, H);
        let mut text = Text::new();
        let top = 63.0;
        let page = fake_page(&mut r, &mut text, dp, top);
        let mut b = Browser::new(None, dp);
        b.set_metrics(W as f32, H as f32, dp);
        b.set_insets(top, 50.0, 0.0);
        let mut web_visible = false;
        // Exécute les commandes comme le ferait l'activité Android.
        let pump = |b: &mut Browser, r: &mut Renderer, web_visible: &mut bool| {
            for c in b.take_cmds() {
                match c {
                    Cmd::Snapshot { tag, rect, scale } => {
                        let (px, w, h) = crop(&page, rect, scale);
                        b.on_snapshot(r, tag, &px, w, h, rect);
                    }
                    Cmd::WebVisible(v) => *web_visible = v,
                    _ => {}
                }
            }
        };
        let shot = |b: &mut Browser, r: &mut Renderer, text: &mut Text, secs: f32, name: &str, web_visible: &mut bool| {
            let end = Instant::now() + Duration::from_secs_f32(secs);
            let mut last = Instant::now();
            loop {
                let now = Instant::now();
                b.update(now.duration_since(last).as_secs_f32());
                last = now;
                pump(b, r, web_visible);
                b.draw(r, text);
                if now >= end {
                    break;
                }
            }
            // Composition : calque (prémultiplié) au-dessus de la page si elle est visible.
            let ov = read_rgba(&r.gl, W, H);
            let mut ppm = format!("P6\n{W} {H}\n255\n").into_bytes();
            for i in 0..(W * H) as usize {
                let a = ov[i * 4 + 3] as f32 / 255.0;
                for k in 0..3 {
                    let bg = if *web_visible { page[i * 4 + k] as f32 } else { 0.0 };
                    ppm.push((ov[i * 4 + k] as f32 + bg * (1.0 - a)).min(255.0) as u8);
                }
            }
            let path = format!("{out}/{name}.ppm");
            std::fs::write(&path, ppm).unwrap();
            println!("capture : {path}");
        };
        shot(&mut b, &mut r, &mut text, 0.8, "w1-accueil", &mut web_visible);
        b.navigate("lequotidien.fr/article");
        let id = 1;
        b.page_started(id, "https://www.lequotidien.fr/article");
        b.progress(id, 60.0);
        shot(&mut b, &mut r, &mut text, 0.4, "w2-chargement", &mut web_visible);
        b.page_finished(id, "https://www.lequotidien.fr/article", "Le verre liquide envahit nos écrans");
        b.url_changed(id, "https://www.lequotidien.fr/article", true, false);
        shot(&mut b, &mut r, &mut text, 0.5, "w3-page", &mut web_visible);
        b.scrolled(id, 200.0);
        shot(&mut b, &mut r, &mut text, 0.7, "w4-barre-repliee", &mut web_visible);
        b.scrolled(id, -200.0);
        shot(&mut b, &mut r, &mut text, 0.6, "w4b", &mut web_visible);
        // Saisie.
        let (w, h) = (W as f32, H as f32);
        b.touch_down(1, w * 0.5, h - 50.0 - 14.0 * dp - 27.0 * dp);
        b.touch_up(1, w * 0.5, h - 50.0 - 14.0 * dp - 27.0 * dp);
        b.set_insets(top, 50.0, 820.0);
        b.text_commit("le");
        shot(&mut b, &mut r, &mut text, 0.5, "w5-saisie", &mut web_visible);
        b.back();
        b.set_insets(top, 50.0, 0.0);
        shot(&mut b, &mut r, &mut text, 0.4, "w5b", &mut web_visible);
        // Menu.
        let mx = w - 12.0 * dp - 27.0 * dp;
        let my = h - 50.0 - 14.0 * dp - 27.0 * dp;
        b.touch_down(2, mx, my);
        b.touch_up(2, mx, my);
        shot(&mut b, &mut r, &mut text, 0.6, "w6-menu", &mut web_visible);
        b.back();
        shot(&mut b, &mut r, &mut text, 0.5, "w6b", &mut web_visible);
        // Onglets.
        let tx = w - 12.0 * dp - 108.0 * dp - 8.0 * dp + 27.0 * dp;
        b.touch_down(3, tx, my);
        b.touch_up(3, tx, my);
        shot(&mut b, &mut r, &mut text, 0.7, "w7-onglets", &mut web_visible);
    }

    /// Fond d'appli simulé derrière le clavier transparent (0 = conversation claire, 1 = photo).
    fn app_bg(kind: u32, x: i32, y: i32, w: i32, h: i32) -> [f32; 3] {
        let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
        if kind == 0 {
            // Bulles de messages sur fond clair.
            let bubble = |x0: f32, y0: f32, x1: f32, y1: f32| fx > x0 && fx < x1 && fy > y0 && fy < y1;
            if bubble(0.05, 0.08, 0.62, 0.2) || bubble(0.05, 0.52, 0.5, 0.64) {
                [0.89, 0.89, 0.92]
            } else if bubble(0.4, 0.28, 0.95, 0.44) || bubble(0.55, 0.72, 0.95, 0.84) {
                [0.20, 0.47, 0.98]
            } else {
                [0.97, 0.97, 0.98]
            }
        } else {
            // Coucher de soleil sur la mer.
            let sun = ((fx - 0.7).powi(2) + ((fy - 0.35) * h as f32 / w as f32).powi(2)).sqrt();
            if sun < 0.12 {
                [1.0, 0.86, 0.45]
            } else if fy < 0.55 {
                [0.95 - 0.4 * fy, 0.45 + 0.2 * fy, 0.35 + 0.5 * fy]
            } else {
                [0.08, 0.20 + 0.1 * fx, 0.35 + 0.15 * (fy * 40.0).sin().abs() * 0.3]
            }
        }
    }

    /// Enregistre le calque (prémultiplié) composé sur un fond d'appli simulé.
    fn save_over(gl: &glow::Context, w: i32, h: i32, kind: u32, path: &str) {
        let ov = read_rgba(gl, w, h);
        let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let a = ov[i + 3] as f32 / 255.0;
                let bg = app_bg(kind, x, y, w, h);
                for k in 0..3 {
                    ppm.push((ov[i + k] as f32 + bg[k] * 255.0 * (1.0 - a)).clamp(0.0, 255.0) as u8);
                }
            }
        }
        std::fs::write(path, ppm).unwrap();
        println!("capture : {path}");
    }

    /// Prisme Clavier : quelques états typiques.
    fn clavier(out: &str) {
        use prisme::clavier::{Field, Keyboard, Output};
        let dp = DPI as f32 / 160.0;
        let bottom = 48.0;
        let mut kb = Keyboard::new(dp);
        let kh = (kb.content_height() + bottom) as i32;
        let gl = make_gl(W, kh);
        let mut r = Renderer::new(gl);
        let mut text = Text::new();
        r.resize(W, kh);
        kb.set_size(W as f32, kh as f32, dp, bottom);
        kb.start(Field { action: "Envoyer".into(), auto_caps: true, suggest: true, ..Default::default() });
        // Petit champ simulé : on applique les sorties du clavier.
        let mut field = String::from("Salut ! On se voit ");
        let apply = |kb: &mut Keyboard, field: &mut String| {
            for o in kb.take_output() {
                match o {
                    Output::Commit(s) => field.push_str(&s),
                    Output::DeleteBefore(n) => {
                        for _ in 0..n {
                            field.pop();
                        }
                    }
                    Output::Key(prisme::clavier::KEY_DEL) => {
                        field.pop();
                    }
                    _ => {}
                }
            }
            let caps = field.trim_end().ends_with(['.', '!', '?']) || field.is_empty();
            kb.set_context(field, caps);
        };
        let frames = |kb: &mut Keyboard, r: &mut Renderer, text: &mut Text, secs: f32| {
            let end = Instant::now() + Duration::from_secs_f32(secs);
            let mut last = Instant::now();
            loop {
                let now = Instant::now();
                kb.update(now.duration_since(last).as_secs_f32());
                last = now;
                kb.draw(r, text);
                if now >= end {
                    break;
                }
            }
        };
        apply(&mut kb, &mut field);
        // Tape « demaib » (faute de frappe) lettre par lettre.
        for c in ["d", "e", "m", "a", "i", "b"] {
            let (x, y) = kb.debug_key_center(c).unwrap();
            kb.touch_down(1, x, y);
            kb.touch_up(1, x, y);
            apply(&mut kb, &mut field);
        }
        frames(&mut kb, &mut r, &mut text, 0.3);
        save_over(&r.gl, W, kh, 0, &format!("{out}/k1-suggestions.ppm"));
        println!("champ : {field:?}");
        // Bulle d'aperçu sur « z ».
        let (x, y) = kb.debug_key_center("z").unwrap();
        kb.touch_down(2, x, y);
        frames(&mut kb, &mut r, &mut text, 0.2);
        save_over(&r.gl, W, kh, 1, &format!("{out}/k2-bulle.ppm"));
        kb.touch_cancel();
        // Appui long sur « e » : accents.
        let (x, y) = kb.debug_key_center("e").unwrap();
        kb.touch_down(3, x, y);
        frames(&mut kb, &mut r, &mut text, 0.6);
        kb.touch_move(3, x + 60.0, y - 140.0);
        frames(&mut kb, &mut r, &mut text, 0.1);
        save_over(&r.gl, W, kh, 0, &format!("{out}/k3-accents.ppm"));
        kb.touch_up(3, x + 60.0, y - 140.0);
        apply(&mut kb, &mut field);
        // Chiffres.
        let (x, y) = kb.debug_key_center("123").unwrap();
        kb.touch_down(4, x, y);
        kb.touch_up(4, x, y);
        frames(&mut kb, &mut r, &mut text, 0.4);
        save_over(&r.gl, W, kh, 1, &format!("{out}/k4-chiffres.ppm"));
        println!("champ : {field:?}");
    }

    fn launcher(out: String) {

        let gl = make_gl(W, H);
        println!("GL : {}", unsafe { gl.get_parameter_string(glow::RENDERER) });

        let p = Fake {
            apps: vec![
                ("Téléphone", "com.google.android.dialer"),
                ("Messages", "com.google.android.apps.messaging"),
                ("Chrome", "com.android.chrome"),
                ("Appareil photo", "com.google.android.camera"),
                ("Photos", "com.google.android.apps.photos"),
                ("Gmail", "com.google.android.gm"),
                ("Maps", "com.google.android.apps.maps"),
                ("YouTube", "com.google.android.youtube"),
                ("Horloge", "com.google.android.deskclock"),
                ("Play Store", "com.android.vending"),
                ("Paramètres", "com.android.settings"),
                ("Agenda", "com.google.android.calendar"),
                ("Calculatrice", "com.google.android.calculator"),
                ("Spotify", "com.spotify.music"),
                ("WhatsApp", "com.whatsapp"),
                ("Instagram", "com.instagram.android"),
                ("Netflix", "com.netflix.mediaclient"),
                ("Banque", "fr.banque.mobile"),
                ("Météo", "fr.meteo"),
                ("Drive", "com.google.android.apps.docs"),
                ("Fichiers", "com.google.android.apps.nbu.files"),
                ("Contacts", "com.google.android.contacts"),
                ("Discord", "com.discord"),
                ("TikTok", "com.zhiliaoapp.musically"),
                ("Uber", "com.ubercab"),
                ("Deezer", "deezer.android.app"),
                ("SNCF Connect", "com.vsct.vsc.mobile.horaireetresa"),
                ("Leboncoin", "fr.leboncoin"),
                ("Doctolib", "fr.doctolib.www"),
                ("Waze", "com.waze"),
                ("Notes", "com.google.android.keep"),
                ("Enregistreur", "com.google.android.apps.recorder"),
                ("Ameli", "fr.cnamts.it.activity"),
                ("Vinted", "fr.vinted"),
                ("Lecteur PDF", "com.adobe.reader"),
                ("Strava", "com.strava"),
                ("Zoom", "us.zoom.videomeetings"),
                ("Outlook", "com.microsoft.office.outlook"),
                ("Signal", "org.thoughtcrime.securesms"),
                ("Telegram", "org.telegram.messenger"),
                ("Lydia", "com.lydia"),
                ("France Info", "fr.francetv.apps.info"),
                ("Kindle", "com.amazon.kindle"),
                ("Amazon", "com.amazon.mShop.android.shopping"),
                ("Google Wallet", "com.google.android.apps.walletnfcrel"),
                ("Snapchat", "com.snapchat.android"),
                ("Google", "com.google.android.googlequicksearchbox"),
            ],
        };

        let cfg_dir = std::path::PathBuf::from(&out).join("cfg");
        let _ = std::fs::remove_dir_all(&cfg_dir);
        std::fs::create_dir_all(&cfg_dir).unwrap();
        let mut c = Ctx {
            ui: Ui::new(Some(cfg_dir)),
            r: Renderer::new(gl),
            text: Text::new(),
            p,
            last: Instant::now(),
            out,
        };
        c.ui.set_metrics(W, H, Some(DPI), &c.p);
        c.ui.refresh_apps(&c.p);
        c.frames(0.3);
        c.ui.on_resume(&c.p);
        c.frames(0.22);
        c.shot("a1-entree");
        c.frames(2.0);
        c.shot("1-accueil");
        let dp = c.dp();
        let (w, h) = (W as f32, H as f32);
        let top = 63.0;

        // Toucher le fond : onde à la surface du verre et du fond.
        c.ui.pointer_down(9, w * 0.5, h * 0.52);
        c.ui.pointer_up(9, w * 0.5, h * 0.52, &c.p);
        c.frames(0.15);
        c.ui.pointer_down(10, w * 0.3, h * 0.68);
        c.ui.pointer_up(10, w * 0.3, h * 0.68, &c.p);
        c.frames(0.2);
        c.shot("a2-onde");
        c.frames(2.5);

        // Appui long sur une icône du dock : menu avec flou.
        let dock_cy = h - 50.0 - 12.0 * dp - 45.0 * dp;
        let dock_x = w * 0.5 - 92.0 * dp;
        c.ui.pointer_down(1, dock_x, dock_cy);
        c.frames(0.25);
        c.shot("a3-dock-goutte");
        c.frames(0.2);
        c.shot("a4-menu-goutte");
        c.frames(0.6);
        c.shot("2-menu-accueil");
        c.ui.pointer_up(1, dock_x, dock_cy, &c.p);
        c.ui.key_back(&c.p);
        c.frames(0.5);

        // Glisser vers le haut -> bibliothèque.
        c.ui.pointer_down(2, w * 0.5, h * 0.62);
        for k in 1..=8 {
            c.ui.pointer_move(2, w * 0.5, h * 0.62 - k as f32 * 60.0, &c.p);
            c.frames(0.01);
        }
        c.shot("a5-feuille");
        c.ui.pointer_up(2, w * 0.5, h * 0.62 - 480.0, &c.p);
        c.frames(1.3);
        c.shot("3-bibliotheque");

        // Défilement : les icônes passent sous la barre de recherche en verre.
        c.ui.pointer_down(3, w * 0.4, h * 0.6);
        for k in 1..=6 {
            c.ui.pointer_move(3, w * 0.4, h * 0.6 - k as f32 * 40.0, &c.p);
            c.frames(0.01);
        }
        c.shot("4-defilement");
        c.ui.pointer_up(3, w * 0.4, h * 0.6 - 240.0, &c.p);
        c.frames(1.0);

        // Index alphabétique.
        let sx = w - 15.0 * dp;
        c.ui.pointer_down(4, sx, h * 0.55);
        c.frames(0.4);
        c.shot("5-index");
        c.ui.pointer_up(4, sx, h * 0.55, &c.p);
        c.frames(0.5);
        // Remonte en haut de la liste.
        c.ui.pointer_down(5, sx, top + 90.0 * dp);
        c.frames(0.2);
        c.ui.pointer_up(5, sx, top + 90.0 * dp, &c.p);
        c.frames(0.5);

        // Appui long sur une app de la bibliothèque.
        let cw = (w - 38.0 * dp) / 4.0;
        let ax = 12.0 * dp + cw * 1.5;
        let ay = top + 70.0 * dp + 4.0 * dp + 44.0 * dp + 34.0 * dp;
        c.ui.pointer_down(6, ax, ay);
        c.frames(0.9);
        c.shot("6-menu-app");
        c.ui.pointer_up(6, ax, ay, &c.p);
        c.ui.key_back(&c.p);
        c.frames(0.5);

        // Recherche.
        c.ui.pointer_down(7, w * 0.5, top + 35.0 * dp);
        c.ui.pointer_up(7, w * 0.5, top + 35.0 * dp, &c.p);
        for ch in "ma".chars() {
            c.ui.key_char(ch);
        }
        c.frames(0.5);
        c.shot("7-recherche");
        c.ui.key_back(&c.p);
        c.ui.key_back(&c.p);
        c.ui.key_back(&c.p);
        c.frames(1.2);

        // Glisser horizontalement : fonds suivants.
        for (k, name) in ["8-ocean", "9-braise", "10-jade", "11-minuit", "12-rose"].iter().enumerate() {
            let id = 20 + k as i32;
            c.ui.pointer_down(id, w * 0.8, h * 0.45);
            for s in 1..=5 {
                c.ui.pointer_move(id, w * 0.8 - s as f32 * 90.0, h * 0.45, &c.p);
            }
            c.ui.pointer_up(id, w * 0.8 - 450.0, h * 0.45, &c.p);
            c.frames(2.4);
            c.shot(name);
        }

        // Lancement : une goutte jaillit de l'icône et remplit l'écran.
        let gy = top + 26.0 * dp + 170.0 * dp + 30.0 * dp + 40.0 * dp;
        let gx = (w - 20.0 * dp) / 4.0 * 1.5 + 10.0 * dp;
        c.ui.pointer_down(40, gx, gy);
        c.frames(0.1);
        c.ui.pointer_up(40, gx, gy, &c.p);
        c.frames(0.2);
        c.shot("a6-lancement");
    }
}
