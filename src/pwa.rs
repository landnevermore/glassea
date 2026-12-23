//! PWA-Manifeste und installierte Web-Apps.
//!
//! Das Manifest kommt als JSON aus der Seite (CONTENT_JS), wird hier gegen die
//! Manifest-URL aufgelöst und als `App` in `profox-data/pwa.json` gespeichert.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Icon {
    #[serde(default)]
    pub src: String,
    #[serde(default)]
    pub sizes: String,
    #[serde(default)]
    pub purpose: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Manifest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub short_name: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub start_url: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub theme_color: String,
    #[serde(default)]
    pub background_color: String,
    #[serde(default)]
    pub display: String,
    #[serde(default)]
    pub display_override: Vec<String>,
    #[serde(default)]
    pub icons: Vec<Icon>,
}

/// Installierte Web-App (Manifest bereits aufgelöst, URLs absolut).
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct App {
    pub id: String,
    pub name: String,
    pub start_url: String,
    pub scope: String,
    pub theme_color: String,
    pub background_color: String,
    pub display: String,
    pub display_override: Vec<String>,
    pub icon: String,
}

/// Von der App zur Laufzeit gesetzte Titelleisten-Optionen (`window.glassea.setTitlebar`).
#[derive(Clone, Debug)]
pub struct Titlebar {
    pub height: f64,
    pub background: Option<String>,
    pub color: Option<String>,
    pub overlay: Option<bool>,
}

impl Default for Titlebar {
    fn default() -> Self {
        Self { height: 32.0, background: None, color: None, overlay: None }
    }
}

impl App {
    /// Anzeigemodus: `display_override` gewinnt, unbekannte Werte fallen auf `display` zurück.
    pub fn mode(&self) -> &str {
        for m in &self.display_override {
            if matches!(m.as_str(), "window-controls-overlay" | "fullscreen" | "minimal-ui" | "standalone") {
                return m;
            }
        }
        match self.display.as_str() {
            "fullscreen" | "minimal-ui" | "standalone" => &self.display,
            _ => "browser",
        }
    }

    /// Darf die App selbst die Titelleiste zeichnen (Inhalt läuft bis y=0)?
    pub fn overlay(&self) -> bool {
        self.mode() == "window-controls-overlay"
    }

    pub fn from_manifest(m: &Manifest) -> App {
        let best = m
            .icons
            .iter()
            .filter(|i| !i.src.is_empty())
            .max_by_key(|i| icon_score(i));
        App {
            id: m.id.clone(),
            name: if m.short_name.is_empty() { m.name.clone() } else { m.short_name.clone() },
            start_url: m.start_url.clone(),
            scope: m.scope.clone(),
            theme_color: m.theme_color.clone(),
            background_color: m.background_color.clone(),
            display: m.display.clone(),
            display_override: m.display_override.clone(),
            icon: best.map(|i| i.src.clone()).unwrap_or_default(),
        }
    }
}

/// Höchste Auflösung, `any` vor `maskable` (maskable Icons sind nicht überall geeignet).
fn icon_score(i: &Icon) -> u32 {
    let any = i.purpose.split_whitespace().any(|p| p == "any") || i.purpose.trim().is_empty();
    let size = i
        .sizes
        .split_whitespace()
        .filter_map(|s| s.split_once(['x', 'X']).and_then(|(w, _)| w.parse::<u32>().ok()))
        .max()
        .unwrap_or(0);
    (if any { 1_000_000 } else { 0 }) + size
}

impl Manifest {
    /// Ersatz-Manifest für Seiten ohne eigenes Manifest – "jede Seite kann eine App werden".
    pub fn fallback(page_url: &str, title: &str, icon: &str, theme: &str) -> Option<Manifest> {
        if !(page_url.starts_with("http://") || page_url.starts_with("https://")) {
            return None;
        }
        let name = if title.trim().is_empty() { host_of(page_url) } else { title.trim().to_string() };
        let icon = if icon.is_empty() { resolve_url(page_url, "/favicon.ico") } else { icon.to_string() };
        Some(Manifest {
            name: name.clone(),
            short_name: name,
            id: page_url.to_string(),
            start_url: page_url.to_string(),
            scope: default_scope(page_url),
            theme_color: theme.to_string(),
            display: "standalone".into(),
            icons: vec![Icon { src: icon, sizes: "32x32".into(), purpose: "any".into() }],
            ..Default::default()
        })
    }

