//! Userscripts, User-CSS und App-Theme (Vorbild Vivaldi / Zen Boosts, v0 nur lokale Dateien).
//!
//! Ablage in `profox-data`:
//! - `userscripts\<name>.js` + `userscripts.json` (`enabled`, `name`, `matches`, `run_at`)
//! - `usercss\<name>.css` + `usercss.json` (`enabled`, `matches`)
//! - `theme.css` + `theme.json` (`enabled`, `accent`)
//!
//! Sicherheit:
//! - Nur lokale Dateien, kein Remote-Download; Dateien max. `MAX_BYTES` (256 KiB), JSON-Metadaten
//!   max. `META_MAX_BYTES` (1 MiB, wird vor dem Einlesen geprüft).
//! - JSON-Metadaten werden atomar geschrieben; kaputte/übergroße JSON-Dateien werden als
//!   `*.json.corrupt` gesichert und nie still überschrieben. Zustand ändert sich erst nach
//!   erfolgreicher Persistenz.
//! - Userscripts laufen bewusst mit vollem Seitenzugriff in den Tab-Webviews. Sie werden nie in die
//!   Chrome-/User-Space-Webview injiziert und können über die Shell-IPC keine Glassea-Einstellungen
//!   (`profile.json`, `theme.json`, `userscripts.json`, …) ändern. Sie erben aber `window.ipc`
//!   (Content-IPC-Klasse wie jede Seite) und können wie Seitenskripte Cookies/Formulare lesen.
//! - Theme-CSS läuft in der privilegierten Chrome-Leiste: `@import` und `url(...)` mit
//!   Nicht-`data:`-Zielen werden vor der Injektion entfernt (`sanitize_theme_css`).
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

pub const MAX_BYTES: usize = 256 * 1024;
pub const META_MAX_BYTES: usize = 1024 * 1024;
pub const USERCSS_ID: &str = "profox-usercss";
pub const THEME_CSS_ID: &str = "profox-app-theme";

const TOO_LARGE_MSG: &str = "Datei zu groß (max. 256 KiB)";
const LOCKED_MSG: &str = "Metadaten gesperrt: .corrupt-Sicherung fehlgeschlagen";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunAt {
    Start,
    End,
}

