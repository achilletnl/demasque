//! Shaders GLSL ES 3.0 : fond d'écran procédural, flou, verre liquide et interface.

pub const FULLSCREEN_VS: &str = r#"#version 300 es
void main() {
    // Triangle plein écran généré sans tampon de sommets.
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

/// Fond d'écran animé : rubans de couleur déformés, lumière douce et vignette.
pub const WALLPAPER_FS: &str = r#"#version 300 es
precision highp float;
uniform vec2 u_res;
uniform float u_time;
uniform vec3 u_c0;
uniform vec3 u_c1;
uniform vec3 u_c2;
uniform vec3 u_c3;
out vec4 o;

void main() {
    vec2 p = (gl_FragCoord.xy - 0.5 * u_res) / u_res.y;
    float t = u_time * 0.06;
    vec2 q = p;
    q += 0.28 * vec2(sin(q.y * 2.3 + t * 3.1), cos(q.x * 1.9 - t * 2.2));
    q += 0.14 * vec2(sin(q.y * 4.1 - t * 1.7 + 1.0), cos(q.x * 3.3 + t * 2.4));
    q += 0.06 * vec2(sin(q.y * 7.0 + t * 2.9), cos(q.x * 6.2 - t * 1.4));

    float a = 0.5 + 0.5 * sin(q.x * 2.6 + t * 1.9);
    float b = 0.5 + 0.5 * sin(q.y * 3.1 - t * 1.3 + 1.3);
    vec3 col = mix(mix(u_c0, u_c1, a), mix(u_c2, u_c3, a), b);

    // Rubans lumineux et sombres : du relief que le verre peut réfracter.
    float rib = sin((q.x * 0.8 + q.y) * 6.5 + t * 4.0);
    col += 0.16 * smoothstep(0.45, 1.0, rib) * (0.6 + 0.4 * b);
    col *= 1.0 - 0.18 * smoothstep(0.35, 1.0, -rib);
    float rib2 = sin((q.x - q.y * 0.6) * 11.0 - t * 3.0);
    col += 0.06 * smoothstep(0.6, 1.0, rib2);

    // Halo lumineux en haut.
    col += 0.12 * exp(-4.0 * dot(p - vec2(-0.2, 0.55), p - vec2(-0.2, 0.55))) * vec3(1.0, 0.97, 0.95);

    // Vignette douce.
    vec2 v = p * vec2(0.9, 0.62);
    col *= 1.0 - 0.38 * dot(v, v);
    o = vec4(col, 1.0);
}
"#;

/// Affiche la scène (fond) à l'écran, avec un grain très fin anti-banding.
pub const BLIT_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_tex;
uniform vec2 u_screen;
uniform float u_dim;
out vec4 o;
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
void main() {
    vec2 uv = gl_FragCoord.xy / u_screen;
    vec3 c = texture(u_tex, uv).rgb;
    c += (hash(gl_FragCoord.xy) - 0.5) / 255.0 * 2.0;
    c *= u_dim;
    o = vec4(c, 1.0);
}
"#;

/// Réduction 4 échantillons bilinéaires (= moyenne 4x4).
pub const DOWN_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_tex;
uniform vec2 u_dst;
uniform vec2 u_texel;
out vec4 o;
void main() {
    vec2 uv = gl_FragCoord.xy / u_dst;
    vec3 c = texture(u_tex, uv + u_texel * vec2(-1.0, -1.0)).rgb;
    c += texture(u_tex, uv + u_texel * vec2(1.0, -1.0)).rgb;
    c += texture(u_tex, uv + u_texel * vec2(-1.0, 1.0)).rgb;
    c += texture(u_tex, uv + u_texel * vec2(1.0, 1.0)).rgb;
    o = vec4(c * 0.25, 1.0);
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
    vec3 c = texture(u_tex, uv).rgb * 0.2270270270;
    vec2 o1 = u_dir * 1.3846153846;
    vec2 o2 = u_dir * 3.2307692308;
    c += texture(u_tex, uv + o1).rgb * 0.3162162162;
    c += texture(u_tex, uv - o1).rgb * 0.3162162162;
    c += texture(u_tex, uv + o2).rgb * 0.0702702703;
    c += texture(u_tex, uv - o2).rgb * 0.0702702703;
    o = vec4(c, 1.0);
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

/// Le cœur de l'effet « Liquid Glass » : forme SDF arrondie, réfraction en lentille
/// sur le biseau, dispersion chromatique, givre (flou), teinte et reflets spéculaires.
pub const GLASS_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_scene;
uniform sampler2D u_blur;
uniform vec2 u_screen;
uniform vec2 u_center;   // centre en coordonnées gl_FragCoord
uniform vec2 u_half;
uniform float u_radius;
uniform float u_bezel;
uniform float u_refract;
uniform float u_frost;
uniform vec4 u_tint;
uniform float u_alpha;
uniform float u_light;
out vec4 o;

float sdrr(vec2 p, vec2 b, float r) {
    r = min(r, min(b.x, b.y));
    vec2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main() {
    vec2 p = gl_FragCoord.xy - u_center;
    float d = sdrr(p, u_half, u_radius);
    float mask = clamp(0.5 - d, 0.0, 1.0) * u_alpha;
    if (mask <= 0.002) discard;

    vec2 g = vec2(sdrr(p + vec2(1.0, 0.0), u_half, u_radius) - sdrr(p - vec2(1.0, 0.0), u_half, u_radius),
                  sdrr(p + vec2(0.0, 1.0), u_half, u_radius) - sdrr(p - vec2(0.0, 1.0), u_half, u_radius));
    vec2 n = g / max(length(g), 1e-4);

    // Profil de lentille : biseau circulaire, la pente explose vers le bord.
    float depth = clamp(-d / u_bezel, 0.0, 1.0);
    float x = 1.0 - depth;
    float bend = 1.0 - sqrt(max(1.0 - x * x, 0.0));
    bend = mix(bend, x * x, 0.35);

    vec2 off = -n * bend * u_refract;
    vec2 uv = (gl_FragCoord.xy + off) / u_screen;
    vec2 ca = -n * bend * u_refract * 0.14 / u_screen;

    vec3 sharp = vec3(texture(u_scene, uv + ca).r, texture(u_scene, uv).g, texture(u_scene, uv - ca).b);
    vec3 soft = vec3(texture(u_blur, uv + ca * 2.0).r, texture(u_blur, uv).g, texture(u_blur, uv - ca * 2.0).b);
    vec3 col = mix(sharp, soft, u_frost);

    // Verre : légère saturation et luminosité.
    float l = dot(col, vec3(0.299, 0.587, 0.114));
    col = mix(vec3(l), col, 1.22);
    col = col * 1.05 + 0.025;
    col = mix(col, u_tint.rgb, u_tint.a);

    // Reflets : lumière venant du haut-gauche, contre-reflet en bas-droite.
    vec2 L = normalize(vec2(-0.55, 0.83));
    float s = dot(n, L);
    float spec = pow(max(s, 0.0), 3.0) + 0.45 * pow(max(-s, 0.0), 3.0);
    float rimw = 1.2 + u_bezel * 0.10;
    float rim = 1.0 - smoothstep(0.0, rimw, -d);
    col += rim * (0.10 + 0.60 * spec) * u_light;
    col += bend * 0.08 * u_light * (0.45 + 0.55 * max(s, 0.0));
    // Ombre interne très légère en bas.
    col *= 1.0 - 0.06 * bend * max(-n.y, 0.0);

    o = vec4(col * mask, mask);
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

/// Modes : 0 = rectangle arrondi plein (avec flou d'ombre), 1 = texte,
/// 2 = image RGBA prémultipliée masquée, 3 = contour arrondi, 4 = cercle annulaire dégradé.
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
    } else {
        float d = sdrr(v_local, v_half, v_params.y);
        float w = v_params.w;
        float dd = abs(d + w * 0.5) - w * 0.5;
        c.a *= clamp(0.5 - dd / soft, 0.0, 1.0);
        o = vec4(c.rgb * c.a, c.a);
    }
}
"#;