    /// JSON aus der Seite plus Manifest-URL -> aufgelöstes Manifest.
    pub fn parse(manifest_url: &str, body: &str) -> Option<Manifest> {
        let mut m: Manifest = serde_json::from_str(body).ok()?;
        m.start_url = if m.start_url.trim().is_empty() {
            manifest_url.to_string()
        } else {
            resolve_url(manifest_url, &m.start_url)
        };
        if !(m.start_url.starts_with("http://") || m.start_url.starts_with("https://")) {
            return None;
        }
        m.scope = if m.scope.trim().is_empty() {
            default_scope(&m.start_url)
        } else {
            resolve_url(manifest_url, &m.scope)
        };
        m.id = if m.id.trim().is_empty() {
            m.start_url.clone()
        } else {
            // Per Spezifikation gegen die start_url aufgelöst.
            resolve_url(&m.start_url, &m.id)
        };
        for i in &mut m.icons {
            i.src = resolve_url(manifest_url, &i.src);
        }
        if m.name.is_empty() {
            m.name = m.short_name.clone();
        }
        if m.name.is_empty() {
            m.name = host_of(&m.start_url);
        }
        if m.short_name.is_empty() {
            m.short_name = m.name.clone();
        }
        Some(m)
    }
}

fn host_of(url: &str) -> String {
    url.split_once("://")
        .map(|(_, r)| r.split(['/', '?', '#']).next().unwrap_or("").to_string())
        .unwrap_or_default()
}

/// Standard-Scope: Verzeichnis der start_url.
fn default_scope(start_url: &str) -> String {
    match start_url.rfind('/') {
        Some(i) if i > start_url.find("://").map(|p| p + 2).unwrap_or(0) => start_url[..=i].to_string(),
        _ => start_url.to_string(),
    }
}

/// Relative URL gegen eine absolute Basis auflösen (Pfad, `..`, `//host`, absolute Schemes).
pub fn resolve_url(base: &str, rel: &str) -> String {
    let rel = rel.trim();
    if rel.is_empty() {
        return base.to_string();
    }
    // Absolute URL mit Scheme (https:, data:, blob: ...)
    if let Some(i) = rel.find(':') {
        if i > 0
            && rel[..i]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        {
            return rel.to_string();
        }
    }
    let Some((scheme, rest)) = base.split_once("://") else { return rel.to_string() };
    if rel.starts_with("//") {
        return format!("{scheme}:{rel}");
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let origin = format!("{scheme}://{authority}");
    if rel.starts_with('/') {
        return normalize(&format!("{origin}{rel}"));
    }
    let path = rest.split(['?', '#']).next().unwrap_or("");
    let dir = match path.rfind('/') {
        Some(i) => &path[..=i],
        None => &format!("{authority}/"),
    };
    normalize(&format!("{scheme}://{dir}{rel}"))
}

/// `.`/`..`-Segmente auflösen; Query und Fragment bleiben erhalten.
fn normalize(url: &str) -> String {
    let (main, tail) = match url.find(['?', '#']) {
        Some(i) => (&url[..i], &url[i..]),
        None => (url, ""),
    };
    let (prefix, path) = match main.split_once("://") {
        Some((s, r)) => match r.find('/') {
            Some(i) => (format!("{s}://{}", &r[..i]), &r[i..]),
            None => (format!("{s}://{r}"), ""),
        },
        None => (String::new(), main),
    };
    let mut out: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s),
        }
    }
    let mut p = String::new();
    if path.starts_with('/') {
        p.push('/');
    }
    p.push_str(&out.join("/"));
    if path.ends_with('/') && !p.ends_with('/') {
        p.push('/');
    }
    format!("{prefix}{p}{tail}")
}

/// Installierte Apps, gespeichert als JSON-Array.
#[derive(Default)]
pub struct Store {
    pub apps: Vec<App>,
    path: PathBuf,
}

