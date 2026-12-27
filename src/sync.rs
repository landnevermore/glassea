//! Datei-Sync: ein versioniertes JSON-Bundle in einem frei wählbaren Ordner.
//! Kein Server, kein Tab-Versand. Secrets (Passwörter, PIN, Bitwarden, Credentials,
//! Downloads, Verlauf, Session-Tabs, Startseiten-Suchverlauf) werden nie exportiert.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{WorkspaceStore, bookmarks, shortcuts};

pub const SYNC_FILE: &str = "glassea-sync.json";
pub const SYNC_VERSION: u32 = 1;
/// Obergrenze für die Remote-Datei (Lesen und Schreiben).
pub const SYNC_MAX_BYTES: u64 = 20 * 1024 * 1024;
const SETTINGS_MAX_OBJECT_BYTES: usize = 16 * 1024;
const SETTINGS_MAX_STRING: usize = 1024;
const RSS_URL_MAX: usize = 4096;

/// Nur unkritische Einstellungen dürfen in Bundle und Merge.
/// Bewusst NICHT enthalten: Passwörter/Credentials, PIN, Bitwarden(-Session/-Pfad),
/// Downloads, Verlauf, Session-Tabs, Startseiten-Suchverlauf, `sync_dir`.
pub const SETTINGS_WHITELIST: &[&str] = &[
    "search",
    "uebersetzer_url",
    "vertikale_tabs",
    "https_only",
    "altpeek",
    "sitzung_wiederherstellen",
    "palette_recent",
    "shortcuts",
    "gestures",
];

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn default_version() -> u32 {
    SYNC_VERSION
}

fn default_startcfg() -> Value {
    serde_json::json!({})
}

/// Bundle: unbekannte Felder werden ignoriert, fehlende über Defaults ergänzt.
#[derive(Clone, Serialize, Deserialize)]
pub struct Bundle {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub exported: u64,
    #[serde(default)]
    pub bookmarks: bookmarks::Store,
    #[serde(default)]
    pub workspaces: WorkspaceStore,
    #[serde(default = "default_startcfg")]
    pub startcfg: Value,
    #[serde(default)]
    pub settings: Map<String, Value>,
}

/// Ergebnis eines Merges (Zählwerte für Toast/Status, keine Inhalte).
#[derive(Debug, Default, Clone)]
pub struct MergeReport {
    pub bookmarks_added: usize,
    pub bookmarks_total: usize,
    pub workspaces_added: usize,
    pub workspaces_total: usize,
    pub startcfg_adopted: bool,
    pub settings_adopted: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct Outcome {
    pub exported: u64,
    pub report: MergeReport,
}

/// Lokale Zustände, die synchronisiert werden (Borrows in den Browser-Feldern).
pub struct LocalState<'a> {
    pub bookmarks: &'a mut bookmarks::Store,
    pub workspaces: &'a mut WorkspaceStore,
    pub startcfg: &'a mut Value,
    pub profile: &'a mut Value,
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Gerätename für das Bundle: ausschließlich der Windows-Hostname (kein USERNAME-Fallback).
pub fn device_name() -> String {
    let raw = std::env::var("COMPUTERNAME").unwrap_or_default();
    let clean: String = raw.chars().filter(|c| !c.is_control()).take(64).collect();
    if clean.is_empty() {
        "Glassea".into()
    } else {
        clean
    }
}

pub fn file_path(dir: &Path) -> PathBuf {
    dir.join(SYNC_FILE)
}

/// URL nur mit http(s), ohne Whitespace/Steuerzeichen, Länge begrenzt.
pub fn http_url_ok(url: &str) -> bool {
    let t = url.trim();
    (t.starts_with("http://") || t.starts_with("https://"))
        && t.len() <= RSS_URL_MAX
        && !t.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Suchmaschinen-URL: leer erlaubt, sonst nur http(s), max. 1024 Zeichen, keine Leerzeichen.
pub fn search_url_ok(url: &str) -> bool {
    let t = url.trim();
    t.is_empty()
        || (t.len() <= SETTINGS_MAX_STRING
            && (t.starts_with("http://") || t.starts_with("https://"))
            && !t.chars().any(|c| c.is_whitespace() || c.is_control()))
}

/// Normalisierter URL-Schlüssel fürs Dedupe: Scheme/Host lowercase, Default-Port entfernt,
/// trailing slash entfernt, Fragment ignoriert. Query bleibt erhalten.
pub fn url_key(url: &str) -> String {
    let s = url.trim();
    let s = s.split('#').next().unwrap_or(s);
    let Some((scheme, rest)) = s.split_once("://") else {
        return s.to_ascii_lowercase();
    };
    let scheme_l = scheme.to_ascii_lowercase();
    let (authority, tail) = match rest.find(|c| c == '/' || c == '?') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, authority),
    };
    let (host_raw, port) = if hostport.starts_with('[') {
        match hostport.find(']') {
            Some(end) => {
                let p = hostport[end + 1..].strip_prefix(':');
                (&hostport[..=end], p.filter(|p| !p.is_empty()))
            }
            None => (hostport, None),
        }
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) if !h.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
                (h, if p.is_empty() { None } else { Some(p) })
            }
            _ => (hostport, None),
        }
    };
    let host_l = host_raw.to_ascii_lowercase();
    let port = match (scheme_l.as_str(), port) {
        ("http", Some("80")) | ("https", Some("443")) => None,
        (_, Some(p)) => Some(p),
        _ => None,
    };
    let mut out = String::new();
    out.push_str(&scheme_l);
    out.push_str("://");
    if let Some(u) = userinfo {
        out.push_str(u);
        out.push('@');
    }
    out.push_str(&host_l);
    if let Some(p) = port {
        out.push(':');
        out.push_str(p);
    }
    let (raw_path, query) = match tail.find('?') {
        Some(i) => (&tail[..i], &tail[i..]),
        None => (tail, ""),
    };
    let mut path = raw_path.to_string();
    while path.ends_with('/') {
        path.pop();
    }
    out.push_str(&path);
    out.push_str(query);
    out
}

/// Startseiten-Konfig für Bundle/Merge bereinigen: `searches` (Suchverlauf) fliegt raus,
/// RSS-Widgets behalten ihre Feed-URL nur bei http(s).
pub fn sanitize_startcfg(v: &Value) -> Value {
    let Some(o) = v.as_object() else {
        return Value::Object(Map::new());
    };
    let mut out = o.clone();
    out.remove("searches");
    if let Some(Value::Array(layout)) = out.get_mut("layout") {
        for item in layout.iter_mut() {
            let Some(io) = item.as_object_mut() else {
                continue;
            };
            if io.get("type").and_then(|t| t.as_str()) != Some("rss") {
                continue;
            }
            let Some(cfg) = io.get_mut("config").and_then(|c| c.as_object_mut()) else {
                continue;
            };
            let url_ok = cfg
                .get("url")
                .and_then(|u| u.as_str())
                .map(http_url_ok)
                .unwrap_or(false);
            if !url_ok {
                cfg.remove("url");
            }
        }
    }
    Value::Object(out)
}

/// Workspace-Kopie ohne Tab-Listen (Session-Tabs werden nie synchronisiert).
pub fn export_workspaces(store: &WorkspaceStore) -> WorkspaceStore {
    let mut copy = store.clone();
    for w in &mut copy.workspaces {
        w.tabs.clear();
        w.active = 0;
    }
    copy
}

