//! Rendu du texte : polices Inter embarquées + police système en secours,
//! rastérisation fontdue et atlas de glyphes à la demande.

use crate::render::{Renderer, Rgba};
use glow::HasContext;
use std::collections::HashMap;

pub const LIGHT: usize = 0;
pub const MEDIUM: usize = 1;
pub const BOLD: usize = 2;
const FALLBACK: usize = 3;

const ATLAS: i32 = 2048;

#[derive(Clone, Copy)]
struct Glyph {
    uv: [f32; 4],
    w: f32,
    h: f32,
    xmin: f32,
    ymin: f32,
    adv: f32,
}

pub struct Text {
    fonts: Vec<fontdue::Font>,
    cache: HashMap<(usize, char, u16), Glyph>,
    tex: Option<glow::Texture>,
    sx: i32,
    sy: i32,
    sh: i32,
}

fn load(bytes: &[u8]) -> Option<fontdue::Font> {
    fontdue::Font::from_bytes(bytes, fontdue::FontSettings { scale: 64.0, ..Default::default() }).ok()
}

impl Text {
    pub fn new() -> Self {
        let mut fonts = vec![
            load(include_bytes!("../assets/fonts/Inter-Light.ttf")).unwrap(),
            load(include_bytes!("../assets/fonts/Inter-Medium.ttf")).unwrap(),
            load(include_bytes!("../assets/fonts/Inter-SemiBold.ttf")).unwrap(),
        ];
        // Police système pour les écritures non latines (noms d'apps, etc.).
        for path in [
            "/system/fonts/Roboto-Regular.ttf",
            "/system/fonts/RobotoStatic-Regular.ttf",
            "/system/fonts/NotoSans-Regular.ttf",
            "/system/fonts/DroidSans.ttf",
        ] {
            if let Some(f) = std::fs::read(path).ok().and_then(|b| load(&b)) {
                fonts.push(f);
                break;
            }
        }
        Text { fonts, cache: HashMap::new(), tex: None, sx: 0, sy: 0, sh: 0 }
    }

    fn atlas(&mut self, gl: &glow::Context) -> glow::Texture {
        if let Some(t) = self.tex {
            return t;
        }
        unsafe {
            let t = gl.create_texture().unwrap();
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            let zero = vec![0u8; (ATLAS * ATLAS) as usize];
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::R8 as i32,
                ATLAS,
                ATLAS,
                0,
                glow::RED,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&zero)),
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            self.tex = Some(t);
            t
        }
    }

    fn pick_font(&self, font: usize, c: char) -> usize {
        if self.fonts[font].lookup_glyph_index(c) != 0 || c == ' ' {
            font
        } else if self.fonts.len() > FALLBACK && self.fonts[FALLBACK].lookup_glyph_index(c) != 0 {
            FALLBACK
        } else {
            font
        }
    }

    fn glyph(&mut self, gl: &glow::Context, font: usize, c: char, size: u16) -> Glyph {
        let font = self.pick_font(font, c);
        if let Some(g) = self.cache.get(&(font, c, size)) {
            return *g;
        }
        let tex = self.atlas(gl);
        let (m, bmp) = self.fonts[font].rasterize(c, size as f32);
        let (w, h) = (m.width as i32, m.height as i32);
        if self.sx + w + 2 > ATLAS {
            self.sx = 0;
            self.sy += self.sh + 2;
            self.sh = 0;
        }
        if self.sy + h + 2 > ATLAS {
            // Atlas plein : on repart de zéro (rare).
            self.cache.clear();
            self.sx = 0;
            self.sy = 0;
            self.sh = 0;
        }
        let (x, y) = (self.sx + 1, self.sy + 1);
        if w > 0 && h > 0 {
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    x,
                    y,
                    w,
                    h,
                    glow::RED,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(&bmp)),
                );
            }
        }
        self.sx += w + 2;
        self.sh = self.sh.max(h);
        let a = ATLAS as f32;
        let g = Glyph {
            uv: [x as f32 / a, y as f32 / a, (x + w) as f32 / a, (y + h) as f32 / a],
            w: w as f32,
            h: h as f32,
            xmin: m.xmin as f32,
            ymin: m.ymin as f32,
            adv: m.advance_width,
        };
        self.cache.insert((font, c, size), g);
        g
    }

    /// Largeur d'une chaîne en px.
    pub fn measure(&self, s: &str, size: f32, font: usize) -> f32 {
        let mut w = 0.0;
        for c in s.chars() {
            let f = self.pick_font(font, c);
            w += self.fonts[f].metrics(c, size.round()).advance_width;
        }
        w
    }

    pub fn ascent(&self, size: f32, font: usize) -> f32 {
        self.fonts[font].horizontal_line_metrics(size).map_or(size * 0.8, |m| m.ascent)
    }

    /// Tronque avec « … » pour tenir dans `max_w`.
    pub fn ellipsize(&self, s: &str, size: f32, font: usize, max_w: f32) -> String {
        if self.measure(s, size, font) <= max_w {
            return s.to_string();
        }
        let mut out: String = String::new();
        let ell = self.measure("…", size, font);
        let mut w = 0.0;
        for c in s.chars() {
            let cw = self.measure(c.encode_utf8(&mut [0; 4]), size, font);
            if w + cw + ell > max_w {
                break;
            }
            out.push(c);
            w += cw;
        }
        out.trim_end().to_string() + "…"
    }

    /// Dessine `s` avec le haut de la ligne en `y`. Retourne la largeur.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, r: &mut Renderer, s: &str, x: f32, y: f32, size: f32, font: usize, color: Rgba) -> f32 {
        let px = size.round().clamp(4.0, 600.0) as u16;
        let base = (y + self.ascent(px as f32, font)).round();
        let mut pen = x.round();
        for c in s.chars() {
            let g = self.glyph(&r.gl, font, c, px);
            if g.w > 0.0 {
                let gx = pen + g.xmin;
                let gy = base - g.ymin - g.h;
                let tex = self.tex.unwrap();
                r.glyph(tex, gx, gy, g.w, g.h, g.uv, color);
            }
            pen += g.adv;
        }
        pen - x
    }

    /// Texte centré horizontalement sur `cx`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_centered(&mut self, r: &mut Renderer, s: &str, cx: f32, y: f32, size: f32, font: usize, color: Rgba) {
        let w = self.measure(s, size.round(), font);
        self.draw(r, s, cx - w * 0.5, y, size, font, color);
    }

    /// Texte centré avec une ombre douce (lisibilité sur le fond).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_shadowed(&mut self, r: &mut Renderer, s: &str, cx: f32, y: f32, size: f32, font: usize, color: Rgba, dp: f32) {
        let sh = [0.0, 0.0, 0.0, 0.22 * color[3]];
        self.draw_centered(r, s, cx, y + 1.0 * dp, size, font, sh);
        self.draw_centered(r, s, cx + 0.8 * dp, y + 0.5 * dp, size, font, sh);
        self.draw_centered(r, s, cx - 0.8 * dp, y + 0.5 * dp, size, font, sh);
        self.draw_centered(r, s, cx, y, size, font, color);
    }
}
