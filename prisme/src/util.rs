//! Petits outils partagés : animations, repliement des accents, géométrie.

/// Minuscules sans accents, pour comparer « Météo » et « meteo ».
pub fn fold(s: &str) -> String {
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

pub fn inside(r: &[f32; 4], x: f32, y: f32) -> bool {
    x >= r[0] && y >= r[1] && x <= r[0] + r[2] && y <= r[1] + r[3]
}

pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Courbe avec léger dépassement (effet ressort).
pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let (c1, c3) = (1.70158, 2.70158);
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) * 0.5 }
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Ressort amorti : avance (x, v) vers `target` sur `dt` secondes.
pub fn spring(x: &mut f32, v: &mut f32, target: f32, k: f32, damping: f32, dt: f32) {
    let steps = ((dt / 0.004).ceil() as usize).clamp(1, 16);
    let h = dt / steps as f32;
    let c = 2.0 * damping * k.sqrt();
    for _ in 0..steps {
        let a = -k * (*x - target) - c * *v;
        *v += a * h;
        *x += *v * h;
    }
}

/// Horloge monotone en secondes depuis le premier appel du processus.
pub fn clock() -> f32 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs_f32()
}
