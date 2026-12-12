//! Moteur de rendu OpenGL ES 3 : lot de primitives d'interface, fond procédural,
//! chaîne de flou et passes de verre liquide.

use crate::shaders::*;
use glow::HasContext;

pub type Rgba = [f32; 4];

#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    pos: [f32; 2],
    uv: [f32; 2],
    local: [f32; 2],
    half: [f32; 2],
    color: [f32; 4],
    params: [f32; 4],
}

/// Cible de rendu hors écran.
struct Target {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    w: i32,
    h: i32,
}

/// Paramètres d'un panneau de verre liquide.
#[derive(Clone, Copy)]
pub struct Glass {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    /// Largeur du biseau réfractif (px).
    pub bezel: f32,
    /// Amplitude du déplacement de réfraction (px).
    pub refract: f32,
    /// 0 = verre clair, 1 = verre dépoli.
    pub frost: f32,
    pub tint: Rgba,
    pub alpha: f32,
    pub light: f32,
    /// Amplitude de la houle dans le verre (px).
    pub wave: f32,
    /// Second rectangle fusionné en douceur : x, y, l, h, rayon, douceur.
    pub blob: Option<[f32; 6]>,
}

impl Glass {
    pub fn new(x: f32, y: f32, w: f32, h: f32, radius: f32, dp: f32) -> Self {
        Glass {
            x,
            y,
            w,
            h,
            radius,
            bezel: 16.0 * dp,
            refract: 22.0 * dp,
            frost: 0.55,
            tint: [1.0, 1.0, 1.0, 0.06],
            alpha: 1.0,
            light: 1.0,
            wave: 1.4 * dp,
            blob: None,
        }
    }
}

/// Emplacement d'une icône dans un atlas.
#[derive(Clone, Copy, Debug)]
pub struct IconSlot {
    pub page: usize,
    pub uv: [f32; 4],
}

pub const ICON_PX: i32 = 160;
const ICON_CELL: i32 = 170;
const ICON_PAGE: i32 = 2040;

struct IconPage {
    tex: glow::Texture,
    next: i32,
    dirty: bool,
}

/// Transformation simple (échelle autour d'un point + translation) appliquée
/// aux primitives : sert aux transitions de l'écran d'accueil.
#[derive(Clone, Copy)]
pub struct Xform {
    pub s: f32,
    pub cx: f32,
    pub cy: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Xform {
    pub const ID: Xform = Xform { s: 1.0, cx: 0.0, cy: 0.0, tx: 0.0, ty: 0.0 };
    #[inline]
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.cx) * self.s + self.cx + self.tx, (y - self.cy) * self.s + self.cy + self.ty)
    }
}

pub struct Renderer {
    pub gl: glow::Context,
    ui_prog: glow::Program,
    glass_prog: glow::Program,
    wall_prog: glow::Program,
    blit_prog: glow::Program,
    down_prog: glow::Program,
    blur_prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    ebo: glow::Buffer,
    empty_vao: glow::VertexArray,
    glass_vao: glow::VertexArray,
    glass_vbo: glow::Buffer,
    white: glow::Texture,
    verts: Vec<Vertex>,
    idx: Vec<u32>,
    cur_tex: Option<glow::Texture>,
    pub w: i32,
    pub h: i32,
    /// Fond d'écran (demi-résolution).
    wall: Option<Target>,
    /// Image principale : toute l'interface y est dessinée, puis copiée à l'écran.
    main: Option<Target>,
    /// Arrière-plan capturé (net, léger flou, flou fort) que le verre réfracte.
    back: Option<Target>,
    soft: Option<Target>,
    blur_a: Option<Target>,
    blur_b: Option<Target>,
    /// Taille d'un dp en px (épaisseur des liserés).
    pub dp: f32,
    /// Direction de la lumière (repère GL), animée par l'interface.
    pub light_dir: [f32; 2],
    /// Temps de la houle (s).
    pub time: f32,
    /// Inclinaison du téléphone (fait tanguer le liquide).
    pub tilt: [f32; 2],
    /// Ondes de toucher : x, y (repère écran, haut-gauche), âge (s), force.
    pub ripples: [[f32; 4]; 6],
    /// Décalage de parallaxe du fond (fraction d'écran).
    pub parallax: [f32; 2],
    /// Multiplie la houle de tous les verres (liquide agité).
    pub wave_gain: f32,
    /// Arrière-plan externe (ex. capture d'une page web) et sa place à l'écran
    /// (x, y, l, h en px, origine en haut à gauche). Utilisé en mode calque.
    pub backdrop: Option<(glow::Texture, [f32; 4])>,
    copy_prog: glow::Program,
    /// Quelque chose a été dessiné depuis la dernière capture (sinon on la saute).
    fresh: bool,
    icon_pages: Vec<IconPage>,
    pub alpha: f32,
    pub xf: Xform,
    clip: Option<[i32; 4]>,
}