fn value_size_ok(v: &Value) -> bool {
    serde_json::to_vec(v)
        .map(|b| b.len() <= SETTINGS_MAX_OBJECT_BYTES)
        .unwrap_or(false)
}

fn shortcuts_overrides(profile: &Value) -> Value {
    let mut map = Map::new();
    for b in shortcuts::merge(profile) {
        if b.custom && !shortcuts::combo_blocked(&b.combo) {
            map.insert(b.id.to_string(), Value::String(b.combo));
        }
    }
    Value::Object(map)
}

fn gestures_overrides(profile: &Value) -> Value {
    let mut map = Map::new();
    for (dir, act) in shortcuts::gesture_map(profile) {
        let default = shortcuts::GESTURE_DEFAULTS
            .iter()
            .find(|(d, _)| *d == dir)
            .map(|(_, a)| *a)
            .unwrap_or("");
        if act != default {
            map.insert(dir.to_string(), Value::String(act));
        }
    }
    Value::Object(map)
}

fn normalize_shortcuts(v: &Value) -> Option<Value> {
    if !value_size_ok(v) {
        return None;
    }
    let tmp = serde_json::json!({ "settings": { "shortcuts": v } });
    let out = shortcuts_overrides(&tmp);
    if out.as_object().map(|m| m.is_empty()).unwrap_or(true) {
        None
    } else {
        Some(out)
    }
}

fn normalize_gestures(v: &Value) -> Option<Value> {
    if !value_size_ok(v) {
        return None;
    }
    let tmp = serde_json::json!({ "settings": { "gestures": v } });
    let out = gestures_overrides(&tmp);
    if out.as_object().map(|m| m.is_empty()).unwrap_or(true) {
        None
    } else {
        Some(out)
    }
}

/// Skalare Whitelist-Werte prüfen/normalisieren (Schalter nur "0"/"1", URLs nur http(s)).
fn normalize_scalar(key: &str, v: &Value) -> Option<Value> {
    match key {
        "search" => {
            let s = v.as_str()?.trim();
            if s.is_empty() || !search_url_ok(s) {
                None
            } else {
                Some(Value::String(s.to_string()))
            }
        }
        "uebersetzer_url" => {
            let s = v.as_str()?;
            if s.is_empty() || !crate::translator_template_ok(s) {
                None
            } else {
                Some(Value::String(s.to_string()))
            }
        }
        "vertikale_tabs" | "https_only" | "altpeek" | "sitzung_wiederherstellen" => {
            let s = v.as_str()?;
            if s == "0" || s == "1" {
                Some(Value::String(s.to_string()))
            } else {
                None
            }
        }
        "palette_recent" => {
            let clean = crate::palette_recent_sanitize(v.as_str()?);
            if clean.is_empty() {
                None
            } else {
                Some(Value::String(clean))
            }
        }
        _ => None,
    }
}

fn normalize_setting(key: &str, v: &Value) -> Option<Value> {
    match key {
        "shortcuts" => normalize_shortcuts(v),
        "gestures" => normalize_gestures(v),
        _ => normalize_scalar(key, v),
    }
}

fn export_setting(key: &str, v: Option<&Value>, profile: &Value) -> Option<Value> {
    match key {
        "shortcuts" => {
            v?;
            let out = shortcuts_overrides(profile);
            if out.as_object().map(|m| m.is_empty()).unwrap_or(true) {
                None
            } else {
                Some(out)
            }
        }
        "gestures" => {
            v?;
            let out = gestures_overrides(profile);
            if out.as_object().map(|m| m.is_empty()).unwrap_or(true) {
                None
            } else {
                Some(out)
            }
        }
        _ => normalize_scalar(key, v?),
    }
}

/// Whitelist-Settings aus dem Shell-Profil (`profile.json` → `settings`) validiert exportieren.
pub fn from_profile(profile: &Value) -> Map<String, Value> {
    let Some(settings) = profile.get("settings").and_then(|s| s.as_object()) else {
        return Map::new();
    };
    let mut out = Map::new();
    for key in SETTINGS_WHITELIST {
        if let Some(clean) = export_setting(key, settings.get(*key), profile) {
            out.insert((*key).to_string(), clean);
        }
    }
    out
}

/// Bundle aus dem aktuellen lokalen Stand bauen (ohne Secrets, ohne Workspace-Tabs,
/// ohne Startseiten-Suchverlauf, Settings nur Whitelist + validiert).
pub fn build_bundle(
    bookmarks: &bookmarks::Store,
    workspaces: &WorkspaceStore,
    startcfg: &Value,
    profile: &Value,
    device: &str,
    exported: u64,
) -> Bundle {
    Bundle {
        version: SYNC_VERSION,
        device: device.to_string(),
        exported,
        bookmarks: bookmarks.clone(),
        workspaces: export_workspaces(workspaces),
        startcfg: sanitize_startcfg(startcfg),
        settings: from_profile(profile),
    }
}

fn count_bookmarks(items: &[bookmarks::Entry]) -> usize {
    items
        .iter()
        .map(|e| match e {
            bookmarks::Entry::Bookmark { .. } => 1,
            bookmarks::Entry::Folder { items, .. } => count_bookmarks(items),
        })
        .sum()
}

/// Ordner für den Sync prüfen: unterscheidet fehlenden Pfad, Nicht-Ordner und Lesefehler.
pub fn check_sync_dir(dir: &Path) -> Result<(), String> {
    if dir.as_os_str().is_empty() {
        return Err("Kein Sync-Ordner gesetzt".into());
    }
    match std::fs::metadata(dir) {
        Ok(m) if m.is_dir() => Ok(()),
        Ok(_) => Err("Sync-Pfad ist kein Ordner".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err("Sync-Ordner nicht gefunden".into())
        }
        Err(e) => Err(format!("Sync-Ordner nicht lesbar: {e}")),
    }
}

