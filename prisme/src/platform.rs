//! Abstraction de la plateforme : Android (JNI) en production, simulée pour l'aperçu.

pub struct AppInfo {
    pub pkg: String,
    pub cls: String,
    pub label: String,
}

pub trait Platform {
    fn own_package(&self) -> &str;
    fn list_apps(&self) -> Vec<AppInfo>;
    /// Icône en RGBA prémultiplié (size × size).
    fn load_icon(&self, pkg: &str, cls: &str, size: i32) -> Option<Vec<u8>>;
    fn launch(&self, pkg: &str, cls: &str) -> bool;
    /// Ouvre une action système (ex. « android.settings.SETTINGS »), URI optionnelle.
    fn open(&self, action: &str, uri: Option<&str>) -> bool;
    fn app_info(&self, pkg: &str) {
        self.open("android.settings.APPLICATION_DETAILS_SETTINGS", Some(&format!("package:{pkg}")));
    }
    fn uninstall(&self, pkg: &str) {
        self.open("android.intent.action.DELETE", Some(&format!("package:{pkg}")));
    }
    fn expand_notifications(&self);
    fn battery(&self) -> Option<(i32, bool)>;
    fn haptic(&self, ms: i64);
    fn system_dimen(&self, name: &str) -> i32;
    fn show_keyboard(&self, show: bool);
    /// Inclinaison (x vers la droite, y vers le haut), en g.
    fn tilt(&self) -> (f32, f32) {
        (0.0, 0.6)
    }
    /// Active/coupe les capteurs (économie de batterie quand l'accueil est caché).
    fn set_sensors(&self, _on: bool) {}
}