unsafe fn compile(gl: &glow::Context, vs: &str, fs: &str) -> glow::Program {
    let prog = gl.create_program().expect("program");
    let mut shaders = vec![];
    for (kind, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
        let s = gl.create_shader(kind).expect("shader");
        gl.shader_source(s, src);
        gl.compile_shader(s);
        if !gl.get_shader_compile_status(s) {
            log::error!("Erreur shader : {}", gl.get_shader_info_log(s));
        }
        gl.attach_shader(prog, s);
        shaders.push(s);
    }
    gl.link_program(prog);
    if !gl.get_program_link_status(prog) {
        log::error!("Erreur liaison : {}", gl.get_program_info_log(prog));
    }
    for s in shaders {
        gl.detach_shader(prog, s);
        gl.delete_shader(s);
    }
    prog
}

unsafe fn make_target(gl: &glow::Context, w: i32, h: i32) -> Target {
    let tex = gl.create_texture().unwrap();
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGBA8 as i32,
        w,
        h,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(None),
    );
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    let fbo = gl.create_framebuffer().unwrap();
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
    Target { fbo, tex, w, h }
}

unsafe fn free_target(gl: &glow::Context, t: Target) {
    gl.delete_framebuffer(t.fbo);
    gl.delete_texture(t.tex);
}