/// `.corrupt`-Sicherung parallel-fest: reserviert den Namen per `create_new`, kopiert
/// hinein und entfernt erst danach das Original (gleiche Namensfolge wie `backup_corrupt`).
fn backup_corrupt_unique(path: &Path) -> bool {
    use std::io::Write;
    let content = match std::fs::read(path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
        Err(_) => return false,
    };
    for n in 0..1024u32 {
        let bak = if n == 0 {
            path.with_extension("json.corrupt")
        } else {
            path.with_extension(format!("json.corrupt.{n}"))
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&bak)
        {
            Ok(mut f) => {
                let ok = f.write_all(&content).is_ok() && f.sync_all().is_ok();
                drop(f);
                if !ok {
                    let _ = std::fs::remove_file(&bak);
                    return false;
                }
                match std::fs::remove_file(path) {
                    Ok(()) => return true,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
                    Err(_) => {
                        let _ = std::fs::remove_file(&bak);
                        return false;
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return false,
        }
    }
    false
}

fn corrupt_or(path: &Path, msg: String) -> String {
    if backup_corrupt_unique(path) {
        msg
    } else {
        format!("{msg} (Sicherung als .corrupt fehlgeschlagen)")
    }
}

/// Remote-Bundle lesen. Nicht vorhanden = `Ok(None)`.
/// Kaputtes JSON oder zu große Datei → Original parallel-fest als `.json.corrupt` sichern,
/// Fehler mit kurzer Meldung (ohne Dateiinhalte).
pub fn load(path: &Path) -> Result<Option<Bundle>, String> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Sync-Datei nicht lesbar: {e}")),
    };
    let max_mb = SYNC_MAX_BYTES / (1024 * 1024);
    if meta.len() > SYNC_MAX_BYTES {
        return Err(corrupt_or(
            path,
            format!("Sync-Datei zu groß (max. {max_mb} MB)"),
        ));
    }
    let raw = std::fs::read(path).map_err(|e| format!("Sync-Datei nicht lesbar: {e}"))?;
    let bundle: Bundle = match serde_json::from_slice(&raw) {
        Ok(b) => b,
        Err(_) => {
            return Err(corrupt_or(
                path,
                "Sync-Datei beschädigt – als .corrupt gesichert".into(),
            ));
        }
    };
    if bundle.version > SYNC_VERSION {
        return Err(format!(
            "Sync-Datei hat ein neueres Format (Version {}) – bitte Glassea aktualisieren",
            bundle.version
        ));
    }
    Ok(Some(bundle))
}

/// `exported` der Remote-Datei für die Anzeige des letzten Sync-Zeitpunkts – nur lesend,
/// ohne `.corrupt`-Umbenennung oder andere Änderungen an Dateien.
pub fn remote_exported(dir: &Path) -> Option<u64> {
    if dir.as_os_str().is_empty() || !dir.is_dir() {
        return None;
    }
    let path = file_path(dir);
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() > SYNC_MAX_BYTES {
        return None;
    }
    let raw = std::fs::read(&path).ok()?;
    let bundle: Bundle = serde_json::from_slice(&raw).ok()?;
    if bundle.version > SYNC_VERSION || bundle.exported == 0 {
        return None;
    }
    Some(bundle.exported)
}

fn unique_tmp_path(path: &Path, seq: u64) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(SYNC_FILE);
    path.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), seq))
}

/// Bundle atomar schreiben: eindeutige Temp-Datei pro Schreibvorgang (PID + Zähler,
/// `create_new`), damit parallele Prozesse/Threads sich nicht gegenseitig die Temp-Datei
/// abschneiden; danach Rename auf die Ziel-Datei (letzter Schreiber gewinnt vollständig).
pub fn save(path: &Path, bundle: &Bundle) -> Result<(), String> {
    use std::io::Write;
    let bytes = serde_json::to_vec_pretty(bundle)
        .map_err(|e| format!("Serialisieren fehlgeschlagen: {e}"))?;
    let max_mb = SYNC_MAX_BYTES / (1024 * 1024);
    if bytes.len() as u64 > SYNC_MAX_BYTES {
        return Err(format!("Sync-Datei zu groß (max. {max_mb} MB)"));
    }
    let mut tmp: Option<PathBuf> = None;
    for _ in 0..1024 {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let cand = unique_tmp_path(path, seq);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&cand)
        {
            Ok(mut f) => {
                let write_res = f.write_all(&bytes).and_then(|_| f.sync_all());
                drop(f);
                if let Err(e) = write_res {
                    let _ = std::fs::remove_file(&cand);
                    return Err(format!("Schreiben fehlgeschlagen: {e}"));
                }
                tmp = Some(cand);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Schreiben fehlgeschlagen: {e}")),
        }
    }
    let Some(tmp) = tmp else {
        return Err("Kein freier Temp-Dateiname für Sync".into());
    };
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(format!("Schreiben fehlgeschlagen: {e}"))
        }
    }
}

/// Wert gilt als „nicht gesetzt": fehlt, null, leerer String/Objekt/Array.
fn is_unset(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.is_empty(),
        Some(Value::Object(m)) => m.is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        _ => false,
    }
}

fn is_unset_startcfg(v: &Value) -> bool {
    v.is_null() || v.as_object().map(|o| o.is_empty()).unwrap_or(false)
}

fn adoptable_remote_settings(
    local_profile: &Value,
    remote: &Map<String, Value>,
) -> Vec<(String, Value)> {
    let local_settings = local_profile.get("settings").and_then(|s| s.as_object());
    let mut out = Vec::new();
    for key in SETTINGS_WHITELIST {
        let Some(v) = remote.get(*key) else { continue };
        let local_set = local_settings
            .map(|s| !is_unset(s.get(*key)))
            .unwrap_or(false);
        if local_set {
            continue;
        }
        if let Some(clean) = normalize_setting(key, v) {
            out.push(((*key).to_string(), clean));
        }
    }
    out
}

/// Merge-Semantik (lokal gewinnt bei Konflikten, danach schreibt `sync_dir` den
/// vereinigten lokalen Stand zurück in die Remote-Datei – letzter Schreiber gewinnt
/// für die Remote-Datei, keine Konfliktkopien):
/// - Lesezeichen: Vereinigung per normalisierter URL (`url_key`), nur http(s), Titel/URL begrenzt.
/// - Workspaces: Remote-Workspaces nur aufnehmen, wenn die ID lokal fehlt; Tab-Listen werden
///   nie übernommen (geleert), Namen über `unique_name` eindeutig; bestehende IDs bleiben lokal.
/// - startcfg: nur übernehmen, wenn lokal leer/ungesetzt; `searches` und Nicht-http(s)-RSS-URLs
///   werden entfernt.
/// - settings: nur Whitelist-Schlüssel, validiert/normalisiert, nur übernehmen, wenn lokal
///   nicht gesetzt.
pub fn merge_remote(local: &mut LocalState<'_>, remote: &Bundle) -> MergeReport {
    let mut report = MergeReport::default();
    report.bookmarks_added = local.bookmarks.merge_missing(&remote.bookmarks);

    local.workspaces.ensure();
    let ws_before = local.workspaces.workspaces.len();
    for raw in &remote.workspaces.workspaces {
        if local.workspaces.workspaces.len() >= crate::WORKSPACES_MAX {
            break;
        }
        if !crate::workspace_id_ok(&raw.id) {
            continue;
        }
        if local.workspaces.workspaces.iter().any(|x| x.id == raw.id) {
            continue;
        }
        let mut w = raw.clone();
        w.tabs.clear();
        w.active = 0;
        w.name = local.workspaces.unique_name(&w.name, None);
        local.workspaces.workspaces.push(w);
    }
    local.workspaces.ensure();
    report.workspaces_added = local.workspaces.workspaces.len().saturating_sub(ws_before);

    let remote_start = sanitize_startcfg(&remote.startcfg);
    if is_unset_startcfg(local.startcfg) && !is_unset_startcfg(&remote_start) {
        *local.startcfg = remote_start;
        report.startcfg_adopted = true;
    }

    let adopted = adoptable_remote_settings(local.profile, &remote.settings);
    if !adopted.is_empty() {
        if !local.profile.is_object() {
            *local.profile = serde_json::json!({});
        }
        if let Some(o) = local.profile.as_object_mut() {
            let s = o.entry("settings").or_insert_with(|| serde_json::json!({}));
            if !s.is_object() {
                *s = serde_json::json!({});
            }
            if let Some(so) = s.as_object_mut() {
                for (key, value) in adopted {
                    so.insert(key.clone(), value);
                    report.settings_adopted.push(key);
                }
            }
        }
    }

    report.bookmarks_total = count_bookmarks(&local.bookmarks.items);
    report.workspaces_total = local.workspaces.workspaces.len();
    report
}