impl Store {
    pub fn load(path: &Path) -> Store {
        let apps = match std::fs::read_to_string(path) {
            Ok(s) => match serde_json::from_str(&s) {
                Ok(v) => v,
                Err(_) => {
                    // Kaputte Datei nie still verwerfen: Original als .corrupt behalten.
                    let _ = std::fs::rename(path, path.with_extension("json.corrupt"));
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        };
        Store { apps, path: path.to_path_buf() }
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.apps) {
            let _ = crate::write_atomic(&self.path, json.as_bytes());
        }
    }

    pub fn get(&self, id: &str) -> Option<&App> {
        self.apps.iter().find(|a| a.id == id)
    }

    pub fn upsert(&mut self, app: App) {
        match self.apps.iter().position(|a| a.id == app.id) {
            Some(i) => self.apps[i] = app,
            None => self.apps.push(app),
        }
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.apps.len();
        self.apps.retain(|a| a.id != id);
        self.apps.len() != before
    }
}

/// Data-URL (`data:image/png;base64,...`) in MIME-Typ und Bytes zerlegen.
pub fn decode_data_url(url: &str) -> Option<(String, Vec<u8>)> {
    let rest = url.strip_prefix("data:")?;
    let (head, payload) = rest.split_once(',')?;
    let mut parts = head.split(';');
    let mime = parts.next().unwrap_or("").to_string();
    let bytes = if parts.any(|p| p.eq_ignore_ascii_case("base64")) {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.decode(payload.trim()).ok()?
    } else {
        percent_decode(payload)
    };
    Some((mime, bytes))
}

/// Minimales Prozent-Dekodieren für seltene nicht-base64 Data-URLs.
fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&String::from_utf8_lossy(&b[i + 1..i + 3]), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// PNG-Bytes in einen ICO-Container packen (Windows akzeptiert PNG-Frames in ICO-Dateien).
pub fn png_to_ico(png: &[u8]) -> Option<Vec<u8>> {
    if png.get(..8)? != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let mut out = Vec::with_capacity(png.len() + 22);
    out.extend_from_slice(&[0, 0, 1, 0, 1, 0]); // ICONDIR: 1 Icon
    out.extend_from_slice(&[0, 0, 0, 0]); // 256x256, Farbanzahl, reserviert
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits
    out.extend_from_slice(&(png.len() as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());
    out.extend_from_slice(png);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_urls() {
        let base = "https://ex.com/apps/manifest.webmanifest";
        assert_eq!(resolve_url(base, "start.html"), "https://ex.com/apps/start.html");
        assert_eq!(resolve_url(base, "/root"), "https://ex.com/root");
        assert_eq!(resolve_url(base, "../up"), "https://ex.com/up");
        assert_eq!(resolve_url(base, "./a/./b/../c"), "https://ex.com/apps/a/c");
        assert_eq!(resolve_url(base, "//cdn.ex.com/x"), "https://cdn.ex.com/x");
        assert_eq!(resolve_url(base, "https://other.com/x"), "https://other.com/x");
        assert_eq!(resolve_url(base, "data:image/png;base64,AA"), "data:image/png;base64,AA");
    }

    #[test]
    fn parses_manifest_and_picks_largest_any_icon() {
        let json = r##"{
            "name": "Demo App",
            "start_url": "index.html",
            "display": "standalone",
            "display_override": ["window-controls-overlay"],
            "theme_color": "#1b1b1f",
            "icons": [
                {"src": "small.png", "sizes": "64x64", "purpose": "any"},
                {"src": "big.png", "sizes": "512x512", "purpose": "any"},
                {"src": "mask.png", "sizes": "1024x1024", "purpose": "maskable"}
            ]
        }"##;
        let m = Manifest::parse("https://ex.com/app/manifest.webmanifest", json).unwrap();
        assert_eq!(m.start_url, "https://ex.com/app/index.html");
        assert_eq!(m.scope, "https://ex.com/app/");
        assert_eq!(m.id, "https://ex.com/app/index.html");
        assert_eq!(m.icons[1].src, "https://ex.com/app/big.png");
        let app = App::from_manifest(&m);
        assert!(app.overlay());
        assert_eq!(app.icon, "https://ex.com/app/big.png");
    }

    #[test]
    fn fallback_manifest_for_any_page() {
        let m = Manifest::fallback("https://ex.com/sub/page?id=1", "Meine Seite", "", "rgb(20,20,20)").unwrap();
        assert_eq!(m.start_url, "https://ex.com/sub/page?id=1");
        assert_eq!(m.scope, "https://ex.com/sub/");
        assert_eq!(m.name, "Meine Seite");
        assert_eq!(m.icons[0].src, "https://ex.com/favicon.ico");
        assert_eq!(m.display, "standalone");
        assert!(Manifest::fallback("about:blank", "x", "", "").is_none());
    }

    #[test]
    fn decodes_data_url_and_wraps_png_as_ico() {
        let (mime, bytes) = decode_data_url("data:image/png;base64,iVBORw0KGgo=").unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(bytes, b"\x89PNG\r\n\x1a\n");
        assert!(decode_data_url("https://ex.com/i.png").is_none());

        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        let ico = png_to_ico(&png).unwrap();
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 1, 0]);
        assert_eq!(u32::from_le_bytes(ico[14..18].try_into().unwrap()) as usize, png.len());
        assert_eq!(&ico[22..], &png[..]);
        assert!(png_to_ico(b"nope").is_none());
    }

    #[test]
    fn store_upsert_and_remove() {        let p = std::env::temp_dir().join("glassea-pwa-test.json");
        let _ = std::fs::remove_file(&p);
        let mut s = Store::load(&p);
        let app = App { id: "x".into(), name: "X".into(), ..Default::default() };
        s.upsert(app.clone());
        s.upsert(App { name: "X2".into(), ..app });
        assert_eq!(s.apps.len(), 1);
        assert_eq!(s.get("x").unwrap().name, "X2");
        s.save();
        assert_eq!(Store::load(&p).apps.len(), 1);
        assert!(s.remove("x"));
        let _ = std::fs::remove_file(&p);
    }
}