impl Renderer {
    pub fn new(gl: glow::Context) -> Self {
        unsafe {
            let ui_prog = compile(&gl, UI_VS, UI_FS);
            let glass_prog = compile(&gl, GLASS_VS, &GLASS_FS.replace("//RIPPLE", RIPPLE_GLSL));
            let wall_prog = compile(&gl, FULLSCREEN_VS, WALLPAPER_FS);
            let blit_prog = compile(&gl, FULLSCREEN_VS, &BLIT_FS.replace("//RIPPLE", RIPPLE_GLSL));
            let down_prog = compile(&gl, FULLSCREEN_VS, DOWN_FS);
            let blur_prog = compile(&gl, FULLSCREEN_VS, BLUR_FS);
            let copy_prog = compile(&gl, FULLSCREEN_VS, COPY_FS);

            let vao = gl.create_vertex_array().unwrap();
            let vbo = gl.create_buffer().unwrap();
            let ebo = gl.create_buffer().unwrap();
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
            let stride = std::mem::size_of::<Vertex>() as i32;
            let comps = [2, 2, 2, 2, 4, 4];
            let mut off = 0;
            for (i, c) in comps.iter().enumerate() {
                gl.enable_vertex_attrib_array(i as u32);
                gl.vertex_attrib_pointer_f32(i as u32, *c, glow::FLOAT, false, stride, off);
                off += c * 4;
            }
            gl.bind_vertex_array(None);

            let glass_vao = gl.create_vertex_array().unwrap();
            let glass_vbo = gl.create_buffer().unwrap();
            gl.bind_vertex_array(Some(glass_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(glass_vbo));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);
            gl.bind_vertex_array(None);

            let empty_vao = gl.create_vertex_array().unwrap();

            let white = gl.create_texture().unwrap();
            gl.bind_texture(glow::TEXTURE_2D, Some(white));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                1,
                1,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&[255, 255, 255, 255])),
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);

            Renderer {
                gl,
                ui_prog,
                glass_prog,
                wall_prog,
                blit_prog,
                down_prog,
                blur_prog,
                vao,
                vbo,
                ebo,
                empty_vao,
                glass_vao,
                glass_vbo,
                white,
                verts: Vec::with_capacity(16384),
                idx: Vec::with_capacity(24576),
                cur_tex: None,
                w: 1,
                h: 1,
                wall: None,
                main: None,
                back: None,
                soft: None,
                blur_a: None,
                blur_b: None,
                dp: 2.0,
                light_dir: [-0.5, 0.86],
                time: 0.0,
                tilt: [0.0; 2],
                ripples: [[0.0; 4]; 6],
                parallax: [0.0; 2],
                wave_gain: 1.0,
                backdrop: None,
                copy_prog,
                fresh: true,
                icon_pages: vec![],
                alpha: 1.0,
                xf: Xform::ID,
                clip: None,
            }
        }
    }

    /// Ajuste les cibles hors écran à la taille de la surface.
    pub fn resize(&mut self, w: i32, h: i32) {
        if w == self.w && h == self.h && self.main.is_some() {
            return;
        }
        self.w = w.max(1);
        self.h = h.max(1);
        unsafe {
            for t in [
                self.wall.take(),
                self.main.take(),
                self.back.take(),
                self.soft.take(),
                self.blur_a.take(),
                self.blur_b.take(),
            ]
            .into_iter()
            .flatten()
            {
                free_target(&self.gl, t);
            }
            let (w, h) = (self.w, self.h);
            self.wall = Some(make_target(&self.gl, (w / 2).max(1), (h / 2).max(1)));
            self.main = Some(make_target(&self.gl, w, h));
            self.back = Some(make_target(&self.gl, w, h));
            self.soft = Some(make_target(&self.gl, (w / 4).max(1), (h / 4).max(1)));
            self.blur_a = Some(make_target(&self.gl, (w / 8).max(1), (h / 8).max(1)));
            self.blur_b = Some(make_target(&self.gl, (w / 8).max(1), (h / 8).max(1)));
        }
    }

    unsafe fn uni2(&self, p: glow::Program, n: &str, a: f32, b: f32) {
        let l = self.gl.get_uniform_location(p, n);
        self.gl.uniform_2_f32(l.as_ref(), a, b);
    }
    unsafe fn uni1(&self, p: glow::Program, n: &str, a: f32) {
        let l = self.gl.get_uniform_location(p, n);
        self.gl.uniform_1_f32(l.as_ref(), a);
    }
    unsafe fn uni3(&self, p: glow::Program, n: &str, c: [f32; 3]) {
        let l = self.gl.get_uniform_location(p, n);
        self.gl.uniform_3_f32(l.as_ref(), c[0], c[1], c[2]);
    }
    unsafe fn uni4(&self, p: glow::Program, n: &str, c: [f32; 4]) {
        let l = self.gl.get_uniform_location(p, n);
        self.gl.uniform_4_f32(l.as_ref(), c[0], c[1], c[2], c[3]);
    }
    unsafe fn unit(&self, p: glow::Program, n: &str, unit: i32) {
        let l = self.gl.get_uniform_location(p, n);
        self.gl.uniform_1_i32(l.as_ref(), unit);
    }

    unsafe fn upload_ripples(&self, p: glow::Program) {
        self.uni1(p, "u_px", self.dp.max(1.0));
        for (i, r) in self.ripples.iter().enumerate() {
            let l = self.gl.get_uniform_location(p, &format!("u_rip[{i}]"));
            // Converti en repère GL (origine en bas à gauche).
            self.gl.uniform_4_f32(l.as_ref(), r[0], self.h as f32 - r[1], r[2], r[3]);
        }
    }

    /// Dessine le fond procédural (uniquement quand il change).
    pub fn render_wallpaper(&mut self, time: f32, colors: &[[f32; 3]; 5]) {
        let Some(wall) = &self.wall else { return };
        let gl = &self.gl;
        unsafe {
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(wall.fbo));
            gl.viewport(0, 0, wall.w, wall.h);
            gl.use_program(Some(self.wall_prog));
            self.uni2(self.wall_prog, "u_res", wall.w as f32, wall.h as f32);
            self.uni1(self.wall_prog, "u_time", time);
            for (i, c) in colors.iter().enumerate() {
                self.uni3(self.wall_prog, &format!("u_c[{i}]"), *c);
            }
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }

    /// Commence l'image : fond dans l'image principale, puis première capture.
    pub fn begin_frame(&mut self, dim: f32) {
        self.alpha = 1.0;
        self.xf = Xform::ID;
        self.clip = None;
        let (Some(main), Some(wall)) = (&self.main, &self.wall) else { return };
        let gl = &self.gl;
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(main.fbo));
            gl.viewport(0, 0, self.w, self.h);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.use_program(Some(self.blit_prog));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(wall.tex));
            self.unit(self.blit_prog, "u_tex", 0);
            self.uni2(self.blit_prog, "u_screen", self.w as f32, self.h as f32);
            self.uni1(self.blit_prog, "u_dim", dim);
            self.uni2(self.blit_prog, "u_par", self.parallax[0], self.parallax[1]);
            self.upload_ripples(self.blit_prog);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
        self.fresh = true;
        self.capture();
    }

    /// Commence une image « calque » : fond transparent, posé par-dessus un autre
    /// contenu (page web). Le verre réfracte alors `backdrop`.
    pub fn begin_overlay(&mut self) {
        self.alpha = 1.0;
        self.xf = Xform::ID;
        self.clip = None;
        let Some(main) = &self.main else { return };
        let gl = &self.gl;
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(main.fbo));
            gl.viewport(0, 0, self.w, self.h);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
        self.fresh = true;
        self.capture();
    }

    /// Dessine `tex` dans le rectangle `r` (px, haut-gauche) de la cible liée.
    unsafe fn copy_tex(&self, tex: glow::Texture, r: [f32; 4], flip: bool) {
        let gl = &self.gl;
        let p = self.copy_prog;
        gl.use_program(Some(p));
        gl.bind_vertex_array(Some(self.empty_vao));
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        self.unit(p, "u_tex", 0);
        self.uni4(p, "u_rect", [r[0], self.h as f32 - r[1] - r[3], r[2].max(1.0), r[3].max(1.0)]);
        self.uni1(p, "u_flip", if flip { 1.0 } else { 0.0 });
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
    }

    /// Fige ce qui est déjà dessiné comme arrière-plan des prochains panneaux de verre
    /// (copie nette + deux niveaux de flou).
    pub fn capture(&mut self) {
        self.flush();
        // Rien de neuf depuis la dernière capture : flou et copie sont encore bons.
        if !self.fresh {
            return;
        }
        self.fresh = false;
        let (Some(main), Some(back), Some(soft), Some(ba), Some(bb)) =
            (&self.main, &self.back, &self.soft, &self.blur_a, &self.blur_b)
        else {
            return;
        };
        let gl = &self.gl;
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            if let Some((tex, rect)) = self.backdrop {
                // Calque : arrière-plan externe, puis ce qui est déjà dessiné par-dessus.
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(back.fbo));
                gl.viewport(0, 0, back.w, back.h);
                gl.clear_color(0.0, 0.0, 0.0, 1.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                self.copy_tex(tex, rect, true);
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
                self.copy_tex(main.tex, [0.0, 0.0, self.w as f32, self.h as f32], false);
                gl.disable(glow::BLEND);
            } else {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(main.fbo));
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(back.fbo));
                gl.blit_framebuffer(0, 0, main.w, main.h, 0, 0, back.w, back.h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
            }

            gl.bind_vertex_array(Some(self.empty_vao));
            gl.active_texture(glow::TEXTURE0);
            gl.use_program(Some(self.down_prog));
            self.unit(self.down_prog, "u_tex", 0);
            // net -> 1/4
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(soft.fbo));
            gl.viewport(0, 0, soft.w, soft.h);
            gl.bind_texture(glow::TEXTURE_2D, Some(back.tex));
            self.uni2(self.down_prog, "u_dst", soft.w as f32, soft.h as f32);
            self.uni2(self.down_prog, "u_texel", 1.0 / back.w as f32, 1.0 / back.h as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            // 1/4 -> 1/8
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ba.fbo));
            gl.viewport(0, 0, ba.w, ba.h);
            gl.bind_texture(glow::TEXTURE_2D, Some(soft.tex));
            self.uni2(self.down_prog, "u_dst", ba.w as f32, ba.h as f32);
            self.uni2(self.down_prog, "u_texel", 0.5 / soft.w as f32, 0.5 / soft.h as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            // Flou gaussien, deux passes.
            gl.use_program(Some(self.blur_prog));
            self.unit(self.blur_prog, "u_tex", 0);
            self.uni2(self.blur_prog, "u_dst", ba.w as f32, ba.h as f32);
            for k in 0..2 {
                let spread = 1.0 + k as f32;
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(bb.fbo));
                gl.bind_texture(glow::TEXTURE_2D, Some(ba.tex));
                self.uni2(self.blur_prog, "u_dir", spread / ba.w as f32, 0.0);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ba.fbo));
                gl.bind_texture(glow::TEXTURE_2D, Some(bb.tex));
                self.uni2(self.blur_prog, "u_dir", 0.0, spread / ba.h as f32);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }

            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(main.fbo));
            gl.viewport(0, 0, self.w, self.h);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            if let Some(c) = self.clip {
                gl.enable(glow::SCISSOR_TEST);
                gl.scissor(c[0], c[1], c[2], c[3]);
            }
        }
    }

    /// Termine l'image : copie l'image principale à l'écran.
    pub fn end_frame(&mut self) {
        self.flush();
        let Some(main) = &self.main else { return };
        let gl = &self.gl;
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(main.fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, None);
            gl.blit_framebuffer(0, 0, main.w, main.h, 0, 0, self.w, self.h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
    }

    /// Envoie le lot de primitives en attente.
    pub fn flush(&mut self) {
        if self.idx.is_empty() {
            return;
        }
        let gl = &self.gl;
        unsafe {
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            let vb = std::slice::from_raw_parts(
                self.verts.as_ptr() as *const u8,
                self.verts.len() * std::mem::size_of::<Vertex>(),
            );
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, vb, glow::STREAM_DRAW);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.ebo));
            let ib = std::slice::from_raw_parts(self.idx.as_ptr() as *const u8, self.idx.len() * 4);
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, ib, glow::STREAM_DRAW);
            gl.use_program(Some(self.ui_prog));
            self.uni2(self.ui_prog, "u_screen", self.w as f32, self.h as f32);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.cur_tex.unwrap_or(self.white)));
            self.unit(self.ui_prog, "u_tex", 0);
            gl.draw_elements(glow::TRIANGLES, self.idx.len() as i32, glow::UNSIGNED_INT, 0);
        }
        self.verts.clear();
        self.idx.clear();
    }

    /// Restreint le dessin à une zone (en px écran, origine en haut à gauche).
    pub fn set_clip(&mut self, r: Option<[f32; 4]>) {
        self.flush();
        let gl = &self.gl;
        unsafe {
            match r {
                Some([x, y, w, h]) => {
                    let c = [x as i32, (self.h as f32 - y - h) as i32, w.max(0.0) as i32, h.max(0.0) as i32];
                    gl.enable(glow::SCISSOR_TEST);
                    gl.scissor(c[0], c[1], c[2], c[3]);
                    self.clip = Some(c);
                }
                None => {
                    gl.disable(glow::SCISSOR_TEST);
                    self.clip = None;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn quad(
        &mut self,
        tex: Option<glow::Texture>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        pad: f32,
        uv: [f32; 4],
        color: Rgba,
        params: [f32; 4],
    ) {
        self.fresh = true;
        if let Some(t) = tex {
            if self.cur_tex != Some(t) {
                if self.cur_tex.is_some() {
                    self.flush();
                }
                self.cur_tex = Some(t);
            }
        }
        if self.verts.len() > 60000 {
            self.flush();
        }
        let s = self.xf.s;
        let (cx, cy) = self.xf.p(x + w * 0.5, y + h * 0.5);
        let (hw, hh) = (w * 0.5 * s, h * 0.5 * s);
        let pad = pad * s;
        let mut params = params;
        params[1] *= s;
        if params[0] != 4.0 {
            params[2] *= s;
        }
        params[3] *= s;
        let color = [color[0], color[1], color[2], color[3] * self.alpha];
        let base = self.verts.len() as u32;
        let (x0, y0, x1, y1) = (cx - hw - pad, cy - hh - pad, cx + hw + pad, cy + hh + pad);
        // uv étendus proportionnellement au débord.
        let (du, dv) = if w > 0.0 && h > 0.0 {
            ((uv[2] - uv[0]) * pad / (2.0 * hw).max(1e-3), (uv[3] - uv[1]) * pad / (2.0 * hh).max(1e-3))
        } else {
            (0.0, 0.0)
        };
        let corners = [
            (x0, y0, uv[0] - du, uv[1] - dv),
            (x1, y0, uv[2] + du, uv[1] - dv),
            (x1, y1, uv[2] + du, uv[3] + dv),
            (x0, y1, uv[0] - du, uv[3] + dv),
        ];
        for (px, py, u, v) in corners {
            self.verts.push(Vertex {
                pos: [px, py],
                uv: [u, v],
                local: [px - cx, py - cy],
                half: [hw, hh],
                color,
                params,
            });
        }
        self.idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) {
        self.quad(None, x, y, w, h, 1.5, [0.0; 4], color, [0.0, radius, 1.0, 0.0]);
    }

    /// Ombre portée floue.
    pub fn shadow(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, soft: f32, color: Rgba) {
        self.quad(None, x, y, w, h, soft + 2.0, [0.0; 4], color, [0.0, radius, soft, 0.0]);
    }

    pub fn stroke(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, width: f32, color: Rgba) {
        self.quad(None, x, y, w, h, 1.5, [0.0; 4], color, [3.0, radius, 1.0, width]);
    }

    /// Segment à bouts arrondis (aiguilles, traits).
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, color: Rgba) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (ux, uy) = (dx / len, dy / len);
        let s = self.xf.s;
        let (cx, cy) = self.xf.p((x0 + x1) * 0.5, (y0 + y1) * 0.5);
        let hw = (len * 0.5 + width * 0.5) * s;
        let hh = width * 0.5 * s;
        let pad = 1.5;
        let (ex, ey) = (hw + pad, hh + pad);
        let color = [color[0], color[1], color[2], color[3] * self.alpha];
        if self.verts.len() > 60000 {
            self.flush();
        }
        self.fresh = true;
        let base = self.verts.len() as u32;
        for (lx, ly) in [(-ex, -ey), (ex, -ey), (ex, ey), (-ex, ey)] {
            self.verts.push(Vertex {
                pos: [cx + lx * ux - ly * uy, cy + lx * uy + ly * ux],
                uv: [0.0; 2],
                local: [lx, ly],
                half: [hw, hh],
                color,
                params: [0.0, hh, 1.0, 0.0],
            });
        }
        self.idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Anneau de progression (0..1) centré en (cx, cy).
    pub fn ring(&mut self, cx: f32, cy: f32, radius: f32, width: f32, progress: f32, color: Rgba) {
        let e = radius + width;
        self.quad(None, cx - e, cy - e, 2.0 * e, 2.0 * e, 1.0, [0.0; 4], color, [4.0, radius, progress.clamp(0.0, 1.0), width]);
    }

    pub fn glyph(&mut self, tex: glow::Texture, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], color: Rgba) {
        self.quad(Some(tex), x, y, w, h, 0.0, uv, color, [1.0, 0.0, 1.0, 0.0]);
    }

    pub fn icon(&mut self, slot: IconSlot, x: f32, y: f32, size: f32, radius: f32, alpha: f32) {
        let tex = self.icon_pages[slot.page].tex;
        self.quad(Some(tex), x, y, size, size, 0.0, slot.uv, [1.0, 1.0, 1.0, alpha], [2.0, radius, 1.0, 0.0]);
    }

    /// Image quelconque (texture RGBA prémultipliée) aux coins arrondis.
    #[allow(clippy::too_many_arguments)]
    pub fn image(&mut self, tex: glow::Texture, x: f32, y: f32, w: f32, h: f32, radius: f32, uv: [f32; 4], alpha: f32) {
        self.quad(Some(tex), x, y, w, h, 0.0, uv, [1.0, 1.0, 1.0, alpha], [2.0, radius, 1.0, 0.0]);
    }

    /// Crée (ou remplace le contenu de) une texture RGBA8 lissée.
    pub fn upload_texture(&mut self, old: Option<glow::Texture>, w: i32, h: i32, rgba: &[u8]) -> glow::Texture {
        self.flush();
        unsafe {
            let gl = &self.gl;
            let tex = old.unwrap_or_else(|| gl.create_texture().unwrap());
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(rgba)),
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            if self.cur_tex == Some(tex) {
                self.cur_tex = None;
            }
            tex
        }
    }

    pub fn delete_texture(&mut self, tex: glow::Texture) {
        self.flush();
        if self.cur_tex == Some(tex) {
            self.cur_tex = None;
        }
        unsafe { self.gl.delete_texture(tex) };
    }

    /// Dessine un panneau de verre liquide (vide le lot avant, l'ordre est préservé).
    pub fn glass(&mut self, g: &Glass) {
        if g.alpha * self.alpha <= 0.003 || g.w <= 0.0 || g.h <= 0.0 {
            return;
        }
        self.flush();
        self.fresh = true;
        let (Some(back), Some(soft), Some(blur)) = (&self.back, &self.soft, &self.blur_a) else { return };
        let s = self.xf.s;
        let (cx, cy) = self.xf.p(g.x + g.w * 0.5, g.y + g.h * 0.5);
        let (hw, hh) = (g.w * 0.5 * s, g.h * 0.5 * s);
        let pad = 2.0;
        let (mut x0, mut y0, mut x1, mut y1) = (cx - hw - pad, cy - hh - pad, cx + hw + pad, cy + hh + pad);
        let blob = g.blob.map(|b| {
            let (bx, by) = self.xf.p(b[0] + b[2] * 0.5, b[1] + b[3] * 0.5);
            let (bw, bh, k) = (b[2] * 0.5 * s, b[3] * 0.5 * s, b[5] * s);
            x0 = x0.min(bx - bw - pad - k);
            y0 = y0.min(by - bh - pad - k);
            x1 = x1.max(bx + bw + pad + k);
            y1 = y1.max(by + bh + pad + k);
            [bx, by, bw, bh, b[4] * s, k]
        });
        let quad: [f32; 12] = [x0, y0, x1, y0, x1, y1, x0, y0, x1, y1, x0, y1];
        let gl = &self.gl;
        unsafe {
            gl.bind_vertex_array(Some(self.glass_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.glass_vbo));
            let b = std::slice::from_raw_parts(quad.as_ptr() as *const u8, 48);
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, b, glow::STREAM_DRAW);
            let p = self.glass_prog;
            gl.use_program(Some(p));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(back.tex));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(soft.tex));
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, Some(blur.tex));
            gl.active_texture(glow::TEXTURE0);
            self.unit(p, "u_back", 0);
            self.unit(p, "u_soft", 1);
            self.unit(p, "u_blur", 2);
            self.upload_ripples(p);
            self.uni2(p, "u_ldir", self.light_dir[0], self.light_dir[1]);
            self.uni1(p, "u_time", self.time);
            self.uni1(p, "u_wave", g.wave * s * self.wave_gain);
            self.uni2(p, "u_tilt", self.tilt[0], self.tilt[1]);
            match blob {
                Some(b) => {
                    self.uni4(p, "u_b2", [b[0], self.h as f32 - b[1], b[2], b[3]]);
                    self.uni2(p, "u_b2r", b[4], b[5].max(0.01));
                }
                None => self.uni2(p, "u_b2r", 0.0, 0.0),
            }
            self.uni2(p, "u_screen", self.w as f32, self.h as f32);
            self.uni2(p, "u_center", cx, self.h as f32 - cy);
            self.uni2(p, "u_half", hw, hh);
            self.uni1(p, "u_radius", g.radius * s);
            self.uni1(p, "u_bezel", (g.bezel * s).max(1.0));
            self.uni1(p, "u_refract", g.refract * s);
            self.uni1(p, "u_frost", g.frost);
            self.uni4(p, "u_tint", g.tint);
            self.uni1(p, "u_alpha", g.alpha * self.alpha);
            self.uni1(p, "u_light", g.light);
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
        }
    }

    /// Range une icône RGBA prémultipliée (ICON_PX²) dans un atlas.
    pub fn add_icon(&mut self, rgba: &[u8]) -> IconSlot {
        let per_row = ICON_PAGE / ICON_CELL;
        let per_page = per_row * per_row;
        if self.icon_pages.last().map_or(true, |p| p.next >= per_page) {
            unsafe {
                let tex = self.gl.create_texture().unwrap();
                self.gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                self.gl.tex_storage_2d(glow::TEXTURE_2D, 5, glow::RGBA8, ICON_PAGE, ICON_PAGE);
                let zero = vec![0u8; (ICON_PAGE * ICON_PAGE * 4) as usize];
                self.gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    ICON_PAGE,
                    ICON_PAGE,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(&zero)),
                );
                self.gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
                self.gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                self.gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                self.gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
                self.icon_pages.push(IconPage { tex, next: 0, dirty: true });
            }
        }
        let page_i = self.icon_pages.len() - 1;
        let page = self.icon_pages.last_mut().unwrap();
        let n = page.next;
        page.next += 1;
        page.dirty = true;
        let (cx, cy) = ((n % per_row) * ICON_CELL + 5, (n / per_row) * ICON_CELL + 5);
        unsafe {
            self.gl.bind_texture(glow::TEXTURE_2D, Some(page.tex));
            self.gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            self.gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                cx,
                cy,
                ICON_PX,
                ICON_PX,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(rgba)),
            );
        }
        let f = ICON_PAGE as f32;
        IconSlot {
            page: page_i,
            uv: [cx as f32 / f, cy as f32 / f, (cx + ICON_PX) as f32 / f, (cy + ICON_PX) as f32 / f],
        }
    }

    /// Régénère les mipmaps des atlas modifiés (une fois par image).
    pub fn update_icon_mips(&mut self) {
        for p in self.icon_pages.iter_mut().filter(|p| p.dirty) {
            unsafe {
                self.gl.bind_texture(glow::TEXTURE_2D, Some(p.tex));
                self.gl.generate_mipmap(glow::TEXTURE_2D);
            }
            p.dirty = false;
        }
    }
}