/// Kompletter Sync-Lauf im Ordner `dir`:
/// a. Keine Remote-Datei → eigenes Bundle schreiben (initialer Upload).
/// b. Sonst Remote lesen, lokal mergen und den vereinigten Stand zurückschreiben.
/// Arbeitet auf den übergebenen (meist geklonten) Daten; erst nach erfolgreichem
/// Remote-Save ist das Ergebnis gültig.
pub fn sync_dir(
    dir: &Path,
    mut local: LocalState<'_>,
    device: &str,
    now: u64,
) -> Result<Outcome, String> {
    check_sync_dir(dir)?;
    let path = file_path(dir);
    let remote = load(&path)?;
    let report = match &remote {
        Some(r) => merge_remote(&mut local, r),
        None => MergeReport {
            bookmarks_total: count_bookmarks(&local.bookmarks.items),
            workspaces_total: local.workspaces.workspaces.len(),
            ..Default::default()
        },
    };
    let bundle = build_bundle(
        local.bookmarks,
        local.workspaces,
        local.startcfg,
        local.profile,
        device,
        now,
    );
    save(&path, &bundle)?;
    Ok(Outcome {
        exported: now,
        report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SessionTab, Workspace};

    fn test_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("glassea-sync-test-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_ws(id: &str, name: &str, url: &str) -> Workspace {
        Workspace {
            id: id.into(),
            name: name.into(),
            color: "#60cdff".into(),
            icon: "globe".into(),
            tabs: vec![SessionTab {
                url: url.into(),
                title: "T".into(),
                is_start: false,
            }],
            active: 0,
        }
    }

    fn remote_with_bookmarks(urls: &[&str]) -> bookmarks::Store {
        let mut s = bookmarks::Store::default();
        for u in urls {
            s.add_bookmark(format!("Titel {u}"), u.to_string(), None);
        }
        s
    }

    fn empty_local<'a>(
        bm: &'a mut bookmarks::Store,
        ws: &'a mut WorkspaceStore,
        start: &'a mut Value,
        profile: &'a mut Value,
    ) -> LocalState<'a> {
        LocalState {
            bookmarks: bm,
            workspaces: ws,
            startcfg: start,
            profile,
        }
    }

    #[test]
    fn url_key_normalizes_scheme_host_port_slash_fragment() {
        assert_eq!(
            url_key("HTTPS://Example.COM:443/Path/#frag"),
            "https://example.com/Path"
        );
        assert_eq!(
            url_key("https://example.com/Path"),
            "https://example.com/Path"
        );
        assert_eq!(url_key("http://EXAMPLE.com:80/"), "http://example.com");
        assert_eq!(url_key("http://example.com"), "http://example.com");
        assert_eq!(
            url_key("https://example.com:8443/a/"),
            "https://example.com:8443/a"
        );
        assert_eq!(
            url_key("https://example.com/a?b=1#x"),
            "https://example.com/a?b=1"
        );
        assert_ne!(
            url_key("https://example.com/a?b=1"),
            url_key("https://example.com/a?b=2")
        );
        assert_eq!(url_key("https://example.com///"), "https://example.com");
    }

    #[test]
    fn merge_bookmarks_union_and_dedupe_by_url() {
        let mut local = bookmarks::Store::default();
        local.add_bookmark("A".into(), "https://a.test".into(), None);
        local.add_bookmark("B".into(), "https://b.test".into(), None);
        let mut remote =
            remote_with_bookmarks(&["https://b.test", "https://c.test", "https://a.test"]);
        // Andere Schreibweise derselben URL darf nicht doppelt ankommen.
        remote.add_bookmark("B groß".into(), "HTTPS://B.TEST:443/#frag".into(), None);
        // Remote-Ordner mit neuem und bekanntem Lesezeichen.
        let f = remote.add_folder(None);
        remote.add_bookmark("D".into(), "https://d.test".into(), Some(f));
        remote.add_bookmark("B in Ordner".into(), "https://b.test".into(), Some(f));

        let mut w_local = WorkspaceStore::default();
        w_local.ensure();
        let mut w_remote = WorkspaceStore::default();
        w_remote.ensure();
        let mut start_local = serde_json::json!({});
        let mut profile_local = serde_json::json!({});
        let remote_bundle = Bundle {
            version: 1,
            device: "Test".into(),
            exported: 10,
            bookmarks: remote,
            workspaces: w_remote,
            startcfg: serde_json::json!({}),
            settings: Map::new(),
        };
        let report = merge_remote(
            &mut empty_local(
                &mut local,
                &mut w_local,
                &mut start_local,
                &mut profile_local,
            ),
            &remote_bundle,
        );
        assert_eq!(report.bookmarks_added, 2, "nur c und d sind neu");
        assert_eq!(report.bookmarks_total, 4);
        assert!(local.contains_url("https://a.test"));
        assert!(local.contains_url("https://b.test"));
        assert!(local.contains_url("https://c.test"));
        assert!(local.contains_url("https://d.test"));
        // Keine URL doppelt: zweiter Merge bringt nichts Neues.
        let report2 = merge_remote(
            &mut empty_local(
                &mut local,
                &mut w_local,
                &mut start_local,
                &mut profile_local,
            ),
            &remote_bundle,
        );
        assert_eq!(report2.bookmarks_added, 0);
        assert_eq!(count_bookmarks(&local.items), 4);
    }

    #[test]
    fn merge_bookmarks_rejects_unsafe_schemes_and_limits() {
        let mut local = bookmarks::Store::default();
        let mut remote = bookmarks::Store::default();
        remote.add_bookmark("XSS".into(), "javascript:alert(1)".into(), None);
        remote.add_bookmark("File".into(), "file:///C:/Windows/win.ini".into(), None);
        remote.add_bookmark(
            "Data".into(),
            "data:text/html,<script>alert(1)</script>".into(),
            None,
        );
        remote.add_bookmark(
            "Titel".into(),
            format!("https://example.com/{}", "a".repeat(5000)),
            None,
        );
        remote.add_bookmark("t".repeat(600), "https://ok.test".into(), None);

        let added = local.merge_missing(&remote);
        assert_eq!(added, 2);
        assert_eq!(count_bookmarks(&local.items), 2);
        assert!(local.items.iter().all(|e| match e {
            bookmarks::Entry::Bookmark { url, .. } =>
                url.starts_with("https://") && !url.starts_with("javascript:"),
            bookmarks::Entry::Folder { .. } => false,
        }));
        for e in &local.items {
            if let bookmarks::Entry::Bookmark { title, url, .. } = e {
                assert!(title.chars().count() <= 512);
                assert!(url.chars().count() <= 4096);
            }
        }

        // Remote-Bundle aus JSON mit javascript:-URL wird ebenfalls verworfen.
        let json = r#"{
            "version": 1, "device": "Eve", "exported": 1,
            "bookmarks": {"next_id": 1, "items": [
                {"kind": "bookmark", "id": 1, "title": "bad", "url": "javascript:alert(1)"}
            ]}
        }"#;
        let remote: Bundle = serde_json::from_str(json).unwrap();
        let mut local2 = bookmarks::Store::default();
        assert_eq!(local2.merge_missing(&remote.bookmarks), 0);
        assert_eq!(local2.items.len(), 0);
    }

    #[test]
    fn merge_workspaces_adopts_only_missing_ids_without_tabs_and_unique_names() {
        let mut local = WorkspaceStore::default();
        local.ensure();
        local.workspaces[0].name = "Lokal".into();
        local.workspaces[0].tabs = vec![SessionTab {
            url: "https://lokal.test".into(),
            title: "L".into(),
            is_start: false,
        }];
        local
            .workspaces
            .push(make_ws("2", "Arbeit", "https://lokal-arbeit.test"));

        let mut remote = WorkspaceStore::default();
        remote.ensure();
        remote.workspaces[0].name = "Remote-Name".into();
        remote
            .workspaces
            .push(make_ws("2", "Remote-Arbeit", "https://remote.test"));
        remote
            .workspaces
            .push(make_ws("3", "Arbeit", "https://arbeit.test"));
        remote
            .workspaces
            .push(make_ws("4", "Privat", "https://privat.test"));
        remote
            .workspaces
            .push(make_ws("../boese", "Ungültig", "https://x.test"));

        let mut local_bm = bookmarks::Store::default();
        let mut start = serde_json::json!({});
        let mut profile = serde_json::json!({});
        let remote_bundle = Bundle {
            version: 1,
            device: "Test".into(),
            exported: 20,
            bookmarks: bookmarks::Store::default(),
            workspaces: remote,
            startcfg: serde_json::json!({}),
            settings: Map::new(),
        };
        let report = merge_remote(
            &mut empty_local(&mut local_bm, &mut local, &mut start, &mut profile),
            &remote_bundle,
        );
        assert_eq!(
            report.workspaces_added, 2,
            "IDs 3 und 4 neu, 2 existiert lokal"
        );
        assert_eq!(report.workspaces_total, 4);
        // Bestehende ID gewinnt lokal (kein Tab-Merge, Name bleibt).
        let def = local.workspaces.iter().find(|w| w.id == "default").unwrap();
        assert_eq!(def.name, "Lokal");
        assert_eq!(def.tabs[0].url, "https://lokal.test");
        let local2 = local.workspaces.iter().find(|w| w.id == "2").unwrap();
        assert_eq!(local2.name, "Arbeit");
        assert_eq!(local2.tabs[0].url, "https://lokal-arbeit.test");
        // Neue Workspaces übernehmen keine Tab-Listen, Namen werden eindeutig.
        let adopted = local.workspaces.iter().find(|w| w.id == "3").unwrap();
        assert_eq!(adopted.name, "Arbeit 2");
        assert!(adopted.tabs.is_empty());
        let private = local.workspaces.iter().find(|w| w.id == "4").unwrap();
        assert!(private.tabs.is_empty());
        assert!(local.workspaces.iter().all(|w| w.id != "../boese"));
        assert_eq!(local.active, "default");
        assert!(local.next_id >= 5);
    }

    #[test]
    fn merge_settings_respects_whitelist_normalizes_and_only_adopts_unset() {
        let mut local_profile = serde_json::json!({
            "name": "Nutzer",
            "settings": {
                "search": "https://lokal.test/?q=",
                "password": "geheim-lokal",
                "pin": "1234"
            }
        });
        let mut remote_settings = Map::new();
        remote_settings.insert("search".into(), serde_json::json!("javascript:alert(1)"));
        remote_settings.insert("vertikale_tabs".into(), serde_json::json!("1"));
        remote_settings.insert("https_only".into(), serde_json::json!("false"));
        remote_settings.insert(
            "uebersetzer_url".into(),
            serde_json::json!("https://translate.test/?text={text}"),
        );
        remote_settings.insert(
            "shortcuts".into(),
            serde_json::json!({"tab.new": "ctrl+shift+t", "tab.close": "Ctrl+C", "unbekannt": "Ctrl+Q"}),
        );
        remote_settings.insert(
            "gestures".into(),
            serde_json::json!({"left": "tab.new", "right": "gibt-es-nicht", "up": ""}),
        );
        remote_settings.insert(
            "palette_recent".into(),
            serde_json::json!("view.bookmarks,nav.find,nav.find,BOGUS,view.settings"),
        );
        remote_settings.insert("password".into(), serde_json::json!("remote-geheim"));
        remote_settings.insert("pin".into(), serde_json::json!("9999"));
        remote_settings.insert(
            "bitwarden_session".into(),
            serde_json::json!("bw-token-xyz"),
        );
        remote_settings.insert("sync_dir".into(), serde_json::json!("C:\\Remote"));

        let mut local_bm = bookmarks::Store::default();
        let mut local_ws = WorkspaceStore::default();
        local_ws.ensure();
        let mut local_start = serde_json::json!({});
        let remote = Bundle {
            version: 1,
            device: "Test".into(),
            exported: 30,
            bookmarks: bookmarks::Store::default(),
            workspaces: WorkspaceStore::default(),
            startcfg: serde_json::json!({}),
            settings: remote_settings,
        };
        let report = merge_remote(
            &mut empty_local(
                &mut local_bm,
                &mut local_ws,
                &mut local_start,
                &mut local_profile,
            ),
            &remote,
        );
        let s = &local_profile["settings"];
        assert_eq!(
            s["search"], "https://lokal.test/?q=",
            "lokal gesetzt gewinnt"
        );
        assert_eq!(s["vertikale_tabs"], "1");
        assert_eq!(s["uebersetzer_url"], "https://translate.test/?text={text}");
        assert_eq!(
            s["shortcuts"],
            serde_json::json!({"tab.new": "Ctrl+Shift+T"})
        );
        assert_eq!(
            s["gestures"],
            serde_json::json!({"left": "tab.new", "up": ""})
        );
        assert_eq!(s["palette_recent"], "view.bookmarks,nav.find,view.settings");
        assert!(
            s.get("https_only").is_none(),
            "ungültiger Schalter wird abgelehnt"
        );
        assert_eq!(
            s["password"], "geheim-lokal",
            "nie aus Remote überschrieben"
        );
        assert_eq!(s["pin"], "1234", "PIN bleibt lokal");
        assert!(s.get("bitwarden_session").is_none(), "nicht auf Whitelist");
        assert!(
            s.get("sync_dir").is_none(),
            "sync_dir wird nicht synchronisiert"
        );
        assert_eq!(
            report.settings_adopted,
            vec![
                "uebersetzer_url".to_string(),
                "vertikale_tabs".to_string(),
                "palette_recent".to_string(),
                "shortcuts".to_string(),
                "gestures".to_string()
            ]
        );

        // Remote mit leerem uebersetzer_url und javascript:search wird nicht übernommen.
        let mut local2 = serde_json::json!({"settings": {}});
        let mut bm2 = bookmarks::Store::default();
        let mut ws2 = WorkspaceStore::default();
        ws2.ensure();
        let mut start2 = serde_json::json!({});
        let mut remote2_settings = Map::new();
        remote2_settings.insert("search".into(), serde_json::json!("javascript:alert(1)"));
        remote2_settings.insert("uebersetzer_url".into(), serde_json::json!(""));
        remote2_settings.insert("shortcuts".into(), serde_json::json!({"tab.new": "Ctrl+C"}));
        let remote2 = Bundle {
            version: 1,
            device: "Test".into(),
            exported: 31,
            bookmarks: bookmarks::Store::default(),
            workspaces: WorkspaceStore::default(),
            startcfg: serde_json::json!({}),
            settings: remote2_settings,
        };
        let report2 = merge_remote(
            &mut empty_local(&mut bm2, &mut ws2, &mut start2, &mut local2),
            &remote2,
        );
        assert!(report2.settings_adopted.is_empty());
        assert_eq!(local2["settings"], serde_json::json!({}));
    }

    #[test]
    fn settings_export_uses_validated_values_and_drops_invalid() {
        let profile = serde_json::json!({
            "settings": {
                "search": "javascript:alert(1)",
                "uebersetzer_url": "",
                "vertikale_tabs": "1",
                "https_only": "false",
                "shortcuts": {"tab.new": "ctrl+shift+t", "tab.close": "Ctrl+C", "unknown": "Ctrl+Q"},
                "gestures": {"left": "", "right": "gibt-es-nicht"},
                "palette_recent": "view.bookmarks,view.bookmarks,BOGUS,view.settings",
                "password": "darf-nicht-raus"
            }
        });
        let out = from_profile(&profile);
        assert!(
            out.get("search").is_none(),
            "javascript:-Suche wird nicht exportiert"
        );
        assert!(
            out.get("uebersetzer_url").is_none(),
            "leeres uebersetzer_url wird übersprungen"
        );
        assert_eq!(out["vertikale_tabs"], "1");
        assert!(out.get("https_only").is_none(), "Schalter nur 0/1");
        assert_eq!(
            out["shortcuts"],
            serde_json::json!({"tab.new": "Ctrl+Shift+T"})
        );
        assert_eq!(out["gestures"], serde_json::json!({"left": ""}));
        assert_eq!(out["palette_recent"], "view.bookmarks,view.settings");
        assert!(!out.contains_key("password"));

        // Zu großes verschachteltes Objekt wird abgelehnt.
        let mut big = Map::new();
        big.insert(
            "tab.new".into(),
            serde_json::json!("x".repeat(SETTINGS_MAX_OBJECT_BYTES)),
        );
        assert!(normalize_shortcuts(&Value::Object(big)).is_none());
    }

    #[test]
    fn startcfg_export_and_merge_strip_searches_and_unsafe_rss() {
        let local_start = serde_json::json!({
            "searches": ["geheim"],
            "widgets": ["searches"],
            "layout": [
                {"id": "r1", "type": "rss", "config": {"url": "javascript:alert(1)"}},
                {"id": "r2", "type": "rss", "config": {"url": "https://feed.test/rss"}},
                {"id": "r3", "type": "rss", "config": {"url": "file:///C:/feed.xml"}}
            ]
        });
        let bm = bookmarks::Store::default();
        let mut store = WorkspaceStore::default();
        store.ensure();
        let profile = serde_json::json!({});
        let bundle = build_bundle(&bm, &store, &local_start, &profile, "PC", 1);
        assert!(bundle.startcfg.get("searches").is_none());
        let layout = bundle.startcfg["layout"].as_array().unwrap();
        assert!(layout[0]["config"].get("url").is_none());
        assert_eq!(layout[1]["config"]["url"], "https://feed.test/rss");
        assert!(layout[2]["config"].get("url").is_none());
        let raw = serde_json::to_string(&bundle).unwrap();
        assert!(!raw.contains("geheim"));

        // Remote mit nur Suchverlauf wird nicht übernommen.
        let mut local_bm = bookmarks::Store::default();
        let mut local_ws = WorkspaceStore::default();
        local_ws.ensure();
        let mut local_cfg = serde_json::json!({});
        let mut local_profile = serde_json::json!({});
        let remote_only_searches = Bundle {
            version: 1,
            device: "Test".into(),
            exported: 2,
            bookmarks: bookmarks::Store::default(),
            workspaces: WorkspaceStore::default(),
            startcfg: serde_json::json!({"searches": ["geheim"]}),
            settings: Map::new(),
        };
        let r = merge_remote(
            &mut empty_local(
                &mut local_bm,
                &mut local_ws,
                &mut local_cfg,
                &mut local_profile,
            ),
            &remote_only_searches,
        );
        assert!(!r.startcfg_adopted);
        assert_eq!(local_cfg, serde_json::json!({}));

        // Remote mit gültiger Config + Suchverlauf + unsafe RSS: Suchverlauf und URL fliegen raus.
        let remote_mixed = Bundle {
            version: 1,
            device: "Test".into(),
            exported: 3,
            bookmarks: bookmarks::Store::default(),
            workspaces: WorkspaceStore::default(),
            startcfg: serde_json::json!({
                "searches": ["geheim"],
                "widgets": ["searches"],
                "layout": [{"id": "r1", "type": "rss", "config": {"url": "javascript:alert(1)"}}]
            }),
            settings: Map::new(),
        };
        let r2 = merge_remote(
            &mut empty_local(
                &mut local_bm,
                &mut local_ws,
                &mut local_cfg,
                &mut local_profile,
            ),
            &remote_mixed,
        );
        assert!(r2.startcfg_adopted);
        assert!(local_cfg.get("searches").is_none());
        assert_eq!(local_cfg["widgets"], serde_json::json!(["searches"]));
        assert!(local_cfg["layout"][0]["config"].get("url").is_none());
    }

    #[test]
    fn merge_startcfg_only_when_local_unset() {
        let mut local_bm = bookmarks::Store::default();
        let mut local_ws = WorkspaceStore::default();
        local_ws.ensure();
        let mut profile = serde_json::json!({});
        let remote = Bundle {
            version: 1,
            device: "Test".into(),
            exported: 40,
            bookmarks: bookmarks::Store::default(),
            workspaces: WorkspaceStore::default(),
            startcfg: serde_json::json!({"wetter": "off"}),
            settings: Map::new(),
        };
        let mut empty_start = serde_json::json!({});
        let r1 = merge_remote(
            &mut empty_local(&mut local_bm, &mut local_ws, &mut empty_start, &mut profile),
            &remote,
        );
        assert!(r1.startcfg_adopted);
        assert_eq!(empty_start["wetter"], "off");

        let mut own_start = serde_json::json!({"wetter": "on"});
        let r2 = merge_remote(
            &mut empty_local(&mut local_bm, &mut local_ws, &mut own_start, &mut profile),
            &remote,
        );
        assert!(!r2.startcfg_adopted);
        assert_eq!(own_start["wetter"], "on");
    }

    #[test]
    fn bundle_roundtrip_and_tolerant_defaults() {
        let dir = test_dir("roundtrip");
        let mut bm = bookmarks::Store::default();
        bm.add_bookmark("A".into(), "https://a.test".into(), None);
        bm.add_bookmark("B".into(), "https://b.test".into(), None);
        let mut store = WorkspaceStore::default();
        store.ensure();
        store
            .workspaces
            .push(make_ws("2", "Arbeit", "https://arbeit.test"));
        let profile = serde_json::json!({ "settings": {
            "search": "https://s.test/?q=",
            "vertikale_tabs": "1",
            "password": "darf-nicht-raus"
        }});
        let start = serde_json::json!({"wetter": "off", "searches": ["geheim"]});
        let bundle = build_bundle(&bm, &store, &start, &profile, "Mein-PC", 1_700_000_000);
        let path = file_path(&dir);
        save(&path, &bundle).unwrap();
        let loaded = load(&path).unwrap().unwrap();
        assert_eq!(loaded.version, 1);
        assert_eq!(loaded.device, "Mein-PC");
        assert_eq!(loaded.exported, 1_700_000_000);
        assert_eq!(count_bookmarks(&loaded.bookmarks.items), 2);
        assert_eq!(loaded.workspaces.workspaces.len(), 2);
        assert!(
            loaded
                .workspaces
                .workspaces
                .iter()
                .all(|w| w.tabs.is_empty()),
            "keine Session-Tabs im Bundle"
        );
        assert_eq!(loaded.startcfg["wetter"], "off");
        assert!(loaded.startcfg.get("searches").is_none());
        assert_eq!(loaded.settings["search"], "https://s.test/?q=");
        assert_eq!(loaded.settings["vertikale_tabs"], "1");
        assert!(!loaded.settings.contains_key("password"));
        let raw = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).to_string();
        assert!(!raw.contains("darf-nicht-raus"));
        assert!(!raw.contains("geheim"));
        assert!(
            !raw.contains("arbeit.test"),
            "Workspace-Tabs werden nicht serialisiert"
        );

        // Unbekannte Felder werden toleriert, fehlende Felder ergänzt.
        let loose = serde_json::json!({
            "version": 1,
            "device": "Anderes-Gerat",
            "zukunftsFeld": {"x": 1},
            "settings": {"search": "https://x.test/?q=", "unbekannt": "y"}
        });
        let parsed: Bundle = serde_json::from_value(loose).unwrap();
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.device, "Anderes-Gerat");
        assert_eq!(parsed.exported, 0);
        assert_eq!(count_bookmarks(&parsed.bookmarks.items), 0);
        assert_eq!(parsed.workspaces.workspaces.len(), 0);
        assert_eq!(parsed.startcfg, serde_json::json!({}));
        assert_eq!(parsed.settings["search"], "https://x.test/?q=");

        // Neuerer Formatstand wird abgelehnt, ohne die Datei zu zerstören.
        let newer = serde_json::json!({"version": 99, "device": "X"});
        std::fs::write(&path, newer.to_string()).unwrap();
        assert!(load(&path).is_err());
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remote_exported_reads_without_modifying_files() {
        let dir = test_dir("remote-exported");
        let path = file_path(&dir);
        assert_eq!(remote_exported(&dir), None);
        let bm = bookmarks::Store::default();
        let mut store = WorkspaceStore::default();
        store.ensure();
        let profile = serde_json::json!({});
        let bundle = build_bundle(&bm, &store, &serde_json::json!({}), &profile, "PC", 123456);
        save(&path, &bundle).unwrap();
        assert_eq!(remote_exported(&dir), Some(123456));
        assert_eq!(remote_exported(Path::new("")), None);
        // Kaputte Datei bleibt beim Lesen liegen (keine Umbenennung durch die Anzeige).
        std::fs::write(&path, "{ kaputt").unwrap();
        assert_eq!(remote_exported(&dir), None);
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_remote_file_is_backed_up_as_corrupt() {
        let dir = test_dir("corrupt");
        let path = file_path(&dir);
        std::fs::write(&path, "{ kaputt").unwrap();
        let err = load(&path).err().unwrap();
        assert!(err.contains("beschädigt"));
        assert!(!path.exists(), "Original wurde weggesichert");
        let bak = dir.join("glassea-sync.json.corrupt");
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), "{ kaputt");

        // Zweite kaputte Datei überschreibt die erste Sicherung nicht.
        std::fs::write(&path, "noch kaputt").unwrap();
        assert!(load(&path).is_err());
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), "{ kaputt");
        assert_eq!(
            std::fs::read_to_string(dir.join("glassea-sync.json.corrupt.1")).unwrap(),
            "noch kaputt"
        );

        // sync_dir bricht ab und schreibt nichts Neues.
        let mut bm = bookmarks::Store::default();
        let mut ws = WorkspaceStore::default();
        ws.ensure();
        let mut start = serde_json::json!({});
        let mut profile = serde_json::json!({});
        std::fs::write(&path, "und noch kaputt").unwrap();
        let res = sync_dir(
            &dir,
            empty_local(&mut bm, &mut ws, &mut start, &mut profile),
            "Test",
            100,
        );
        assert!(res.is_err());
        assert!(!path.exists());
        assert_eq!(
            std::fs::read_to_string(dir.join("glassea-sync.json.corrupt.2")).unwrap(),
            "und noch kaputt"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parallel_corrupt_backups_use_unique_names() {
        let dir = test_dir("corrupt-parallel");
        let path = file_path(&dir);
        std::fs::write(&path, "{ kaputt parallel").unwrap();
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let p = path.clone();
                std::thread::spawn(move || load(&p).is_err())
            })
            .collect();
        for h in handles {
            let _ = h.join().unwrap();
        }
        assert!(!path.exists());
        let baks: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt"))
            .collect();
        assert!(!baks.is_empty());
        for b in &baks {
            assert_eq!(
                std::fs::read_to_string(b.path()).unwrap(),
                "{ kaputt parallel"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_remote_file_is_rejected_and_corrupt() {
        let dir = test_dir("oversize");
        let path = file_path(&dir);
        let f = std::fs::File::create(&path).unwrap();
        f.set_len(SYNC_MAX_BYTES + 1).unwrap();
        drop(f);
        let err = load(&path).err().unwrap();
        assert!(err.contains("zu groß"), "Fehler: {err}");
        assert!(!path.exists());
        assert!(dir.join("glassea-sync.json.corrupt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_saves_use_unique_temp_files_and_never_truncate() {
        let dir = test_dir("concurrent-save");
        let path = file_path(&dir);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
        let mut handles = Vec::new();
        for i in 0..4u64 {
            let path = path.clone();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                let mut bm = bookmarks::Store::default();
                bm.add_bookmark(format!("T{i}"), format!("https://t{i}.test"), None);
                let mut store = WorkspaceStore::default();
                store.ensure();
                let profile = serde_json::json!({ "settings": {
                    "search": format!("https://s{i}.test/?q="),
                    "vertikale_tabs": "1"
                }});
                let bundle = build_bundle(
                    &bm,
                    &store,
                    &serde_json::json!({}),
                    &profile,
                    &format!("PC-{i}"),
                    100 + i,
                );
                barrier.wait();
                for _ in 0..10 {
                    save(&path, &bundle).unwrap();
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let loaded = load(&path).unwrap().unwrap();
        assert!(loaded.device.starts_with("PC-"));
        assert_eq!(count_bookmarks(&loaded.bookmarks.items), 1);
        assert!(loaded.version == 1);
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            assert!(
                !name.ends_with(".tmp"),
                "Temp-Datei zurückgeblieben: {name}"
            );
        }
        assert!(!dir.join("glassea-sync.tmp").exists());
        // Temp-Namen enthalten PID und Zähler, damit Prozesse sich nicht kollidieren.
        let a = unique_tmp_path(&path, 1);
        let b = unique_tmp_path(&path, 2);
        assert_ne!(a, b);
        assert!(
            a.to_string_lossy()
                .contains(&std::process::id().to_string())
        );
        assert!(a.to_string_lossy().ends_with(".tmp"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn whitelist_never_contains_secrets() {
        for bad in [
            "password",
            "passwort",
            "pin",
            "bitwarden",
            "bitwarden_path",
            "bitwarden_session",
            "credentials",
            "downloads",
            "history",
            "session",
            "tabs",
            "cookies",
            "sync_dir",
        ] {
            assert!(
                !SETTINGS_WHITELIST.contains(&bad),
                "{bad} darf nicht auf der Whitelist stehen"
            );
        }
        let profile = serde_json::json!({
            "name": "Max",
            "avatar": "data:image/png;base64,xx",
            "settings": {
                "search": "https://s.test/?q=",
                "uebersetzer_url": "https://t.test/?u={url}",
                "vertikale_tabs": "1",
                "https_only": "0",
                "altpeek": "0",
                "sitzung_wiederherstellen": "0",
                "palette_recent": "nav.find",
                "shortcuts": {"tab.new": "Ctrl+Shift+T"},
                "gestures": {"left": "tab.new"},
                "password": "super-geheim-pw",
                "pin": "4711",
                "bitwarden_session": "bw-session-token",
                "bitwarden_path": "C:\\bw.exe",
                "credentials": [{"origin": "https://a.test", "user": "u", "pass": "pw"}],
                "downloads": ["C:\\geheim.pdf"],
                "history": [["Titel", "https://besucht.test"]],
                "session": {"tabs": ["https://tab.test"]},
                "session_tabs": ["https://tab2.test"],
                "cookies": "sid=abc",
                "sync_dir": "C:\\Users\\max\\Sync"
            }
        });
        let subset = from_profile(&profile);
        let keys: Vec<&str> = subset.keys().map(|s| s.as_str()).collect();
        assert_eq!(keys.len(), 9, "genau die Whitelist: {keys:?}");
        for k in SETTINGS_WHITELIST {
            assert!(subset.contains_key(*k), "{k} fehlt");
        }
        assert_eq!(subset["search"], "https://s.test/?q=");
        let text = serde_json::to_string(&subset).unwrap();
        for secret in [
            "super-geheim-pw",
            "4711",
            "bw-session-token",
            "C:\\\\bw.exe",
            "geheim.pdf",
            "besucht.test",
            "tab.test",
            "tab2.test",
            "sid=abc",
            "Max",
            "data:image",
        ] {
            assert!(
                !text.contains(secret),
                "Secret {secret} wurde serialisiert: {text}"
            );
        }
        // Auch das volle Bundle enthält keine Secrets.
        let mut bm = bookmarks::Store::default();
        bm.add_bookmark("A".into(), "https://a.test".into(), None);
        let mut ws = WorkspaceStore::default();
        ws.ensure();
        let bundle = build_bundle(&bm, &ws, &serde_json::json!({}), &profile, "PC", 5);
        let full = serde_json::to_string(&bundle).unwrap();
        for secret in [
            "super-geheim-pw",
            "4711",
            "bw-session-token",
            "besucht.test",
            "sid=abc",
            "geheim.pdf",
        ] {
            assert!(!full.contains(secret), "Secret {secret} im Bundle");
        }
    }

    #[test]
    fn sync_dir_initial_upload_then_merge_and_write_back() {
        let dir = test_dir("endtoend");
        let path = file_path(&dir);
        let mut bm = bookmarks::Store::default();
        bm.add_bookmark("A".into(), "https://a.test".into(), None);
        let mut ws = WorkspaceStore::default();
        ws.ensure();
        ws.workspaces.push(ws_work());
        let mut start = serde_json::json!({"wetter": "off", "searches": ["geheim"]});
        let mut profile = serde_json::json!({"settings": {"search": "https://s1.test/?q="}});
        assert!(!path.exists());
        let out = sync_dir(
            &dir,
            empty_local(&mut bm, &mut ws, &mut start, &mut profile),
            "PC-1",
            1000,
        )
        .unwrap();
        assert_eq!(out.report.bookmarks_added, 0);
        assert_eq!(out.report.bookmarks_total, 1);
        assert_eq!(out.report.workspaces_total, 2);
        assert_eq!(out.exported, 1000);
        assert!(path.exists());
        let remote: Bundle = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(remote.exported, 1000);
        assert_eq!(remote.device, "PC-1");
        assert_eq!(count_bookmarks(&remote.bookmarks.items), 1);
        assert_eq!(remote.settings["search"], "https://s1.test/?q=");
        assert!(remote.startcfg.get("searches").is_none());
        assert!(
            remote
                .workspaces
                .workspaces
                .iter()
                .all(|w| w.tabs.is_empty())
        );
        assert!(!String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("geheim"));

        // Zweites Gerät mit eigenem Lesezeichen und eigener Einstellung:
        let mut bm2 = bookmarks::Store::default();
        bm2.add_bookmark("B".into(), "https://b.test".into(), None);
        let mut ws2 = WorkspaceStore::default();
        ws2.ensure();
        let mut start2 = serde_json::json!({});
        let mut profile2 = serde_json::json!({"settings": {}});
        let out2 = sync_dir(
            &dir,
            empty_local(&mut bm2, &mut ws2, &mut start2, &mut profile2),
            "PC-2",
            2000,
        )
        .unwrap();
        assert_eq!(out2.report.bookmarks_added, 1);
        assert_eq!(out2.report.bookmarks_total, 2);
        assert_eq!(out2.report.workspaces_added, 1);
        assert!(out2.report.startcfg_adopted);
        assert_eq!(out2.report.settings_adopted, vec!["search".to_string()]);
        assert_eq!(start2["wetter"], "off");
        assert!(start2.get("searches").is_none());
        // Remote enthält jetzt die Vereinigung (von PC-2 zurückgeschrieben).
        let remote2: Bundle = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(remote2.exported, 2000);
        assert_eq!(remote2.device, "PC-2");
        assert_eq!(count_bookmarks(&remote2.bookmarks.items), 2);
        assert_eq!(remote2.workspaces.workspaces.len(), 2);
        assert!(
            remote2
                .workspaces
                .workspaces
                .iter()
                .all(|w| w.tabs.is_empty())
        );
        assert_eq!(remote2.startcfg["wetter"], "off");
        assert_eq!(remote2.settings["search"], "https://s1.test/?q=");
        assert!(bm2.contains_url("https://a.test"));
        assert!(bm2.contains_url("https://b.test"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn ws_work() -> Workspace {
        Workspace {
            id: "2".into(),
            name: "Arbeit".into(),
            color: "#69db7c".into(),
            icon: "folder".into(),
            tabs: vec![SessionTab {
                url: "https://arbeit.test".into(),
                title: "Arbeit".into(),
                is_start: false,
            }],
            active: 0,
        }
    }

    #[test]
    fn sync_dir_missing_or_unset_or_not_dir_errors() {
        let dir = test_dir("not-dir");
        let file = dir.join("datei.txt");
        std::fs::write(&file, "x").unwrap();
        let mut bm = bookmarks::Store::default();
        bm.add_bookmark("Lokal".into(), "https://lokal.test".into(), None);
        let mut store = WorkspaceStore::default();
        store.ensure();
        let mut start = serde_json::json!({});
        let mut profile = serde_json::json!({});
        let err = sync_dir(
            Path::new(""),
            empty_local(&mut bm, &mut store, &mut start, &mut profile),
            "PC",
            1,
        )
        .err()
        .unwrap();
        assert!(err.contains("Kein Sync-Ordner"));
        let err = sync_dir(
            &dir.join("gibt-es-sicher-nicht"),
            empty_local(&mut bm, &mut store, &mut start, &mut profile),
            "PC",
            1,
        )
        .err()
        .unwrap();
        assert!(err.contains("nicht gefunden"));
        let err = sync_dir(
            &file,
            empty_local(&mut bm, &mut store, &mut start, &mut profile),
            "PC",
            1,
        )
        .err()
        .unwrap();
        assert!(err.contains("kein Ordner"));
        // Fehler ändert den lokalen Stand nicht.
        assert_eq!(count_bookmarks(&bm.items), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