impl RunAt {
    pub fn as_str(self) -> &'static str {
        match self {
            RunAt::Start => "document-start",
            RunAt::End => "document-end",
        }
    }

    /// Nur `document-start` und `document-end`; alles andere fällt auf `document-end`.
    fn parse(s: &str) -> RunAt {
        if s.trim().eq_ignore_ascii_case("document-start") {
            RunAt::Start
        } else {
            RunAt::End
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    UserScript,
    UserCss,
}

impl Kind {
    pub fn dir_name(self) -> &'static str {
        match self {
            Kind::UserScript => "userscripts",
            Kind::UserCss => "usercss",
        }
    }

    pub fn meta_file(self) -> &'static str {
        match self {
            Kind::UserScript => "userscripts.json",
            Kind::UserCss => "usercss.json",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Kind::UserScript => "js",
            Kind::UserCss => "css",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String, // Dateiname ohne Endung
    pub name: String,
    pub enabled: bool,
    pub matches: Vec<String>,
    pub run_at: RunAt,
    pub code: String,
    pub too_large: bool,
    pub error: String, // leer = lesbar; sonst Grund (z. B. Nicht-UTF-8) – nie injizieren
}

impl Item {
    pub fn blocked_reason(&self) -> Option<String> {
        if self.too_large {
            Some(TOO_LARGE_MSG.to_string())
        } else if !self.error.is_empty() {
            Some(self.error.clone())
        } else {
            None
        }
    }

    pub fn is_blocked(&self) -> bool {
        self.too_large || !self.error.is_empty()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct MetaEntry {
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    name: String,
    #[serde(default)]
    matches: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run_at: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Default, Serialize, Deserialize)]
struct MetaFile {
    #[serde(default)]
    items: BTreeMap<String, MetaEntry>,
}

#[derive(Clone, Debug)]
pub struct Store {
    pub kind: Kind,
    pub dir: PathBuf,
    pub meta_path: PathBuf,
    pub items: Vec<Item>,
    pub locked: bool, // Meta-Datei unlesbar und .corrupt-Sicherung fehlgeschlagen -> nicht überschreiben
    // Original-Metadaten von Dateien, die wegen Größe/Lesefehler nicht injiziert werden: ein
    // späteres `save()` darf deren Eintrag nicht mit leeren Werten überschreiben.
    preserved_meta: BTreeMap<String, MetaEntry>,
}

/// Geparste Kopf-Metadaten eines Userscripts (Tampermonkey-Stil).
#[derive(Clone, Debug, PartialEq)]
pub struct UserScriptMeta {
    pub name: String,
    pub matches: Vec<String>,
    pub run_at: RunAt,
}

impl Default for UserScriptMeta {
    fn default() -> Self {
        UserScriptMeta { name: String::new(), matches: vec![], run_at: RunAt::End }
    }
}

/// Liest den `// ==UserScript==` … `// ==/UserScript==`-Kopf.
/// Unterstützt nur `@name`, `@match` (mehrfach) und `@run-at` (`document-start|document-end`).
/// Es zählen nur die unmittelbar folgenden `//`-Zeilen; fehlt das schließende `// ==/UserScript==`,
/// werden keine Metadaten übernommen. Fehlt `@match`, bleibt `matches` leer -> nie injizieren.
pub fn parse_userscript_meta(source: &str) -> UserScriptMeta {
    let mut meta = UserScriptMeta::default();
    let mut lines = source.lines().map(|l| l.trim_start_matches('\u{feff}').trim());
    loop {
        match lines.next() {
            Some(l) if l == "// ==UserScript==" => break,
            Some(_) => continue,
            None => return meta,
        }
    }
    let mut closed = false;
    for line in lines {
        let Some(rest) = line.strip_prefix("//") else { break };
        let rest = rest.trim();
        if rest == "==/UserScript==" {
            closed = true;
            break;
        }
        let Some((key, val)) = rest.split_once(|c: char| c.is_whitespace()) else { continue };
        let val = val.trim();
        match key {
            "@name" if meta.name.is_empty() => meta.name = val.to_string(),
            "@match" if !val.is_empty() => meta.matches.push(val.to_string()),
            "@run-at" => meta.run_at = RunAt::parse(val),
            _ => {}
        }
    }
    if !closed {
        return UserScriptMeta::default();
    }
    meta
}

/// Liest `@match`-Zeilen aus dem Kopf einer User-CSS-Datei:
/// `@match <pattern>` oder `/* @match <pattern> */` (auch mehrzeilig im Kopfkommentar).
/// Der Kopf endet mit der ersten echten CSS-Regel.
pub fn parse_usercss_matches(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_comment = false;
    for raw in source.lines() {
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        if in_comment {
            if let Some(end) = line.find("*/") {
                push_css_match(&line[..end], &mut out);
                in_comment = false;
                if !line[end + 2..].trim().is_empty() {
                    break;
                }
                continue;
            }
            push_css_match(line, &mut out);
            continue;
        }
        if let Some(rest) = line.strip_prefix("/*") {
            if let Some(end) = rest.find("*/") {
                push_css_match(&rest[..end], &mut out);
                if !rest[end + 2..].trim().is_empty() {
                    break;
                }
                continue;
            }
            push_css_match(rest, &mut out);
            in_comment = true;
            continue;
        }
        if let Some(rest) = line.strip_prefix("@match") {
            if rest.starts_with(|c: char| c.is_whitespace()) {
                let pat = rest.trim().trim_end_matches(';').trim();
                if !pat.is_empty() {
                    out.push(pat.to_string());
                }
                continue;
            }
        }
        break; // erste echte CSS-Regel -> Kopf zu Ende
    }
    out
}

fn push_css_match(s: &str, out: &mut Vec<String>) {
    let s = s.trim().trim_start_matches('*').trim();
    let Some(rest) = s.strip_prefix("@match") else { return };
    if !rest.starts_with(|c: char| c.is_whitespace()) {
        return;
    }
    let pat = rest.trim().trim_end_matches("*/").trim().trim_end_matches(';').trim();
    if !pat.is_empty() {
        out.push(pat.to_string());
    }
}

/// Match-Pattern im Chrome-/Tampermonkey-Stil: `<scheme>://<host><path>` oder `<all_urls>`.
/// `*` als Schema = http/https; Host `*` = beliebig, `*.domain` = Domain + Subdomains.
/// Pfad ist ein Glob (`*` = beliebige Zeichenfolge). Fragment wird ignoriert; Schema/Host
/// werden case-insensitiv verglichen, Ports (auch bei IPv6 `[::1]:8443`) ignoriert.
pub fn match_pattern(pattern: &str, url: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.is_empty() || url.is_empty() {
        return false;
    }
    let Some((uscheme, uhost, upath)) = parse_url(url) else { return false };
    if pattern == "<all_urls>" {
        return matches!(uscheme.as_str(), "http" | "https" | "file");
    }
    let Some((pscheme, rest)) = pattern.split_once("://") else { return false };
    let scheme_ok = if pscheme == "*" {
        matches!(uscheme.as_str(), "http" | "https")
    } else {
        pscheme.eq_ignore_ascii_case(&uscheme)
    };
    if !scheme_ok {
        return false;
    }
    let (phost_raw, ppath) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/*"),
    };
    let phost = host_pattern(phost_raw);
    let host_ok = if phost == "*" {
        true
    } else if let Some(dom) = phost.strip_prefix("*.") {
        !dom.is_empty() && (uhost == dom || uhost.ends_with(&format!(".{dom}")))
    } else {
        uhost == phost
    };
    host_ok && glob_match(ppath, &upath)
}

fn host_pattern(raw: &str) -> String {
    let raw = raw.to_ascii_lowercase();
    if raw.starts_with('[') {
        return match raw.find(']') {
            Some(i) => raw[..=i].to_string(),
            None => raw,
        };
    }
    match raw.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => h.to_string(),
        _ => raw,
    }
}

/// Zerlegt eine URL in (Schema kleingeschrieben, Host ohne Port/Userinfo kleingeschrieben,
/// Pfad inkl. Query). IPv6-Hosts bleiben inklusive Klammern, z. B. `[::1]`.
fn parse_url(url: &str) -> Option<(String, String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.is_empty() {
        return None;
    }
    let rest = rest.split('#').next().unwrap_or("");
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let auth = &rest[..end];
    let hostport = auth.rsplit('@').next().unwrap_or(auth);
    let host = if hostport.starts_with('[') {
        hostport.split(']').next().map(|h| format!("{h}]")).unwrap_or_else(|| hostport.to_string())
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => h.to_string(),
            _ => hostport.to_string(),
        }
    };
    let tail = &rest[end..];
    let path = if tail.is_empty() {
        "/".to_string()
    } else if tail.starts_with('?') {
        format!("/{tail}")
    } else {
        tail.to_string()
    };
    Some((scheme.to_ascii_lowercase(), host.to_ascii_lowercase(), path))
}

/// Glob-Match mit `*` als Platzhalter für beliebig viele Zeichen (inkl. `/`).
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(sp) = star {
            pi = sp + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Leere Liste (z. B. fehlendes `@match`) matcht nie – explizit keine Injektion.
pub fn matches_url(patterns: &[String], url: &str) -> bool {
    !patterns.is_empty() && patterns.iter().any(|p| match_pattern(p, url))
}

/// Prüft, ob die aktuelle Webview-URL noch zur Event-URL passt (Schutz vor Redirect-Race
/// bei der document-end-/User-CSS-Injektion). Fragment, Schema-/Host-Großschreibung und ein
/// fehlender Wurzel-Slash werden normalisiert.
pub fn page_urls_match(event_url: &str, current_url: &str) -> bool {
    !event_url.trim().is_empty()
        && !current_url.trim().is_empty()
        && canonical_page_url(event_url) == canonical_page_url(current_url)
}

fn canonical_page_url(url: &str) -> String {
    let u = url.trim();
    let no_frag = u.split('#').next().unwrap_or("");
    let Some((scheme, rest)) = no_frag.split_once("://") else { return no_frag.to_string() };
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let auth = rest[..end].to_ascii_lowercase();
    let tail = &rest[end..];
    let tail = if tail.is_empty() {
        "/".to_string()
    } else if tail.starts_with('?') {
        format!("/{tail}")
    } else {
        tail.to_string()
    };
    format!("{}://{}{}", scheme.to_ascii_lowercase(), auth, tail)
}

fn parse_item(kind: Kind, code: &str, id: &str) -> UserScriptMeta {
    match kind {
        Kind::UserScript => {
            let m = parse_userscript_meta(code);
            UserScriptMeta {
                name: if m.name.is_empty() { id.to_string() } else { m.name },
                matches: m.matches,
                run_at: m.run_at,
            }
        }
        Kind::UserCss => UserScriptMeta {
            name: id.to_string(),
            matches: parse_usercss_matches(code),
            run_at: RunAt::End,
        },
    }
}

const WIN_RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

fn is_reserved_device(name: &str) -> bool {
    WIN_RESERVED.iter().any(|r| r.eq_ignore_ascii_case(name))
}

/// Dateinamen-sichere ID (alphanumerisch, `-`, `_`; kleingeschrieben, max. 48 Zeichen).
/// Windows-Gerätenamen (CON, NUL, COM1–9, LPT1–9 …) werden zu `<name>-file`.
pub fn slug_id(name: &str, fallback: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let mut s = out.trim_matches('-').to_string();
    if s.len() > 48 {
        s.truncate(48);
        s = s.trim_end_matches('-').to_string();
    }
    if s.is_empty() {
        s = fallback.to_string();
    }
    if is_reserved_device(&s) {
        s = format!("{s}-file");
    }
    s
}

/// Atomar mit vollem Dateinamen als Temp-Datei (`theme.css.tmp` statt `theme.tmp`), damit
/// z. B. `theme.css` und `theme.json` sich nicht gegenseitig überschreiben.
fn write_atomic_full(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = path.with_file_name(format!("{name}.tmp"));
    std::fs::write(&tmp, data)?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

enum MetaRead {
    Missing,
    Ok(String),
    Corrupt,
}

/// JSON-Metadaten mit Größenlimit vor dem Einlesen.
fn read_meta_file(path: &Path, max: usize) -> MetaRead {
    match std::fs::metadata(path) {
        Ok(m) => {
            if m.len() as usize > max {
                return MetaRead::Corrupt;
            }
            match std::fs::read_to_string(path) {
                Ok(s) => MetaRead::Ok(s),
                Err(_) => MetaRead::Corrupt,
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => MetaRead::Missing,
        Err(_) => MetaRead::Corrupt,
    }
}

impl Store {
    /// Lädt `<dir>` und die Metadaten. Kaputte/übergroße JSON-Metadaten werden als
    /// `*.json.corrupt` gesichert. Dateien ohne Metadaten-Eintrag werden aus ihrem Kopf
    /// gelesen und dabei automatisch aktiviert. Unlesbare/übergroße Dateien bleiben sichtbar,
    /// werden aber nie injiziert und ihre Original-Metadaten bleiben erhalten.
    pub fn load(data_dir: &Path, kind: Kind) -> Store {
        let dir = data_dir.join(kind.dir_name());
        let meta_path = data_dir.join(kind.meta_file());
        let mut locked = false;
        let mut meta = MetaFile::default();
        match read_meta_file(&meta_path, META_MAX_BYTES) {
            MetaRead::Missing => {}
            MetaRead::Ok(raw) => match serde_json::from_str::<MetaFile>(&raw) {
                Ok(m) => meta = m,
                Err(_) => locked = !crate::backup_corrupt(&meta_path),
            },
            MetaRead::Corrupt => locked = !crate::backup_corrupt(&meta_path),
        }
        let mut files: Vec<(String, PathBuf)> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if !p.is_file() {
                    continue;
                }
                let ext_ok = p
                    .extension()
                    .and_then(|x| x.to_str())
                    .map(|x| x.eq_ignore_ascii_case(kind.ext()))
                    .unwrap_or(false);
                if !ext_ok {
                    continue;
                }
                if let Some(stem) = p.file_stem().and_then(|x| x.to_str()) {
                    files.push((stem.to_string(), p));
                }
            }
        }
        files.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
        // Reihenfolge: Einträge aus userscripts.json/usercss.json zuerst (BTreeMap = alphabetisch
        // nach ID, stabil über Neustarts), neue Dateien alphabetisch hinten anhängen.
        let mut ordered: Vec<(String, PathBuf)> = Vec::new();
        for key in meta.items.keys() {
            if let Some(pos) = files.iter().position(|(s, _)| s.eq_ignore_ascii_case(key)) {
                ordered.push(files.remove(pos));
            }
        }
        ordered.extend(files);

        let mut items = Vec::new();
        let mut preserved_meta: BTreeMap<String, MetaEntry> = BTreeMap::new();
        for (id, path) in ordered {
            let stored = meta
                .items
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&id))
                .map(|(_, v)| v.clone());
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if size as usize > MAX_BYTES {
                if let Some(m) = &stored {
                    preserved_meta.insert(id.clone(), m.clone());
                }
                items.push(Item {
                    id: id.clone(),
                    name: stored
                        .as_ref()
                        .map(|m| m.name.clone())
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or_else(|| id.clone()),
                    enabled: false,
                    matches: vec![],
                    run_at: RunAt::End,
                    code: String::new(),
                    too_large: true,
                    error: String::new(),
                });
                continue;
            }
            let code = match std::fs::read_to_string(&path) {
                Ok(c) => c,
                Err(e) => {
                    if let Some(m) = &stored {
                        preserved_meta.insert(id.clone(), m.clone());
                    }
                    let reason = if e.kind() == std::io::ErrorKind::InvalidData {
                        "Nicht lesbar (UTF-8 erwartet)".to_string()
                    } else {
                        format!("Nicht lesbar: {e}")
                    };
                    items.push(Item {
                        id: id.clone(),
                        name: stored
                            .as_ref()
                            .map(|m| m.name.clone())
                            .filter(|n| !n.trim().is_empty())
                            .unwrap_or_else(|| id.clone()),
                        enabled: false,
                        matches: vec![],
                        run_at: RunAt::End,
                        code: String::new(),
                        too_large: false,
                        error: reason,
                    });
                    continue;
                }
            };
            let parsed = parse_item(kind, &code, &id);
            let (enabled, name, matches, run_at) = match stored {
                Some(m) => (
                    m.enabled,
                    if m.name.trim().is_empty() { parsed.name.clone() } else { m.name.clone() },
                    m.matches.clone(),
                    m.run_at.as_deref().map(RunAt::parse).unwrap_or(parsed.run_at),
                ),
                None => (true, parsed.name.clone(), parsed.matches.clone(), parsed.run_at),
            };
            items.push(Item {
                id,
                name,
                enabled,
                matches,
                run_at,
                code,
                too_large: false,
                error: String::new(),
            });
        }
        Store { kind, dir, meta_path, items, locked, preserved_meta }
    }

    fn write_meta(&self, items: &[Item]) -> Result<(), String> {
        if self.locked {
            return Err(LOCKED_MSG.into());
        }
        let mut mf = MetaFile::default();
        for it in items {
            if it.is_blocked() {
                // Original-Metadaten erhalten; nicht mit leeren Werten überschreiben.
                if let Some(orig) = self.preserved_meta.get(&it.id) {
                    mf.items.insert(it.id.clone(), orig.clone());
                }
                continue;
            }
            mf.items.insert(
                it.id.clone(),
                MetaEntry {
                    enabled: it.enabled,
                    name: it.name.clone(),
                    matches: it.matches.clone(),
                    run_at: if self.kind == Kind::UserScript {
                        Some(it.run_at.as_str().to_string())
                    } else {
                        None
                    },
                },
            );
        }
        let json = serde_json::to_string_pretty(&mf).map_err(|e| e.to_string())?;
        if let Some(parent) = self.meta_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        write_atomic_full(&self.meta_path, json.as_bytes()).map_err(|e| e.to_string())
    }

    #[allow(dead_code)] // öffentliche Store-API; Mutationen schreiben über write_meta
    pub fn save(&self) -> Result<(), String> {
        self.write_meta(&self.items)
    }

    fn find_idx(&self, id: &str) -> Option<usize> {
        self.items
            .iter()
            .position(|x| x.id == id)
            .or_else(|| self.items.iter().position(|x| x.id.eq_ignore_ascii_case(id)))
    }

    fn unique_id(&self, base: &str) -> String {
        let taken = |cand: &str| self.items.iter().any(|i| i.id.eq_ignore_ascii_case(cand));
        if !taken(base) {
            return base.to_string();
        }
        let mut n = 2;
        loop {
            let cand = format!("{base}-{n}");
            if !taken(&cand) {
                return cand;
            }
            n += 1;
        }
    }

    /// Legt an oder überschreibt ein vorhandenes Item (`id = Some(existing)`).
    /// `enabled` bleibt beim Bearbeiten erhalten. Erst nach erfolgreichem Schreiben von
    /// Datei und Metadaten ändert sich der In-Memory-Zustand.
    pub fn upsert(&mut self, id: Option<&str>, code: &str) -> Result<Item, String> {
        if self.locked {
            return Err(LOCKED_MSG.into());
        }
        if code.len() > MAX_BYTES {
            return Err(TOO_LARGE_MSG.into());
        }
        let existing_idx = id.and_then(|i| self.find_idx(i));
        if let Some(i) = existing_idx {
            if let Some(why) = self.items[i].blocked_reason() {
                return Err(format!("Ändern verweigert: {why}"));
            }
        }
        let fallback = match self.kind {
            Kind::UserScript => "userscript",
            Kind::UserCss => "usercss",
        };
        let target_id = match existing_idx {
            Some(i) => self.items[i].id.clone(),
            None => {
                let base = match (self.kind, id) {
                    (Kind::UserScript, None) => slug_id(&parse_userscript_meta(code).name, fallback),
                    (_, Some(raw)) if !raw.trim().is_empty() => slug_id(raw, fallback),
                    _ => fallback.to_string(),
                };
                self.unique_id(&base)
            }
        };
        let parsed = parse_item(self.kind, code, &target_id);
        let enabled = existing_idx.map(|i| self.items[i].enabled).unwrap_or(true);
        let name = if self.kind == Kind::UserScript && !parsed.name.is_empty() {
            parsed.name
        } else {
            target_id.clone()
        };
        let item = Item {
            id: target_id.clone(),
            name,
            enabled,
            matches: parsed.matches,
            run_at: parsed.run_at,
            code: code.to_string(),
            too_large: false,
            error: String::new(),
        };
        let mut next = self.items.clone();
        match existing_idx {
            Some(i) => next[i] = item.clone(),
            None => next.push(item.clone()),
        }
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let path = self.dir.join(format!("{}.{}", target_id, self.kind.ext()));
        let old_bytes = std::fs::read(&path).ok();
        let old_existed = path.exists();
        if let Err(e) = write_atomic_full(&path, code.as_bytes()) {
            return Err(e.to_string());
        }
        if let Err(e) = self.write_meta(&next) {
            // Rollback: Datei zurücksichern/löschen, In-Memory bleibt unverändert.
            match old_bytes {
                Some(b) => {
                    let _ = write_atomic_full(&path, &b);
                }
                None if !old_existed => {
                    let _ = std::fs::remove_file(&path);
                }
                _ => {}
            }
            return Err(e);
        }
        self.items = next;
        Ok(item)
    }

    pub fn toggle(&mut self, id: &str) -> Result<Option<bool>, String> {
        if self.locked {
            return Err(LOCKED_MSG.into());
        }
        let Some(i) = self.find_idx(id) else { return Ok(None) };
        if let Some(why) = self.items[i].blocked_reason() {
            return Err(format!("Umschalten verweigert: {why}"));
        }
        let mut next = self.items.clone();
        next[i].enabled = !next[i].enabled;
        let on = next[i].enabled;
        self.write_meta(&next)?;
        self.items = next;
        Ok(Some(on))
    }

    pub fn remove(&mut self, id: &str) -> Result<bool, String> {
        if self.locked {
            return Err(LOCKED_MSG.into());
        }
        let Some(i) = self.find_idx(id) else { return Ok(false) };
        let item = self.items[i].clone();
        let path = self.dir.join(format!("{}.{}", item.id, self.kind.ext()));
        let mut next = self.items.clone();
        next.remove(i);
        // Metadaten zuerst: schlägt das fehl, bleibt die Datei unangetastet.
        if let Err(e) = self.write_meta(&next) {
            return Err(e);
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                // Metadaten zurückrollen, damit kein Eintrag ohne Datei verschwindet.
                let _ = self.write_meta(&self.items);
                return Err(format!("Datei konnte nicht gelöscht werden: {e}"));
            }
        }
        self.items = next;
        self.preserved_meta.remove(&item.id);
        Ok(true)
    }

    /// Importiert eine lokale Datei über ihren Pfad (wie Lesezeichen-Import, kein Remote-Download).
    /// Ziel-ID = Dateiname ohne Endung, bei Kollision (case-insensitiv) mit Suffix `-2`, `-3`, …
    pub fn import(&mut self, path: &Path) -> Result<Item, String> {
        if self.locked {
            return Err(LOCKED_MSG.into());
        }
        let meta = std::fs::metadata(path).map_err(|_| "Datei nicht gefunden".to_string())?;
        if !meta.is_file() {
            return Err("Datei nicht gefunden".into());
        }
        if meta.len() as usize > MAX_BYTES {
            return Err(TOO_LARGE_MSG.into());
        }
        let code =
            std::fs::read_to_string(path).map_err(|_| "Datei nicht lesbar (UTF-8 erwartet)".to_string())?;
        if code.len() > MAX_BYTES {
            return Err(TOO_LARGE_MSG.into());
        }
        let fallback = match self.kind {
            Kind::UserScript => "userscript",
            Kind::UserCss => "usercss",
        };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let target = self.unique_id(&slug_id(stem, fallback));
        self.upsert(Some(&target), &code)
    }

    pub fn payload(&self) -> serde_json::Value {
        let items: Vec<serde_json::Value> = self
            .items
            .iter()
            .map(|it| {
                serde_json::json!({
                    "id": it.id,
                    "name": it.name,
                    "enabled": it.enabled,
                    "matches": it.matches,
                    "runAt": it.run_at.as_str(),
                    "code": it.code,
                    "tooLarge": it.too_large,
                    "error": it.error,
                    "blocked": it.is_blocked(),
                })
            })
            .collect();
        serde_json::json!({
            "items": items,
            "locked": self.locked,
            "maxBytes": MAX_BYTES,
            "dir": self.dir.display().to_string(),
            "metaPath": self.meta_path.display().to_string(),
        })
    }
}

/// App-Theme: `theme.css` + `theme.json` (enabled, accent). Leerer Akzent = Windows-Akzent.
#[derive(Clone, Debug)]
pub struct ThemeState {
    pub css_path: PathBuf,
    pub meta_path: PathBuf,
    pub enabled: bool,
    pub accent: String, // "#rrggbb" oder leer
    pub css: String,
    pub too_large: bool,
    pub locked: bool,
}

#[derive(Serialize, Deserialize)]
struct ThemeMeta {
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    accent: String,
}

impl Default for ThemeMeta {
    fn default() -> Self {
        ThemeMeta { enabled: true, accent: String::new() }
    }
}

impl ThemeState {
    pub fn load(data_dir: &Path) -> ThemeState {
        let css_path = data_dir.join("theme.css");
        let meta_path = data_dir.join("theme.json");
        let mut locked = false;
        let mut meta = ThemeMeta::default();
        match read_meta_file(&meta_path, META_MAX_BYTES) {
            MetaRead::Missing => {}
            MetaRead::Ok(raw) => match serde_json::from_str::<ThemeMeta>(&raw) {
                Ok(m) => meta = m,
                Err(_) => locked = !crate::backup_corrupt(&meta_path),
            },
            MetaRead::Corrupt => locked = !crate::backup_corrupt(&meta_path),
        }
        let accent = normalize_accent(&meta.accent).unwrap_or_default();
        let mut css = String::new();
        let mut too_large = false;
        match std::fs::metadata(&css_path) {
            Ok(m) if m.is_file() => {
                if m.len() as usize > MAX_BYTES {
                    too_large = true;
                } else {
                    css = std::fs::read_to_string(&css_path).unwrap_or_default();
                }
            }
            _ => {}
        }
        ThemeState {
            css_path,
            meta_path,
            enabled: meta.enabled,
            accent,
            css,
            too_large,
            locked,
        }
    }

    pub fn save_meta(&self) -> Result<(), String> {
        if self.locked {
            return Err(LOCKED_MSG.into());
        }
        let meta = ThemeMeta { enabled: self.enabled, accent: self.accent.clone() };
        let json = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
        if let Some(parent) = self.meta_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        write_atomic_full(&self.meta_path, json.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn save_css(&mut self, css: &str) -> Result<(), String> {
        if self.locked {
            return Err(LOCKED_MSG.into());
        }
        if self.too_large {
            return Err(format!("Theme-CSS ist zu groß (max. {} KiB) – Datei zuerst verkleinern", MAX_BYTES / 1024));
        }
        if css.len() > MAX_BYTES {
            return Err(format!("Theme-CSS zu groß (max. {} KiB)", MAX_BYTES / 1024));
        }
        if let Some(parent) = self.css_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        write_atomic_full(&self.css_path, css.as_bytes()).map_err(|e| e.to_string())?;
        self.css = css.to_string();
        self.too_large = false;
        Ok(())
    }

    pub fn reload_css(&mut self) -> Result<(), String> {
        match std::fs::metadata(&self.css_path) {
            Ok(m) if m.is_file() => {
                if m.len() as usize > MAX_BYTES {
                    return Err(format!("Theme-CSS zu groß (max. {} KiB)", MAX_BYTES / 1024));
                }
                self.css = std::fs::read_to_string(&self.css_path).map_err(|e| e.to_string())?;
                self.too_large = false;
            }
            _ => {
                self.css.clear();
                self.too_large = false;
            }
        }
        Ok(())
    }

    pub fn effective_css(&self) -> &str {
        if self.enabled && !self.too_large {
            &self.css
        } else {
            ""
        }
    }

    pub fn effective_accent(&self) -> Option<&str> {
        if self.enabled && !self.accent.is_empty() {
            Some(&self.accent)
        } else {
            None
        }
    }

    pub fn payload(&self) -> serde_json::Value {
        serde_json::json!({
            "css": &self.css,
            "enabled": self.enabled,
            "accent": &self.accent,
            "tooLarge": self.too_large,
            "locked": self.locked,
            "cssPath": self.css_path.display().to_string(),
            "metaPath": self.meta_path.display().to_string(),
            "maxBytes": MAX_BYTES,
        })
    }
}

/// Akzentfarbe normalisieren: `#rgb`/`#rrggbb` (auch ohne #) -> `#rrggbb`; sonst None.
pub fn normalize_accent(input: &str) -> Option<String> {
    let s = input.trim().trim_start_matches('#');
    if !(s.len() == 3 || s.len() == 6) || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let hex: String = if s.len() == 3 {
        s.chars().flat_map(|c| [c, c]).collect()
    } else {
        s.to_string()
    };
    Some(format!("#{}", hex.to_ascii_lowercase()))
}

/// Entfernt `@import` und `url(...)` mit Nicht-`data:`-Zielen aus Theme-CSS (case-insensitiv).
/// Theme-CSS läuft in der privilegierten Chrome-Leiste und darf keine externen Requests auslösen.
pub fn sanitize_theme_css(css: &str) -> String {
    let lower = css.to_ascii_lowercase();
    let mut out = String::with_capacity(css.len());
    let mut i = 0usize;
    while i < css.len() {
        let rest = &lower[i..];
        if rest.starts_with("@import") {
            let after = rest.as_bytes().get("@import".len()).copied();
            let boundary = after.map(|b| !(b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).unwrap_or(true);
            if boundary {
                let end = css[i..]
                    .find(';')
                    .map(|p| i + p + 1)
                    .or_else(|| css[i..].find('\n').map(|p| i + p))
                    .unwrap_or(css.len());
                i = end;
                continue;
            }
        }
        if rest.starts_with("url(") {
            let content_start = i + 4;
            if let Some(rel_close) = css[content_start..].find(')') {
                let close = content_start + rel_close;
                let inner = css[content_start..close].trim();
                let unquoted = inner.trim_matches(|c| c == '"' || c == '\'').trim();
                if unquoted.to_ascii_lowercase().starts_with("data:") {
                    out.push_str(&css[i..=close]);
                }
                i = close + 1;
                continue;
            }
            let end = css[content_start..]
                .find([';', '\n'])
                .map(|p| content_start + p)
                .unwrap_or(css.len());
            i = end;
            continue;
        }
        let Some(ch) = css[i..].chars().next() else { break };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Fügt `<style id="…">` vor `</head>` ein (nach den eigenen Styles der Seite).
/// Leeres CSS lässt das HTML unverändert; `</` wird zu `<\/` escaped, damit das CSS den
/// Style-Block nicht vorzeitig schließen kann.
pub fn inject_style(html: &str, id: &str, css: &str) -> String {
    if css.is_empty() {
        return html.to_string();
    }
    let safe = css.replace("</", "<\\/");
    let tag = format!("<style id=\"{id}\">{safe}</style>\n");
    match html.find("</head>") {
        Some(pos) => {
            let mut out = String::with_capacity(html.len() + tag.len());
            out.push_str(&html[..pos]);
            out.push_str(&tag);
            out.push_str(&html[pos..]);
            out
        }
        None => format!("{html}\n{tag}"),
    }
}

/// JS-Äquivalent zu `match_pattern` (document-start-Init-Scripts kennen die Ziel-URL beim
/// Registrieren nicht – Tabs navigieren weiter, deshalb Match im Seitenkontext vor Ausführung).
const JS_MATCH_FN: &str = r##"(pattern, url) => {
  pattern = String(pattern || '').trim();
  if (!pattern || !url) return false;
  const ui = url.indexOf('://');
  if (ui <= 0) return false;
  const us = url.slice(0, ui).toLowerCase();
  if (pattern === '<all_urls>') return us === 'http' || us === 'https' || us === 'file';
  const pi = pattern.indexOf('://');
  if (pi <= 0) return false;
  const ps = pattern.slice(0, pi).toLowerCase();
  if (ps === '*') { if (us !== 'http' && us !== 'https') return false; }
  else if (ps !== us) return false;
  const rest = pattern.slice(pi + 3);
  const sl = rest.indexOf('/');
  let ph = (sl < 0 ? rest : rest.slice(0, sl)).toLowerCase();
  const pp = sl < 0 ? '/*' : rest.slice(sl);
  if (ph.charAt(0) === '[') {
    const hb = ph.indexOf(']');
    if (hb >= 0) ph = ph.slice(0, hb + 1);
  } else {
    const hc = ph.lastIndexOf(':');
    if (hc >= 0 && /^\d+$/.test(ph.slice(hc + 1))) ph = ph.slice(0, hc);
  }
  let ur = url.slice(ui + 3);
  const hash = ur.indexOf('#');
  if (hash >= 0) ur = ur.slice(0, hash);
  const m2 = ur.search(/[\/?]/);
  let auth = m2 < 0 ? ur : ur.slice(0, m2);
  auth = auth.slice(auth.lastIndexOf('@') + 1);
  if (auth.charAt(0) === '[') {
    const b = auth.indexOf(']');
    if (b >= 0) auth = auth.slice(0, b + 1);
  } else {
    const hc = auth.lastIndexOf(':');
    if (hc >= 0 && /^\d+$/.test(auth.slice(hc + 1))) auth = auth.slice(0, hc);
  }
  auth = auth.toLowerCase();
  let path = m2 < 0 ? '/' : ur.slice(m2);
  if (!path) path = '/';
  else if (path.charAt(0) === '?') path = '/' + path;
  const hostOk = ph === '*' ? true
    : ph.indexOf('*.') === 0 ? (auth === ph.slice(2) || (auth.length > ph.length - 1 && auth.slice(-(ph.length - 1)) === ph.slice(1)))
    : auth === ph;
  if (!hostOk) return false;
  const p = Array.from(pp), t = Array.from(path);
  let i = 0, j = 0, star = -1, mark = 0;
  while (j < t.length) {
    if (i < p.length && p[i] === t[j]) { i++; j++; }
    else if (i < p.length && p[i] === '*') { star = i; mark = j; i++; }
    else if (star >= 0) { i = star + 1; mark++; j = mark; }
    else return false;
  }
  while (i < p.length && p[i] === '*') i++;
  return i === p.length;
}"##;

/// Init-Script für ein Userscript mit `@run-at document-start`: prüft zuerst, ob die Seite
/// eine echte Web-/Datei-Seite ist (nicht Start-/Passwortseite) und ob der URL-Match passt,
/// und führt dann den Code im eigenen Block aus. Jedes Userscript ist ein eigenes Init-Script,
/// damit ein Syntaxfehler nur es selbst trifft.
pub fn doc_start_js(script: &Item) -> String {
    let matches = serde_json::to_string(&script.matches).unwrap_or_else(|_| "[]".into());
    let name = serde_json::to_string(&script.name).unwrap_or_else(|_| "\"\"".into());
    format!(
        "(function(){{try{{\nif(window.top!==window)return;\nif(!/^(https?|file):\\/\\//i.test(String(location.href)))return;\nif(!(function(pats,href){{\nconst f={matcher};\nreturn pats.some(function(p){{return f(p,href);}});\n}})({matches},String(location.href)))return;\n{{\n{code}\n}}\n}}catch(e){{console.error('[Glassea Userscript] '+{name},e);}}}})();",
        matcher = JS_MATCH_FN,
        code = script.code,
    )
}

/// evaluate_script-Code für ein Userscript mit `@run-at document-end`.
pub fn doc_end_js(script: &Item) -> String {
    let name = serde_json::to_string(&script.name).unwrap_or_else(|_| "\"\"".into());
    format!(
        "(function(){{try{{\n{code}\n}}catch(e){{console.error('[Glassea Userscript] '+{name},e);}}}})();",
        code = script.code,
    )
}

pub fn doc_start_scripts_for(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .filter(|s| s.enabled && !s.is_blocked() && s.run_at == RunAt::Start && !s.matches.is_empty())
        .map(doc_start_js)
        .collect()
}

pub fn doc_end_scripts_for(items: &[Item], url: &str) -> Vec<String> {
    items
        .iter()
        .filter(|s| s.enabled && !s.is_blocked() && s.run_at == RunAt::End && matches_url(&s.matches, url))
        .map(doc_end_js)
        .collect()
}

pub fn usercss_for_url_from(items: &[Item], url: &str) -> String {
    items
        .iter()
        .filter(|s| s.enabled && !s.is_blocked() && matches_url(&s.matches, url))
        .map(|s| s.code.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

// --- Dynamische document-start-Init-Scripts ------------------------------
// WebViews werden beim Tab-Aufbau erzeugt; die Init-Script-IDs merken wir uns pro Tab, damit
// Toggle/Löschen/Bearbeiten die alten Scripts per RemoveScriptToExecuteOnDocumentCreated
// entfernen und die neuen registrieren kann (wirkt ab dem nächsten Dokument/Reload).

static TAB_INIT_IDS: OnceLock<Mutex<HashMap<u64, Vec<String>>>> = OnceLock::new();

fn tab_init_ids() -> &'static Mutex<HashMap<u64, Vec<String>>> {
    TAB_INIT_IDS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Registriert ein Init-Script per WebView2-COM und gibt die Script-ID zurück.
pub fn add_init_script(webview: &wry::WebView, js: &str) -> Option<String> {
    use webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler;
    use wry::WebViewExtWindows;
    let core = webview.webview().clone();
    let got: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let got_cb = got.clone();
    let js = windows_core::HSTRING::from(js);
    let res = AddScriptToExecuteOnDocumentCreatedCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| {
            unsafe { core.AddScriptToExecuteOnDocumentCreated(&js, &handler) }.map_err(Into::into)
        }),
        Box::new(move |e, id| {
            if e.is_ok() {
                *got_cb.lock().unwrap_or_else(|p| p.into_inner()) = Some(id);
            }
            e
        }),
    );
    res.ok().and_then(|_| got.lock().unwrap_or_else(|p| p.into_inner()).clone())
}

/// Entfernt ein Init-Script per WebView2-COM (wirkt für zukünftige Dokumente).
pub fn remove_init_script(webview: &wry::WebView, id: &str) {
    use wry::WebViewExtWindows;
    let id = windows_core::HSTRING::from(id);
    unsafe {
        let _ = webview.webview().RemoveScriptToExecuteOnDocumentCreated(&id);
    }
}

/// Entfernt bisherige Userscript-Init-Scripts eines Tabs und registriert die aktuellen
/// `document-start`-Userscripts neu. Gilt für zukünftige Dokumente (Reload/Navigation).
pub fn register_doc_start_for_tab(tab_id: u64, webview: &wry::WebView) {
    let old = tab_init_ids()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&tab_id)
        .unwrap_or_default();
    for id in old {
        remove_init_script(webview, &id);
    }
    let scripts = doc_start_scripts();
    let mut new_ids = Vec::new();
    for js in scripts {
        if let Some(id) = add_init_script(webview, &js) {
            new_ids.push(id);
        }
    }
    tab_init_ids()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(tab_id, new_ids);
}

// --- Laufzeit-Zustand (wie permissions::/blocking::Init, globale Stores für die Shell) ---

struct Runtime {
    userscripts: Store,
    usercss: Store,
    theme: ThemeState,
}

static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();

/// Lädt Userscripts, User-CSS und App-Theme einmal beim Start.
pub fn init(data_dir: &Path) {
    let rt = Runtime {
        userscripts: Store::load(data_dir, Kind::UserScript),
        usercss: Store::load(data_dir, Kind::UserCss),
        theme: ThemeState::load(data_dir),
    };
    let _ = RUNTIME.set(Mutex::new(rt));
}

fn rt() -> Option<MutexGuard<'static, Runtime>> {
    RUNTIME.get().map(|m| m.lock().unwrap_or_else(|p| p.into_inner()))
}

/// Aktiver Akzent-Override (nur wenn Theme aktiv und Akzent gesetzt); None = Windows-Akzent.
pub fn accent_override() -> Option<String> {
    rt().and_then(|r| r.theme.effective_accent().map(str::to_string))
}

/// Custom-Theme-CSS (bereinigt, leer wenn deaktiviert/zu groß/keine Datei).
pub fn theme_css() -> String {
    rt()
        .map(|r| sanitize_theme_css(r.theme.effective_css()))
        .unwrap_or_default()
}

/// Init-Scripts für alle aktiven Userscripts mit `@run-at document-start`.
pub fn doc_start_scripts() -> Vec<String> {
    rt().map(|r| doc_start_scripts_for(&r.userscripts.items)).unwrap_or_default()
}

/// evaluate_script-Strings für aktive Userscripts mit `@run-at document-end`, die `url` matchen.
pub fn doc_end_scripts(url: &str) -> Vec<String> {
    rt().map(|r| doc_end_scripts_for(&r.userscripts.items, url)).unwrap_or_default()
}

/// Kombiniertes User-CSS aller aktiven, passenden Dateien für `url`.
pub fn usercss_for_url(url: &str) -> String {
    rt().map(|r| usercss_for_url_from(&r.usercss.items, url)).unwrap_or_default()
}

pub fn userscripts_payload() -> serde_json::Value {
    rt()
        .map(|r| r.userscripts.payload())
        .unwrap_or_else(|| serde_json::json!({ "items": [], "locked": false, "maxBytes": MAX_BYTES }))
}

pub fn usercss_payload() -> serde_json::Value {
    rt()
        .map(|r| r.usercss.payload())
        .unwrap_or_else(|| serde_json::json!({ "items": [], "locked": false, "maxBytes": MAX_BYTES }))
}

pub fn theme_payload() -> serde_json::Value {
    rt()
        .map(|r| r.theme.payload())
        .unwrap_or_else(|| serde_json::json!({ "css": "", "enabled": true, "accent": "", "maxBytes": MAX_BYTES }))
}

pub fn userscript_upsert(id: Option<&str>, code: &str) -> Result<Item, String> {
    rt().ok_or_else(|| "Userscripts nicht geladen".to_string())?.userscripts.upsert(id, code)
}

pub fn userscript_toggle(id: &str) -> Result<Option<bool>, String> {
    rt().ok_or_else(|| "Userscripts nicht geladen".to_string())?.userscripts.toggle(id)
}

pub fn userscript_delete(id: &str) -> Result<bool, String> {
    rt().ok_or_else(|| "Userscripts nicht geladen".to_string())?.userscripts.remove(id)
}

pub fn userscript_import(path: &Path) -> Result<Item, String> {
    rt().ok_or_else(|| "Userscripts nicht geladen".to_string())?.userscripts.import(path)
}

pub fn usercss_upsert(id: Option<&str>, code: &str) -> Result<Item, String> {
    rt().ok_or_else(|| "User-CSS nicht geladen".to_string())?.usercss.upsert(id, code)
}

pub fn usercss_toggle(id: &str) -> Result<Option<bool>, String> {
    rt().ok_or_else(|| "User-CSS nicht geladen".to_string())?.usercss.toggle(id)
}

pub fn usercss_delete(id: &str) -> Result<bool, String> {
    rt().ok_or_else(|| "User-CSS nicht geladen".to_string())?.usercss.remove(id)
}

pub fn usercss_import(path: &Path) -> Result<Item, String> {
    rt().ok_or_else(|| "User-CSS nicht geladen".to_string())?.usercss.import(path)
}

pub fn theme_save_css(css: &str) -> Result<(), String> {
    rt().ok_or_else(|| "Theme nicht geladen".to_string())?.theme.save_css(css)
}

pub fn theme_reload() -> Result<(), String> {
    rt().ok_or_else(|| "Theme nicht geladen".to_string())?.theme.reload_css()
}

pub fn theme_toggle() -> Result<bool, String> {
    let mut r = rt().ok_or_else(|| "Theme nicht geladen".to_string())?;
    if r.theme.too_large {
        return Err(format!("Theme-CSS ist zu groß (max. {} KiB) – Datei zuerst verkleinern", MAX_BYTES / 1024));
    }
    let mut next = r.theme.clone();
    next.enabled = !next.enabled;
    next.save_meta()?;
    let on = next.enabled;
    r.theme = next;
    Ok(on)
}

/// Setzt den Akzent-Override (leer = Windows-Akzent). Rückgabe: gespeicherter Wert (`""` = Windows).
pub fn theme_set_accent(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    let normalized = if trimmed.is_empty() {
        String::new()
    } else {
        normalize_accent(trimmed)
            .ok_or_else(|| "Ungültige Akzentfarbe (erwartet #rrggbb oder #rgb)".to_string())?
    };
    let mut r = rt().ok_or_else(|| "Theme nicht geladen".to_string())?;
    if r.theme.too_large {
        return Err(format!("Theme-CSS ist zu groß (max. {} KiB) – Datei zuerst verkleinern", MAX_BYTES / 1024));
    }
    let mut next = r.theme.clone();
    next.accent = normalized.clone();
    next.save_meta()?;
    r.theme = next;
    Ok(normalized)
}

/// Gemeinsame Testfälle für den Rust- und JS-`@match`-Matcher (Datei wird von beiden gelesen).
#[cfg(test)]
const MATCH_CASES_JSON: &str = include_str!("../scripts/userscripts-match-cases.json");

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glassea-userscripts-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const SCRIPT: &str = "// ==UserScript==\n// @name Example Helper\n// @match https://example.com/*\n// @match https://*.example.org/docs/*\n// @run-at document-start\n// ==/UserScript==\nconsole.log('hi');\n";

    fn match_cases() -> Vec<(String, String, bool)> {
        let v: Vec<serde_json::Value> = serde_json::from_str(MATCH_CASES_JSON).unwrap();
        v.into_iter()
            .map(|row| {
                let a = row.as_array().unwrap();
                (
                    a[0].as_str().unwrap().to_string(),
                    a[1].as_str().unwrap().to_string(),
                    a[2].as_bool().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn parse_userscript_meta_reads_header_only_and_defaults() {
        let m = parse_userscript_meta(SCRIPT);
        assert_eq!(m.name, "Example Helper");
        assert_eq!(m.matches, vec!["https://example.com/*", "https://*.example.org/docs/*"]);
        assert_eq!(m.run_at, RunAt::Start);
        // Fehlt @match -> matches bleibt leer (wird nie injiziert).
        let no_match =
            parse_userscript_meta("// ==UserScript==\n// @name X\n// ==/UserScript==\n// @match https://late.example/*\n");
        assert!(no_match.matches.is_empty(), "@match außerhalb des Kopfes gilt nicht");
        assert_eq!(no_match.run_at, RunAt::End, "Default ist document-end");
        // Nur document-start/document-end werden unterstützt.
        let idle = parse_userscript_meta(
            "// ==UserScript==\n// @name X\n// @match https://x.example/*\n// @run-at document-idle\n// ==/UserScript==\n",
        );
        assert_eq!(idle.run_at, RunAt::End);
        // Ohne Header keine Metadaten.
        let none = parse_userscript_meta("console.log('x');");
        assert_eq!(none, UserScriptMeta::default());
        // Ohne schließendes ==/UserScript== -> keine Metadaten.
        let unclosed = parse_userscript_meta(
            "// ==UserScript==\n// @name Unclosed\n// @match https://unclosed.example/*\n",
        );
        assert_eq!(unclosed, UserScriptMeta::default());
        // Unterbrochener Kopf (nicht-//-Zeile vor dem Ende) -> keine Metadaten.
        let broken = parse_userscript_meta(
            "// ==UserScript==\n// @name Broken\nconsole.log(1);\n// @match https://broken.example/*\n// ==/UserScript==\n",
        );
        assert_eq!(broken, UserScriptMeta::default());
        // CRLF und BOM.
        let crlf = "\u{feff}// ==UserScript==\r\n// @name CRLF\r\n// @match https://crlf.example/*\r\n// @run-at document-end\r\n// ==/UserScript==\r\n";
        let m = parse_userscript_meta(crlf);
        assert_eq!(m.name, "CRLF");
        assert_eq!(m.matches, vec!["https://crlf.example/*"]);
        assert_eq!(m.run_at, RunAt::End);
    }

    #[test]
    fn match_pattern_semantics_shared_cases() {
        for (pat, url, want) in match_cases() {
            assert_eq!(match_pattern(&pat, &url), want, "pattern={pat:?} url={url:?}");
        }
        assert!(glob_match("*", "/a/b"));
        assert!(glob_match("/a/*/c", "/a/b/c"));
        assert!(!glob_match("/a/*/c", "/a/b/d"));
    }

    #[test]
    fn js_match_parity_via_node() {
        // Paritätstest Rust <-> JS über die gemeinsame Fall-Tabelle.
        // Node ist optional (nur Dev-Umgebung) – fehlt es, bleibt der Rust-Test oben gültig.
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts").join("test-userscripts-match.mjs");
        match std::process::Command::new("node").arg(&script).output() {
            Ok(out) => {
                assert!(
                    out.status.success(),
                    "Node-Paritätstest fehlgeschlagen:\n{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            Err(_) => {}
        }
    }

    #[test]
    fn parse_usercss_matches_forms() {
        let raw = "@match https://a.example/*\n@match https://b.example/x/*\nbody { color: red; }\n";
        assert_eq!(parse_usercss_matches(raw), vec!["https://a.example/*", "https://b.example/x/*"]);
        let comment = "/* @match https://c.example/* */\n/* @match https://d.example/* */\n.x { color: red; }\n";
        assert_eq!(parse_usercss_matches(comment), vec!["https://c.example/*", "https://d.example/*"]);
        let block = "/*\n * @match https://e.example/*\n */\nbody {}\n";
        assert_eq!(parse_usercss_matches(block), vec!["https://e.example/*"]);
        assert!(parse_usercss_matches("body { color: red; }\n@match https://late.example/*\n").is_empty());
        assert!(parse_usercss_matches("").is_empty());
    }

    #[test]
    fn url_matching_requires_match() {
        assert!(!matches_url(&[], "https://example.com/"));
        let pats = vec!["https://example.com/*".to_string()];
        assert!(matches_url(&pats, "https://example.com/a"));
        assert!(!matches_url(&pats, "https://other.com/a"));
    }

    #[test]
    fn page_urls_match_normalizes_fragment_case_and_root() {
        assert!(page_urls_match("https://example.com/a", "https://example.com/a"));
        assert!(page_urls_match("https://example.com/a#x", "https://example.com/a"));
        assert!(page_urls_match("HTTPS://EXAMPLE.com/a", "https://example.com/a"));
        assert!(page_urls_match("https://example.com", "https://example.com/"));
        assert!(!page_urls_match("https://example.com/a", "https://example.com/b"));
        assert!(!page_urls_match("https://example.com/a", ""));
        assert!(!page_urls_match("", "https://example.com/a"));
    }

    #[test]
    fn slug_id_reserved_names_and_case() {
        assert_eq!(slug_id("Example Helper", "x"), "example-helper");
        assert_eq!(slug_id("CON", "x"), "con-file");
        assert_eq!(slug_id("nul", "x"), "nul-file");
        assert_eq!(slug_id("COM1", "x"), "com1-file");
        assert_eq!(slug_id("LPT9", "x"), "lpt9-file");
        assert_eq!(slug_id("console", "x"), "console");
        assert_eq!(slug_id("COM10", "x"), "com10");
        assert_eq!(slug_id("///", "userscript"), "userscript");
        assert_eq!(slug_id("NUL", "userscript"), "nul-file");
    }

    #[test]
    fn userscript_store_roundtrip_toggle_edit_delete_and_corrupt() {
        let dir = tmp("store");
        let mut store = Store::load(&dir, Kind::UserScript);
        assert!(store.items.is_empty());
        assert!(!store.meta_path.exists(), "Laden legt keine Dateien an");

        let it = store.upsert(None, SCRIPT).unwrap();
        assert_eq!(it.id, "example-helper");
        assert_eq!(it.name, "Example Helper");
        assert_eq!(it.matches.len(), 2);
        assert!(it.enabled);
        assert!(dir.join("userscripts").join("example-helper.js").is_file());
        let meta = std::fs::read_to_string(&store.meta_path).unwrap();
        assert!(meta.contains("\"enabled\": true"));
        assert!(meta.contains("\"name\": \"Example Helper\""));
        assert!(meta.contains("https://example.com/*"));

        // Deaktivieren, dann bearbeiten: enabled bleibt aus, matches werden neu gelesen.
        assert_eq!(store.toggle("example-helper").unwrap(), Some(false));
        let edited = SCRIPT.replace("https://example.com/*", "https://changed.example/*");
        let it2 = store.upsert(Some("example-helper"), &edited).unwrap();
        assert_eq!(it2.id, "example-helper");
        assert!(!it2.enabled);
        assert_eq!(it2.matches, vec!["https://changed.example/*", "https://*.example.org/docs/*"]);

        // Neu laden aus Dateien + Metadaten.
        let reloaded = Store::load(&dir, Kind::UserScript);
        assert_eq!(reloaded.items.len(), 1);
        assert_eq!(reloaded.items[0].id, "example-helper");
        assert!(!reloaded.items[0].enabled);
        assert_eq!(reloaded.items[0].matches, it2.matches);

        // Größenlimit: > MAX_BYTES wird abgelehnt.
        let big = "x".repeat(MAX_BYTES + 1);
        assert!(store.upsert(None, &big).is_err());
        assert_eq!(store.items.len(), 1);

        // Ohne @match: speichert, aber keine Injektion.
        let no_match = store
            .upsert(None, "// ==UserScript==\n// @name No Match\n// ==/UserScript==\n1;\n")
            .unwrap();
        assert!(no_match.matches.is_empty());
        assert!(doc_start_scripts_for(std::slice::from_ref(&no_match)).is_empty());
        assert!(doc_end_scripts_for(std::slice::from_ref(&no_match), "https://example.com/").is_empty());

        // Löschen entfernt Datei und Metadaten-Eintrag.
        assert!(store.remove("example-helper").unwrap());
        assert!(!dir.join("userscripts").join("example-helper.js").exists());
        assert!(!store.remove("example-helper").unwrap());
        assert_eq!(store.items.len(), 1);

        // Kaputte Metadaten -> .json.corrupt, Original bleibt erhalten.
        std::fs::write(&store.meta_path, b"{ kaputt").unwrap();
        let corrupt = Store::load(&dir, Kind::UserScript);
        assert!(!store.meta_path.exists());
        assert_eq!(std::fs::read(corrupt.meta_path.with_extension("json.corrupt")).unwrap(), b"{ kaputt");
        assert_eq!(corrupt.items.len(), 1, "Datei wird aus dem Kopf neu erkannt");
        assert_eq!(corrupt.items[0].id, "no-match");
        assert!(corrupt.items[0].enabled, "Dateien ohne Metadaten-Eintrag sind automatisch aktiv");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_and_unreadable_files_are_shown_blocked_and_meta_preserved() {
        let dir = tmp("blocked");
        let us_dir = dir.join("userscripts");
        std::fs::create_dir_all(&us_dir).unwrap();
        // Übergroße Datei + Original-Metadaten.
        let big_code = "// ==UserScript==\n// @name Big Script\n// @match https://big.example/*\n// ==/UserScript==\n"
            .to_string()
            + &"x".repeat(MAX_BYTES);
        std::fs::write(us_dir.join("big.js"), &big_code).unwrap();
        // Unlesbare Datei (kein UTF-8).
        std::fs::write(us_dir.join("bad.js"), [0xff, 0xfe, 0x00, 0x01]).unwrap();
        let orig_meta = serde_json::json!({ "items": {
            "big": { "enabled": true, "name": "Big Script", "matches": ["https://big.example/*"], "run_at": "document-start" },
            "bad": { "enabled": true, "name": "Bad Script", "matches": ["https://bad.example/*"], "run_at": "document-end" },
        }});
        std::fs::write(dir.join("userscripts.json"), orig_meta.to_string()).unwrap();
        let mut store = Store::load(&dir, Kind::UserScript);
        assert_eq!(store.items.len(), 2);
        let big = store.items.iter().find(|i| i.id == "big").unwrap();
        assert!(big.too_large && big.is_blocked());
        assert!(big.code.is_empty());
        let bad = store.items.iter().find(|i| i.id == "bad").unwrap();
        assert!(!bad.too_large && !bad.error.is_empty() && bad.is_blocked());
        assert!(bad.error.contains("UTF-8") || bad.error.contains("Nicht lesbar"));
        // Blockierte Dateien werden nie injiziert.
        assert!(doc_start_scripts_for(&store.items).is_empty());
        assert!(doc_end_scripts_for(&store.items, "https://bad.example/").is_empty());
        // Bearbeiten/Umschalten verweigert (Fehler statt still), auch case-insensitiv.
        assert!(store.upsert(Some("BIG"), "body {}").is_err());
        assert!(store.upsert(Some("bad"), "1;").is_err());
        assert!(store.toggle("big").is_err());
        assert!(store.toggle("bad").is_err());
        // Payload zeigt tooLarge/error/locked.
        let payload = store.payload();
        assert_eq!(payload["locked"], false);
        let pbig = payload["items"].as_array().unwrap().iter().find(|x| x["id"] == "big").unwrap();
        assert_eq!(pbig["tooLarge"], true);
        assert_eq!(pbig["blocked"], true);
        let pbad = payload["items"].as_array().unwrap().iter().find(|x| x["id"] == "bad").unwrap();
        assert_eq!(pbad["blocked"], true);
        assert!(!pbad["error"].as_str().unwrap().is_empty());
        // Ein normales Item speichern -> Original-MetaEntries der blockierten Dateien bleiben erhalten.
        store
            .upsert(None, "// ==UserScript==\n// @name Normal\n// @match https://normal.example/*\n// ==/UserScript==\n1;\n")
            .unwrap();
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("userscripts.json")).unwrap()).unwrap();
        assert_eq!(saved["items"]["big"]["name"], "Big Script");
        assert_eq!(saved["items"]["big"]["matches"][0], "https://big.example/*");
        assert_eq!(saved["items"]["big"]["run_at"], "document-start");
        assert_eq!(saved["items"]["bad"]["name"], "Bad Script");
        assert_eq!(saved["items"]["bad"]["matches"][0], "https://bad.example/*");
        assert_eq!(saved["items"]["normal"]["enabled"], true);
        // Ein direktes save() überschreibt die Original-Metadaten ebenfalls nicht.
        std::fs::write(
            dir.join("userscripts.json"),
            serde_json::json!({ "items": {
                "big": { "enabled": true, "name": "Big Script", "matches": ["https://big.example/*"], "run_at": "document-start" },
                "bad": { "enabled": true, "name": "Bad Script", "matches": ["https://bad.example/*"], "run_at": "document-end" },
            }}).to_string(),
        )
        .unwrap();
        let store2 = Store::load(&dir, Kind::UserScript);
        store2.save().unwrap();
        let saved2: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("userscripts.json")).unwrap()).unwrap();
        assert_eq!(saved2["items"]["big"]["name"], "Big Script");
        assert_eq!(saved2["items"]["bad"]["name"], "Bad Script");
        // Übergroße Datei bleibt auf Platte unverändert.
        assert_eq!(std::fs::read_to_string(us_dir.join("big.js")).unwrap(), big_code);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn case_insensitive_ids_and_meta_mapping() {
        let dir = tmp("case");
        let us_dir = dir.join("userscripts");
        std::fs::create_dir_all(&us_dir).unwrap();
        let code = "// ==UserScript==\n// @name Mixed\n// @match https://mixed.example/*\n// ==/UserScript==\n1;\n";
        std::fs::write(us_dir.join("MyScript.js"), code).unwrap();
        // Metadaten-Schlüssel in anderer Schreibweise -> wird zugeordnet.
        let meta = serde_json::json!({ "items": {
            "myscript": { "enabled": false, "name": "Mixed", "matches": ["https://mixed.example/*"], "run_at": "document-end" }
        }});
        std::fs::write(dir.join("userscripts.json"), meta.to_string()).unwrap();
        let mut store = Store::load(&dir, Kind::UserScript);
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].id, "MyScript");
        assert!(!store.items[0].enabled);
        // Neue ID case-insensitiv eindeutig.
        assert_eq!(store.unique_id("myscript"), "myscript-2");
        // Toggle/Remove finden case-insensitiv.
        assert_eq!(store.toggle("myscript").unwrap(), Some(true));
        assert_eq!(store.items[0].enabled, true);
        // Import derselben Datei -> neue ID mit Suffix, kein Überschreiben.
        let src = dir.join("mYscript.js");
        std::fs::write(&src, code).unwrap();
        let imported = store.import(&src).unwrap();
        assert_eq!(imported.id, "myscript-2");
        assert_eq!(store.items.len(), 2);
        assert!(store.remove("MYSCRIPT").unwrap());
        assert_eq!(store.items.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn locked_store_refuses_mutations_without_changes() {
        let dir = tmp("locked");
        let mut store = Store::load(&dir, Kind::UserScript);
        store.upsert(None, SCRIPT).unwrap();
        store.locked = true;
        let meta_before = std::fs::read_to_string(&store.meta_path).unwrap();
        let file_before = std::fs::read_to_string(store.dir.join("example-helper.js")).unwrap();
        assert!(store.upsert(Some("example-helper"), "changed();").is_err());
        assert!(store.upsert(None, "new();").is_err());
        assert!(store.toggle("example-helper").is_err());
        assert!(store.remove("example-helper").is_err());
        assert!(store.import(&store.dir.join("example-helper.js")).is_err());
        assert!(store.save().is_err());
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].code, SCRIPT);
        assert!(store.items[0].enabled);
        assert_eq!(std::fs::read_to_string(&store.meta_path).unwrap(), meta_before);
        assert_eq!(std::fs::read_to_string(store.dir.join("example-helper.js")).unwrap(), file_before);
        assert_eq!(store.payload()["locked"], true);

        let mut th = ThemeState::load(&dir);
        th.locked = true;
        assert!(th.save_css("body {}").is_err());
        assert!(th.save_meta().is_err());

        // backup_corrupt überschreibt vorhandene Sicherungen nicht.
        let path = dir.join("backup.json");
        std::fs::write(&path, b"first").unwrap();
        assert!(crate::backup_corrupt(&path));
        std::fs::write(&path, b"second").unwrap();
        assert!(crate::backup_corrupt(&path));
        assert_eq!(std::fs::read(dir.join("backup.json.corrupt")).unwrap(), b"first");
        assert_eq!(std::fs::read(dir.join("backup.json.corrupt.1")).unwrap(), b"second");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_metadata_is_backed_up_before_reading() {
        let dir = tmp("bigmeta");
        let big = format!("{{\"items\":{{\"x\":\"{}\"}}}}", "a".repeat(META_MAX_BYTES));
        std::fs::write(dir.join("userscripts.json"), &big).unwrap();
        let store = Store::load(&dir, Kind::UserScript);
        assert!(!store.locked);
        assert!(!dir.join("userscripts.json").exists());
        assert_eq!(std::fs::read_to_string(dir.join("userscripts.json.corrupt")).unwrap(), big);
        // Theme-Metadaten ebenso.
        std::fs::write(dir.join("theme.json"), &big).unwrap();
        let th = ThemeState::load(&dir);
        assert!(!th.locked);
        assert!(!dir.join("theme.json").exists());
        assert!(dir.join("theme.json.corrupt").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn userscript_import_and_size_limit() {
        let dir = tmp("import");
        let src = tmp("import-src");
        let file = src.join("Mein Script.js");
        std::fs::write(&file, SCRIPT).unwrap();
        let mut store = Store::load(&dir, Kind::UserScript);
        let a = store.import(&file).unwrap();
        assert_eq!(a.id, "mein-script");
        assert_eq!(a.name, "Example Helper");
        assert!(a.matches.contains(&"https://example.com/*".to_string()));
        // Zweiter Import derselben Datei -> neue ID, kein Überschreiben.
        let b = store.import(&file).unwrap();
        assert_eq!(b.id, "mein-script-2");
        assert_eq!(store.items.len(), 2);
        // Zu groß / nicht vorhanden -> Fehler.
        let big = src.join("big.js");
        std::fs::write(&big, "x".repeat(MAX_BYTES + 1)).unwrap();
        assert!(store.import(&big).is_err());
        assert!(store.import(&src.join("fehlt.js")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&src);
    }

    #[test]
    fn doc_start_and_end_scripts_filter_and_inject() {
        let mk_item = |id: &str, code: &str, enabled: bool| {
            let parsed = parse_userscript_meta(code);
            Item {
                id: id.into(),
                name: if parsed.name.is_empty() { id.into() } else { parsed.name },
                enabled,
                matches: parsed.matches,
                run_at: parsed.run_at,
                code: code.into(),
                too_large: false,
                error: String::new(),
            }
        };
        let start = mk_item("s1", SCRIPT, true);
        let end = mk_item(
            "s2",
            "// ==UserScript==\n// @name End Script\n// @match https://example.com/*\n// @run-at document-end\n// ==/UserScript==\nwindow.__end = 1;\n",
            true,
        );
        let off = mk_item(
            "s3",
            "// ==UserScript==\n// @name Off\n// @match https://example.com/*\n// ==/UserScript==\noff();\n",
            false,
        );
        let items = vec![start, end, off];
        let starts = doc_start_scripts_for(&items);
        assert_eq!(starts.len(), 1);
        assert!(starts[0].contains("window.top!==window"));
        assert!(starts[0].contains("test(String(location.href))"), "Schema-Guard für interne Seiten");
        assert!(starts[0].contains("console.log('hi');"));
        assert!(starts[0].contains("https://example.com/*"));
        assert!(starts[0].contains("Glassea Userscript"));
        let ends = doc_end_scripts_for(&items, "https://example.com/page");
        assert_eq!(ends.len(), 1);
        assert!(ends[0].contains("window.__end = 1;"));
        assert!(ends[0].contains("Glassea Userscript"));
        assert!(doc_end_scripts_for(&items, "https://other.example/").is_empty());
        assert!(doc_end_scripts_for(&items, "about:blank").is_empty());

        // Übergroße/fehlerhafte Items werden nie injiziert.
        let mut big = mk_item("big", SCRIPT, true);
        big.too_large = true;
        assert!(doc_start_scripts_for(std::slice::from_ref(&big)).is_empty());
        assert!(doc_end_scripts_for(std::slice::from_ref(&big), "https://example.com/").is_empty());
        let mut bad = mk_item("bad", SCRIPT, true);
        bad.error = "Nicht lesbar (UTF-8 erwartet)".into();
        assert!(doc_start_scripts_for(std::slice::from_ref(&bad)).is_empty());
        assert!(doc_end_scripts_for(std::slice::from_ref(&bad), "https://example.com/").is_empty());
    }

    #[test]
    fn usercss_store_and_injection_filter() {
        let dir = tmp("usercss");
        let mut store = Store::load(&dir, Kind::UserCss);
        let css_a = "/* @match https://example.com/* */\nbody { background: black; }\n";
        let a = store.upsert(None, css_a).unwrap();
        assert_eq!(a.matches, vec!["https://example.com/*"]);
        assert!(dir.join("usercss").join("usercss.css").is_file());
        let css_b = "@match https://*.example.com/*\n@match https://other.test/*\nbody { color: red; }\n";
        let b = store.upsert(Some("second"), css_b).unwrap();
        assert_eq!(b.id, "second");
        assert_eq!(b.matches.len(), 2);
        let meta = std::fs::read_to_string(&store.meta_path).unwrap();
        assert!(meta.contains("\"matches\""));
        assert!(!meta.contains("run_at"), "usercss.json speichert kein run_at");
        assert_eq!(usercss_for_url_from(&store.items, "https://example.com/x"), format!("{css_a}\n{css_b}"));
        assert_eq!(usercss_for_url_from(&store.items, "https://other.test/"), css_b);
        assert_eq!(usercss_for_url_from(&store.items, "https://nomatch.test/"), "");
        // Deaktiviert -> nicht injiziert.
        store.toggle(&a.id).unwrap();
        assert_eq!(usercss_for_url_from(&store.items, "https://example.com/x"), css_b);
        // Import + Größenlimit.
        let src = tmp("usercss-src");
        let f = src.join("theme.css");
        std::fs::write(&f, css_a).unwrap();
        let c = store.import(&f).unwrap();
        assert_eq!(c.id, "theme");
        assert!(store.upsert(None, &"x".repeat(MAX_BYTES + 1)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&src);
    }

    #[test]
    fn theme_store_corrupt_size_accent_and_inject() {
        let dir = tmp("theme");
        let mut th = ThemeState::load(&dir);
        assert!(th.enabled);
        assert_eq!(th.accent, "");
        assert_eq!(th.css, "");
        assert_eq!(th.effective_css(), "");
        assert_eq!(th.effective_accent(), None);

        th.save_css(":root { --accent: #ff8800; }").unwrap();
        th.accent = normalize_accent("#F80").unwrap();
        assert_eq!(th.accent, "#ff8800");
        th.save_meta().unwrap();
        assert_eq!(th.effective_css(), ":root { --accent: #ff8800; }");
        assert_eq!(th.effective_accent(), Some("#ff8800"));
        assert!(dir.join("theme.css").is_file());
        assert!(dir.join("theme.json").is_file());

        // Deaktiviert -> weder CSS noch Akzent-Override.
        th.enabled = false;
        th.save_meta().unwrap();
        assert_eq!(th.effective_css(), "");
        assert_eq!(th.effective_accent(), None);
        th.enabled = true;
        th.save_meta().unwrap();

        // Größenlimit.
        assert!(th.save_css(&"x".repeat(MAX_BYTES + 1)).is_err());
        assert!(th.css.len() < MAX_BYTES);
        // Neu laden liest die Datei von Platte.
        std::fs::write(&th.css_path, "body { color: blue; }").unwrap();
        th.reload_css().unwrap();
        assert_eq!(th.css, "body { color: blue; }");

        // Akzent-Normalisierung.
        assert_eq!(normalize_accent("#abc").as_deref(), Some("#aabbcc"));
        assert_eq!(normalize_accent("A1B2C3").as_deref(), Some("#a1b2c3"));
        assert_eq!(normalize_accent("red"), None);
        assert_eq!(normalize_accent("#12345"), None);
        assert_eq!(normalize_accent(""), None);

        // Kaputte theme.json -> theme.json.corrupt, Defaults.
        std::fs::write(&th.meta_path, b"{ kaputt").unwrap();
        let corrupt = ThemeState::load(&dir);
        assert!(!th.meta_path.exists());
        assert_eq!(std::fs::read(corrupt.meta_path.with_extension("json.corrupt")).unwrap(), b"{ kaputt");
        assert!(corrupt.enabled);
        assert_eq!(corrupt.accent, "");
        // Übergroße theme.css wird gelistet (too_large), aber nicht injiziert und nicht überschreibbar.
        let original = "x".repeat(MAX_BYTES + 1);
        std::fs::write(&corrupt.css_path, &original).unwrap();
        let mut big = ThemeState::load(&dir);
        assert!(big.too_large);
        assert_eq!(big.effective_css(), "");
        assert!(big.save_css("body {}").is_err(), "too_large verweigert Schreiben");
        assert_eq!(std::fs::read_to_string(&big.css_path).unwrap(), original);
        assert!(big.reload_css().is_err());
        // Deaktiviert/Verkleinern heilt too_large nicht über save_css (UI sperrt Editor).

        // Temp-Dateien mit vollem Dateinamen: theme.css.tmp und theme.json.tmp kollidieren nicht.
        assert!(write_atomic_full(&big.css_path, b"body {}").is_ok());
        assert!(write_atomic_full(&big.meta_path, b"{}").is_ok());
        assert!(!dir.join("theme.css.tmp").exists());
        assert!(!dir.join("theme.json.tmp").exists());
        assert!(!dir.join("theme.tmp").exists());

        // Style-Injection vor </head>, mit </-Escaping, leeres CSS = unverändert.
        let html = "<html><head><style>body{}</style></head><body></body></html>";
        assert_eq!(inject_style(html, THEME_CSS_ID, ""), html);
        let out = inject_style(html, THEME_CSS_ID, "body { color: red; } /* </style> */");
        assert!(out.contains("<style id=\"profox-app-theme\">body { color: red; } /* <\\/style> */</style>\n</head>"));
        assert!(out.find("profox-app-theme").unwrap() < out.find("</head>").unwrap());
        assert!(out.find("<style>body{}").unwrap() < out.find("profox-app-theme").unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_theme_css_removes_external_imports_and_urls() {
        let css = "@import url(\"https://evil.test/a.css\");\n@IMPORT \"https://evil.test/b.css\";\n\
                   body { background: url(https://evil.test/bg.png); color: red; }\n\
                   .ok { background: url(data:image/png;base64,AAA); }\n\
                   .ok2 { background: URL('data:image/svg+xml;utf8,<svg/>'); }\n\
                   .rel { background: url(../x.png); }\n\
                   /* @import https://evil.test/c.css; */\n\
                   .after { color: blue; }";
        let out = sanitize_theme_css(css);
        assert!(!out.contains("@import"), "import entfernt: {out}");
        assert!(!out.contains("@IMPORT"), "import case-insensitiv entfernt: {out}");
        assert!(!out.contains("evil.test"), "externe Ziele entfernt: {out}");
        assert!(!out.contains("../x.png"), "relative url entfernt: {out}");
        assert!(out.contains("url(data:image/png;base64,AAA)"), "data-URL bleibt: {out}");
        assert!(out.contains("URL('data:image/svg+xml;utf8,<svg/>')"), "data-URL mit Quotes bleibt: {out}");
        assert!(out.contains("body { background: ; color: red; }"), "Rest bleibt: {out}");
        assert!(out.contains(".after { color: blue; }"));
        // Injektion in HTML nutzt dieselbe bereinigte Ausgabe.
        let html = inject_style("<html><head></head></html>", THEME_CSS_ID, &out);
        assert!(!html.contains("evil.test"));
        assert!(html.contains("data:image/png"));
        // Fragmente wie @imports oder urlx werden nicht angefasst.
        let keep = ".x { --name: imports; } .y { background: urlx(foo); }";
        assert_eq!(sanitize_theme_css(keep), keep);
    }
}
