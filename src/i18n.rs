//! UI-Sprache: Kataloge in ui/i18n/<lang>.json, Deutsch = Quelle, Englisch = Fallback.
//! v0: Sprache kommt aus profox-data\language.txt (Umschalter in den Einstellungen), Default Deutsch.
//! shortcut: keine Windows-Locale-Erkennung in v0, Default ist Deutsch; bei Bedarf GetUserDefaultLocaleName in v1 nachziehen.
use std::collections::HashMap;
use std::sync::OnceLock;

static LANG: OnceLock<String> = OnceLock::new();
static CATALOG: OnceLock<HashMap<String, String>> = OnceLock::new();
static FALLBACK_EN: OnceLock<HashMap<String, String>> = OnceLock::new();
static FALLBACK_DE: OnceLock<HashMap<String, String>> = OnceLock::new();

const DE: &str = include_str!("../ui/i18n/de.json");
const EN: &str = include_str!("../ui/i18n/en.json");

pub fn current() -> &'static str {
    LANG.get().map(|s| s.as_str()).unwrap_or("de")
}

fn parse(raw: &str) -> HashMap<String, String> {
    serde_json::from_str(raw).unwrap_or_default()
}

/// Lädt die gewählte Sprache; ein externes Sprachpaket in profox-data\i18n\ erlaubt Updates ohne Release.
pub fn init(data_dir: &std::path::Path) {
    let saved = std::fs::read_to_string(data_dir.join("language.txt")).ok();
    let lang = saved.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "de".into());
    let lang = if lang.eq_ignore_ascii_case("de") { "de" } else { "en" };
    let embedded = if lang == "de" { DE } else { EN };
    let external = std::fs::read_to_string(data_dir.join("i18n").join(format!("{lang}.json"))).ok();
    let catalog = external
        .as_deref()
        .map(parse)
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| parse(embedded));
    let _ = LANG.set(lang.to_string());
    let _ = CATALOG.set(catalog);
    let _ = FALLBACK_EN.set(parse(EN));
    let _ = FALLBACK_DE.set(parse(DE));
}

/// Übersetzter String: gewählte Sprache -> Englisch -> Deutsch -> Key.
pub fn t(key: &str) -> String {
    for m in [CATALOG.get(), FALLBACK_EN.get(), FALLBACK_DE.get()].into_iter().flatten() {
        if let Some(v) = m.get(key) {
            return v.clone();
        }
    }
    key.to_string()
}

/// Für Chrome/Startseite: window.I18N_LANG, window.I18N und window.t(key) als Script-Block.
pub fn chrome_js() -> String {
    let cat = serde_json::to_string(CATALOG.get().unwrap_or(&HashMap::new())).unwrap_or_else(|_| "{}".into());
    let lang = serde_json::to_string(current()).unwrap_or_else(|_| "\"de\"".into());
    format!("window.I18N_LANG = {lang}; window.I18N = {cat}; window.t = (k) => window.I18N[k] || k;")
}
