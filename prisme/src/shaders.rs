//! Shaders GLSL ES 3.0 : fond d'écran procédural, flou, verre liquide et interface.

pub const FULLSCREEN_VS: &str = r#"#version 300 es
void main() {
    // Triangle plein écran généré sans tampon de sommets.
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

/// Fond d'écran : couches de « soie » pliées qui ondulent lentement, avec
/// ombres portées et liserés lumineux. Les arêtes nettes donnent au verre
/// quelque chose de visible à réfracter.
pub const WALLPAPER_FS: &str = r#"#version 300 es
precision highp float;
uniform vec2 u_res;
uniform float u_time;
uniform vec3 u_c[5];
out vec4 o;

mat2 rot(float a) { float c = cos(a), s = sin(a); return mat2(c, -s, s, c); }

void main() {
    vec2 uv = gl_FragCoord.xy / u_res;
    vec2 p = (gl_FragCoord.xy - 0.5 * u_res) / u_res.y;
    float t = u_time * 0.05;

    // Fond profond avec halo coloré.
    vec3 col = mix(u_c[0], u_c[1] * 0.45, smoothstep(-0.2, 1.1, uv.y));
    col += u_c[2] * 0.25 * exp(-5.0 * dot(p - vec2(0.25, 0.35), p - vec2(0.25, 0.35)));

    for (int i = 0; i < 6; i++) {
        float fi = float(i);
        vec2 q = rot(-0.42 + 0.09 * fi + 0.05 * sin(t + fi)) * p;
        float b = 0.62 - fi * 0.24
                + 0.11 * sin(q.x * 1.7 + fi * 1.9 + t * 1.6)
                + 0.045 * sin(q.x * 4.3 - fi * 2.7 - t * 1.2)
                + 0.015 * sin(q.x * 9.0 + fi + t * 2.0);
        float d = q.y - b;  // > 0 : au-dessus du bord

        int k = 1 + int(mod(fi, 4.0));
        int k2 = 1 + int(mod(fi + 1.0, 4.0));
        vec3 a = u_c[k];
        vec3 c2 = u_c[k2];
        vec3 lc = mix(a, c2, 0.5 + 0.5 * sin(q.x * 1.4 + fi * 0.8 + t));

        float depth = max(-d, 0.0);
        vec3 shaded = lc * (0.72 + 0.40 * exp(-depth * 5.0));
        shaded += vec3(1.0) * 0.30 * exp(-depth * 90.0);       // liseré lumineux
        shaded += lc * 0.15 * exp(-depth * 18.0);

        // Ombre portée de cette couche sur les précédentes.
        col *= 1.0 - 0.55 * exp(-max(d, 0.0) * 16.0) * step(0.0, d);
        float m = smoothstep(0.0012, -0.0012, d);
        col = mix(col, shaded, m);
    }

    // Vignette douce.
    vec2 v = p * vec2(0.85, 0.6);
    col *= 1.0 - 0.32 * dot(v, v);
    o = vec4(col, 1.0);
}
"#;

/// Ondes de surface partagées par le fond et le verre : jusqu'à 6 gouttes
/// (x, y en repère GL, âge en s, force). Renvoie (déplacement xy, hauteur).
pub const RIPPLE_GLSL: &str = r#"
uniform vec4 u_rip[6];
uniform float u_px;
vec3 ripples(vec2 fc) {
    vec3 acc = vec3(0.0);
    for (int i = 0; i < 6; i++) {
        vec4 r = u_rip[i];
        if (r.w <= 0.0) continue;
        vec2 d = fc - r.xy;
        float dist = length(d) + 1e-3;
        float front = r.z * 620.0 * u_px;
        float x = dist - front;
        float width = (60.0 + r.z * 90.0) * u_px;
        float env = exp(-x * x / (width * width)) * exp(-r.z * 1.5) * r.w;
        // Plusieurs crêtes derrière le front, comme une vraie goutte d'eau.
        float h = sin(x / (11.0 * u_px)) * env;
        acc.xy += d / dist * h * 9.0 * u_px;
        acc.z += h;
    }
    return acc;
}
"#;

/// Fond -> image principale : ondes au toucher, parallaxe selon l'inclinaison,
/// grain anti-banding.
pub const BLIT_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_tex;
uniform vec2 u_screen;
uniform float u_dim;
uniform vec2 u_par;
out vec4 o;
//RIPPLE
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
void main() {
    vec3 rp = ripples(gl_FragCoord.xy);
    vec2 uv = (gl_FragCoord.xy + rp.xy) / u_screen;
    uv = 0.5 + (uv - 0.5) * 0.965 + u_par;
    vec3 c = texture(u_tex, uv).rgb;
    c *= 1.0 + rp.z * 0.10;
    c += vec3(1.0) * max(rp.z, 0.0) * 0.05;
    c += (hash(gl_FragCoord.xy) - 0.5) / 255.0 * 2.0;
    c *= u_dim;
    o = vec4(c, 1.0);
}
"#;

/// Réduction 4 échantillons bilinéaires.
pub const DOWN_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_tex;
uniform vec2 u_dst;
uniform vec2 u_texel;
out vec4 o;
void main() {
    vec2 uv = gl_FragCoord.xy / u_dst;
    // Couleurs prémultipliées : l'alpha est moyenné avec elles (calques transparents).
    vec4 c = texture(u_tex, uv + u_texel * vec2(-1.0, -1.0));
    c += texture(u_tex, uv + u_texel * vec2(1.0, -1.0));
    c += texture(u_tex, uv + u_texel * vec2(-1.0, 1.0));
    c += texture(u_tex, uv + u_texel * vec2(1.0, 1.0));
    o = c * 0.25;
}
"#;

/// Flou gaussien séparable 9 taps (via échantillonnage bilinéaire).
pub const BLUR_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_tex;
uniform vec2 u_dst;
uniform vec2 u_dir;
out vec4 o;
void main() {
    vec2 uv = gl_FragCoord.xy / u_dst;
    vec4 c = texture(u_tex, uv) * 0.2270270270;
    vec2 o1 = u_dir * 1.3846153846;
    vec2 o2 = u_dir * 3.2307692308;
    c += texture(u_tex, uv + o1) * 0.3162162162;
    c += texture(u_tex, uv - o1) * 0.3162162162;
    c += texture(u_tex, uv + o2) * 0.0702702703;
    c += texture(u_tex, uv - o2) * 0.0702702703;
    o = c;
}
"#;

pub const GLASS_VS: &str = r#"#version 300 es
layout(location = 0) in vec2 a_pos;
uniform vec2 u_screen;
void main() {
    vec2 ndc = vec2(a_pos.x / u_screen.x * 2.0 - 1.0, 1.0 - a_pos.y / u_screen.y * 2.0);
    gl_Position = vec4(ndc, 0.0, 1.0);
}
"#;

/// « Liquid Glass » : la forme est un rectangle arrondi (SDF), éventuellement
/// fusionné à un second (union lisse : deux gouttes qui se rejoignent). Vue comme
/// une dalle d'eau au bord bombé : sur le biseau, la pente du profil dévie la
/// lumière (réfraction forte près du bord, dispersion chromatique) ; dans tout le
/// volume, une houle lente et les ondes de toucher font onduler ce qu'on voit à
/// travers, avec des scintillements. Le contenu réfracté est l'image réellement
/// capturée derrière l'élément.
pub const GLASS_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_back;
uniform sampler2D u_soft;
uniform sampler2D u_blur;
uniform vec2 u_screen;
uniform vec2 u_center;
uniform vec2 u_half;
uniform float u_radius;
uniform vec4 u_b2;      // second rectangle : centre xy, demi-taille zw
uniform vec2 u_b2r;     // rayon, douceur de fusion (0 = pas de second)
uniform float u_bezel;
uniform float u_refract;
uniform float u_frost;
uniform vec4 u_tint;
uniform float u_alpha;
uniform float u_light;
uniform vec2 u_ldir;
uniform float u_time;
uniform float u_wave;
uniform vec2 u_tilt;
out vec4 o;
//RIPPLE

float sdrr(vec2 p, vec2 b, float r) {
    r = min(r, min(b.x, b.y));
    vec2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

float smin(float a, float b, float k) {
    float h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

float shape(vec2 fc) {
    float d = sdrr(fc - u_center, u_half, u_radius);
    if (u_b2r.y > 0.0) {
        float d2 = sdrr(fc - u_b2.xy, u_b2.zw, u_b2r.x);
        d = smin(d, d2, u_b2r.y);
    }
    return d;
}

// Fond capturé (prémultiplié) : alpha 1 sur un écran plein, moins sur un calque transparent.
vec4 look(vec2 uv) {
    float f = u_frost * 2.0;
    if (f <= 0.001) return texture(u_back, uv);
    if (f < 1.0) return mix(texture(u_back, uv), texture(u_soft, uv), f);
    if (f >= 1.999) return texture(u_blur, uv);
    return mix(texture(u_soft, uv), texture(u_blur, uv), f - 1.0);
}

// Houle : pente de la surface d'eau (somme de vagues qui se croisent).
vec2 swell(vec2 fc) {
    vec2 q = fc / (46.0 * u_px) + u_tilt * 2.5;
    float t = u_time;
    return vec2(
        sin(q.x * 1.3 + q.y * 0.7 + t * 1.9) + 0.6 * sin(q.x * 2.9 - q.y * 1.7 - t * 2.6) + 0.3 * sin(q.y * 5.1 + t * 3.3),
        cos(q.y * 1.1 - q.x * 0.9 + t * 1.6) + 0.6 * cos(q.y * 3.1 + q.x * 1.3 + t * 2.2) + 0.3 * cos(q.x * 4.7 - t * 2.9));
}

void main() {
    vec2 fc = gl_FragCoord.xy;
    float d = shape(fc);
    float mask = clamp(0.5 - d, 0.0, 1.0) * u_alpha;
    if (mask <= 0.002) discard;

    vec2 g = vec2(shape(fc + vec2(1.0, 0.0)) - shape(fc - vec2(1.0, 0.0)),
                  shape(fc + vec2(0.0, 1.0)) - shape(fc - vec2(0.0, 1.0)));
    vec2 n = g / max(length(g), 1e-4);

    // Profil de lentille : arc de cercle sur la largeur du biseau.
    float x = 1.0 - clamp(-d / max(u_bezel, 1.0), 0.0, 1.0);
    float slope = x / sqrt(max(1.0 - x * x, 0.03));
    float disp = u_refract * clamp(slope, 0.0, 3.2) / 3.2;
    vec2 dir = -n * disp;

    // Eau : houle + ondes de toucher, atténuées au ras du bord.
    vec2 sw = swell(fc);
    vec3 rp = ripples(fc);
    float body = smoothstep(0.0, 6.0 * u_px, -d);
    vec2 wob = (sw * u_wave + rp.xy * 1.6) * body;
    dir += wob;

    vec3 col;
    vec4 cg = look((fc + dir * 1.10) / u_screen);
    col.r = look((fc + dir * 1.00) / u_screen).r;
    col.g = cg.g;
    col.b = look((fc + dir * 1.20) / u_screen).b;
    float ab = cg.a;

    float l = dot(col, vec3(0.2126, 0.7152, 0.0722));
    col = max(mix(vec3(l), col, 1.18), 0.0);
    col = col * 1.03 + 0.012 * ab;
    // Teinte en prémultiplié : sur un fond vide, le verre ne garde que sa teinte.
    col = col * (1.0 - u_tint.a) + u_tint.rgb * u_tint.a;
    float a = ab * (1.0 - u_tint.a) + u_tint.a;
    vec3 base = col;

    vec2 L = normalize(u_ldir);
    // Scintillements de l'eau : reflets sur les pentes de la houle.
    float glint = pow(max(dot(normalize(sw + 1e-3), L), 0.0), 10.0) * length(sw) * 0.5;
    col += glint * min(u_wave / (2.0 * u_px), 2.0) * 0.06 * u_light * body;
    col += max(rp.z, 0.0) * 0.10 * u_light;

    col += pow(x, 4.0) * 0.12 * u_light;

    float s = dot(n, L);
    float spec = pow(max(s, 0.0), 2.2) + 0.55 * pow(max(-s, 0.0), 2.6);
    float rim = 1.0 - smoothstep(0.0, 1.4 * u_px, -d);
    float halo = 1.0 - smoothstep(0.0, 7.0 * u_px, -d);
    col += u_light * (rim * (0.10 + 0.95 * spec) + halo * halo * 0.22 * spec);
    float inner = smoothstep(1.2 * u_px, 2.6 * u_px, -d) * (1.0 - smoothstep(2.6 * u_px, 7.0 * u_px, -d));
    col *= 1.0 - 0.07 * u_light * inner;

    // Les reflets ajoutés éclairent aussi l'alpha (lumière visible même sans fond).
    float added = max(dot(col - base, vec3(0.3333)), 0.0);
    a = clamp(a + added, 0.0, 1.0);
    col = min(col, vec3(a));
    o = vec4(col, a) * mask;
}
"#;

pub const UI_VS: &str = r#"#version 300 es
layout(location = 0) in vec2 a_pos;
layout(location = 1) in vec2 a_uv;
layout(location = 2) in vec2 a_local;
layout(location = 3) in vec2 a_half;
layout(location = 4) in vec4 a_color;
layout(location = 5) in vec4 a_params;
uniform vec2 u_screen;
out vec2 v_uv;
out vec2 v_local;
out vec2 v_half;
out vec4 v_color;
out vec4 v_params;
void main() {
    v_uv = a_uv;
    v_local = a_local;
    v_half = a_half;
    v_color = a_color;
    v_params = a_params;
    vec2 ndc = vec2(a_pos.x / u_screen.x * 2.0 - 1.0, 1.0 - a_pos.y / u_screen.y * 2.0);
    gl_Position = vec4(ndc, 0.0, 1.0);
}
"#;

/// Modes : 0 = rectangle arrondi plein (flou d'ombre possible), 1 = texte,
/// 2 = image RGBA prémultipliée masquée, 3 = contour arrondi,
/// 4 = anneau de progression (params : rayon, progression, épaisseur).
pub const UI_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_uv;
in vec2 v_local;
in vec2 v_half;
in vec4 v_color;
in vec4 v_params;
uniform sampler2D u_tex;
out vec4 o;

float sdrr(vec2 p, vec2 b, float r) {
    r = min(r, min(b.x, b.y));
    vec2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main() {
    int mode = int(v_params.x + 0.5);
    float soft = max(v_params.z, 0.8);
    vec4 c = v_color;
    if (mode == 0) {
        float d = sdrr(v_local, v_half, v_params.y);
        c.a *= clamp(0.5 - d / soft, 0.0, 1.0);
        o = vec4(c.rgb * c.a, c.a);
    } else if (mode == 1) {
        c.a *= texture(u_tex, v_uv).r;
        o = vec4(c.rgb * c.a, c.a);
    } else if (mode == 2) {
        vec4 t = texture(u_tex, v_uv);
        float d = sdrr(v_local, v_half, v_params.y);
        float m = clamp(0.5 - d, 0.0, 1.0) * c.a;
        o = vec4(t.rgb * c.rgb, t.a) * m;
    } else if (mode == 3) {
        float d = sdrr(v_local, v_half, v_params.y);
        float w = v_params.w;
        float dd = abs(d + w * 0.5) - w * 0.5;
        c.a *= clamp(0.5 - dd / soft, 0.0, 1.0);
        o = vec4(c.rgb * c.a, c.a);
    } else {
        float R = v_params.y;
        float w = v_params.w;
        float dd = abs(length(v_local) - R) - w * 0.5;
        float a = atan(v_local.x, -v_local.y);
        if (a < 0.0) a += 6.2831853;
        float prog = v_params.z * 6.2831853;
        // Bouts arrondis : distance aux extrémités de l'arc.
        vec2 e0 = vec2(0.0, -R);
        vec2 e1 = R * vec2(sin(prog), -cos(prog));
        float cap = min(length(v_local - e0), length(v_local - e1)) - w * 0.5;
        float arc = a <= prog ? dd : cap;
        arc = min(arc, cap);
        c.a *= clamp(0.5 - arc, 0.0, 1.0);
        o = vec4(c.rgb * c.a, c.a);
    }
}
"#;

/// Copie d'une texture dans un rectangle (repère GL), sans effet.
pub const COPY_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_tex;
uniform vec4 u_rect;
uniform float u_flip;
out vec4 o;
void main() {
    vec2 uv = (gl_FragCoord.xy - u_rect.xy) / u_rect.zw;
    if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) discard;
    if (u_flip > 0.5) uv.y = 1.0 - uv.y;
    o = texture(u_tex, uv);
}
"#;
