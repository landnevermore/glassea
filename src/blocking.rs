//! AdBlocker-Kern: ABP-kompatible Regeln (Domain + Pfad + Ressourcentyp), kosmetische Filter
//! und per-Site-Shields. Standard: blocken; Ausnahmen (`@@`) gewinnen immer.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Ressourcen-Typen als Bitmaske (siehe `context_bit`).
pub const K_DOC: u32 = 1;
pub const K_CSS: u32 = 2;
pub const K_IMG: u32 = 4;
pub const K_MEDIA: u32 = 8;
pub const K_FONT: u32 = 16;
pub const K_SCRIPT: u32 = 32;
pub const K_XHR: u32 = 64;
pub const K_SUB: u32 = 128;
pub const K_OTHER: u32 = 256;

#[derive(Default)]
struct Cond {
    path: String, // leer = ganze Domain
    kinds: u32,   // 0 = alle
}

/// Eine importierte Filterliste (profox-data/filters.json).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct FilterList {
    pub url: String,
    pub enabled: bool,
    #[serde(default)]
    pub rules: usize,
    #[serde(default)]
    pub updated: u64,
}

/// Kuratierte Standard-Listen (EasyList & Co) – per Knopf ladbar.
pub const DEFAULT_LISTS: &[&str] = &[
    "https://easylist.to/easylist/easylist.txt",
    "https://easylist.to/easylist/easyprivacy.txt",
    "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/badware.txt",
    "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext",
    "https://easylist.to/easylistgermany/easylistgermany.txt",
    "https://small.oisd.nl/",
];

#[derive(Default)]
pub struct Blocker {
    block: HashMap<String, Vec<Cond>>,
    allow: HashMap<String, Vec<Cond>>,
    cosmetic: HashMap<String, Vec<String>>,
    cosmetic_hide: HashMap<String, Vec<String>>,
    generic: Vec<String>,
    shields_off: HashSet<String>,
    shields_path: Option<PathBuf>,
    lists: Vec<FilterList>,
    filters_path: Option<PathBuf>,
}

/// Eingebettete Startliste (Tracker-/Werbe-Domains); volle Listen kommen von der Platte.
const STARTER: &str = "\
doubleclick.net
googlesyndication.com
google-analytics.com
googletagmanager.com
adservice.google.com
facebook.net
connect.facebook.net
scorecardresearch.com
adnxs.com
taboola.com
outbrain.com
criteo.com
criteo.net
hotjar.com
segment.io
amazon-adsystem.com
";

impl Blocker {
    pub fn load(data_dir: &Path) -> Self {
        let mut b = Blocker {
            shields_path: Some(data_dir.join("shields.json")),
            filters_path: Some(data_dir.join("filters.json")),
            ..Default::default()
        };
        b.parse(STARTER);
        // Importierte Listen: Metadaten aus filters.json; ohne Metadaten alle *.txt einlesen.
        if let Ok(raw) = std::fs::read_to_string(data_dir.join("filters.json")) {
            if let Ok(lists) = serde_json::from_str::<Vec<FilterList>>(&raw) {
                b.lists = lists;
            }
        }
        let filters_dir = data_dir.join("filters");
        if b.lists.is_empty() {
            if let Ok(rd) = std::fs::read_dir(&filters_dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.extension().and_then(|x| x.to_str()) == Some("txt") {
                        if let Ok(raw) = std::fs::read_to_string(&p) {
                            b.parse(&raw);
                        }
                    }
                }
            }
        } else {
            let enabled: Vec<String> =
                b.lists.iter().filter(|l| l.enabled).map(|l| list_file(&l.url)).collect();
            for f in enabled {
                if let Ok(raw) = std::fs::read_to_string(filters_dir.join(f)) {
                    b.parse(&raw);
                }
            }
        }
        // Shields pro Seite (Domain -> an/aus).
        if let Ok(raw) = std::fs::read_to_string(data_dir.join("shields.json")) {
            if let Ok(v) = serde_json::from_str::<std::collections::HashMap<String, bool>>(&raw) {
                for (host, on) in v {
                    if !on {
                        b.shields_off.insert(host.to_lowercase());
                    }
                }
            }
        }
        b
    }

    fn parse(&mut self, raw: &str) {
        for line in raw.lines() {
            let l = line.trim();
            if l.is_empty() || l.starts_with(['!', '[']) {
                continue;
            }
            // Kosmetische Regeln: ##, #@#, #?#, #$# (Ausnahmen getrennt gespeichert).
            if let Some(pos) = l.find("##") {
                self.cosmetic_rule(&l[..pos], &l[pos + 2..], false);
                continue;
            }
            if let Some(pos) = l.find("#@#") {
                self.cosmetic_rule(&l[..pos], &l[pos + 3..], true);
                continue;
            }
            if l.contains("#?#") || l.contains("#$#") || l.starts_with('/') {
                continue; // prozedurales/Regex/Scriptlet: v1 nicht
            }
            let (l, exception) = match l.strip_prefix("@@") {
                Some(r) => (r, true),
                None => (l, false),
            };
            let (urlpart, opts) = match l.split_once('$') {
                Some((u, o)) => (u, Some(o)),
                None => (l, None),
            };
            let kinds = match opts {
                Some(o) => match kind_mask(o) {
                    Some(k) => k,
                    None => continue, // $domain=, ~Optionen usw.: vorsichtshalber überspringen
                },
                None => 0,
            };
            let Some((domain, path)) = url_domain_path(urlpart) else { continue };
            let c = Cond { path, kinds };
            let map = if exception { &mut self.allow } else { &mut self.block };
            map.entry(domain).or_default().push(c);
        }
    }

    fn cosmetic_rule(&mut self, domains: &str, sel: &str, exception: bool) {
        let sel = sel.trim();
        if sel.is_empty() || sel.len() > 200 {
            return;
        }
        // Nur einfache Selektoren – kein Ausbruch aus dem erzeugten CSS möglich.
        if sel.chars().any(|c| "{}<>\\".contains(c)) {
            return;
        }
        if domains.is_empty() {
            if !exception {
                self.generic.push(sel.to_string());
            }
            return;
        }
        for d in domains.split(',') {
            let raw = d.trim();
            let neg = raw.starts_with('~');
            let d = raw.trim_start_matches('~').to_lowercase();
            if !valid_domain(&d) {
                continue;
            }
            let map = if exception || neg { &mut self.cosmetic_hide } else { &mut self.cosmetic };
            map.entry(d).or_default().push(sel.to_string());
        }
    }

    fn match_set(set: &HashMap<String, Vec<Cond>>, host: &str, path: &str, kind: u32) -> bool {
        if set.is_empty() {
            return false;
        }
        // Suffix-Match an Label-Grenzen: ads.example.com matcht example.com, aber nicht plexample.com.
        let mut rest = host;
        loop {
            if let Some(conds) = set.get(rest) {
                for c in conds {
                    let kind_ok = c.kinds == 0 || c.kinds & kind != 0;
                    let path_ok = c.path.is_empty() || path.starts_with(&c.path);
                    if kind_ok && path_ok {
                        return true;
                    }
                }
            }
            match rest.split_once('.') {
                Some((_, tail)) if !tail.is_empty() => rest = tail,
                _ => return false,
            }
        }
    }

    pub fn shields_on(&self, host: &str) -> bool {
        !is_suffix(&self.shields_off, host)
    }

    /// Sichtbarkeit umschalten und in shields.json speichern.
    pub fn set_shields(&mut self, host: &str, on: bool) {
        let host = host.to_lowercase();
        if on {
            self.shields_off.remove(&host);
        } else {
            self.shields_off.insert(host);
        }
        if let Some(p) = &self.shields_path {
            let map: std::collections::HashMap<&str, bool> =
                self.shields_off.iter().map(|h| (h.as_str(), false)).collect();
            if let Ok(s) = serde_json::to_string_pretty(&map) {
                let _ = crate::write_atomic(p, s.as_bytes());
            }
        }
    }

    // ---- Filterlisten (importiert per URL, filters.json + filters\<datei>.txt) ----

    pub fn lists_json(&self) -> String {
        serde_json::to_string(&self.lists).unwrap_or_else(|_| "[]".into())
    }

    fn save_filters(&self) {
        let Some(p) = &self.filters_path else { return };
        if let Ok(s) = serde_json::to_string_pretty(&self.lists) {
            let _ = crate::write_atomic(p, s.as_bytes());
        }
    }

    /// Nach einem Download: Eintrag anlegen/aktualisieren (Regelzahl + Zeitstempel).
    pub fn register_list(&mut self, url: &str, rules: usize) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        match self.lists.iter_mut().find(|l| l.url == url) {
            Some(l) => {
                l.rules = rules;
                l.updated = now;
                l.enabled = true;
            }
            None => self.lists.push(FilterList { url: url.to_string(), enabled: true, rules, updated: now }),
        }
        self.save_filters();
    }

    /// Liste an-/ausschalten (Aus = Regeln werden beim nächsten Reload nicht geladen).
    pub fn toggle_list(&mut self, url: &str) {
        if let Some(l) = self.lists.iter_mut().find(|l| l.url == url) {
            l.enabled = !l.enabled;
        }
        self.save_filters();
    }

    /// Liste entfernen (Metadaten + heruntergeladene Datei).
    pub fn remove_list(&mut self, url: &str) {
        self.lists.retain(|l| l.url != url);
        self.save_filters();
        if let Some(p) = &self.filters_path {
            if let Some(dir) = p.parent() {
                let _ = std::fs::remove_file(dir.join("filters").join(list_file(url)));
            }
        }
    }

    /// Blockiert? `kind` ist die Ressourcen-Bitmaske der Anfrage.
    pub fn is_blocked_kind(&self, url: &str, kind: u32) -> bool {
        let Some(host) = host_of(url) else { return false };
        if !self.shields_on(&host) {
            return false;
        }
        let path = url_path(url);
        if Self::match_set(&self.allow, &host, &path, kind) {
            return false; // Ausnahme gewinnt
        }
        Self::match_set(&self.block, &host, &path, kind)
    }

    #[cfg(test)]
    pub fn is_blocked(&self, url: &str) -> bool {
        self.is_blocked_kind(url, 0)
    }

    /// CSS zum Verstecken von Werbe-Resten für eine Domain (kosmetische Filter).
    pub fn cosmetic_css(&self, host: &str) -> String {
        let mut sels: Vec<&str> = self.generic.iter().filter(|s| !is_bait(s)).map(|s| s.as_str()).collect();
        let mut hide: HashSet<&str> = HashSet::new();
        let mut rest = host;
        loop {
            if let Some(v) = self.cosmetic.get(rest) {
                sels.extend(v.iter().map(|s| s.as_str()));
            }
            if let Some(v) = self.cosmetic_hide.get(rest) {
                hide.extend(v.iter().map(|s| s.as_str()));
            }
            match rest.split_once('.') {
                Some((_, tail)) if !tail.is_empty() => rest = tail,
                _ => break,
            }
        }
        let mut css = String::new();
        for s in sels.into_iter().filter(|s| !hide.contains(s)).take(3000) {
            css.push_str(s);
            css.push_str("{display:none !important}\n");
        }
        css
    }
}

/// Selektoren, die typische Adblock-Detektoren als Köder nutzen – generisch nie verstecken,
/// sonst meldet die Seite „Adblocker erkannt". Vollständiger Anti-Adblock-Schutz braucht
/// Scriptlets (set-constant/prevent-fetch), das ist v2.
const BAIT: &[&str] = &[
    "adsbox", "ad-banner", "ad-banner-container", "ad-placeholder", "adsbygoogle", "adblock",
    "ad_blocker", "adblocker", "banner-ad", "google-ads", "advertisement", "advert",
];

fn is_bait(sel: &str) -> bool {
    let s = sel.to_lowercase();
    BAIT.iter().any(|b| s.contains(b))
}

fn is_suffix(set: &HashSet<String>, host: &str) -> bool {
    let mut rest = host;
    loop {
        if set.contains(rest) {
            return true;
        }
        match rest.split_once('.') {
            Some((_, tail)) if !tail.is_empty() => rest = tail,
            _ => return false,
        }
    }
}

/// Host aus einer URL: https://user:pw@host:443/pfad -> host.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let auth = rest.split(['/', '?', '#']).next()?;
    let host = auth.rsplit('@').next()?.split(':').next()?.to_lowercase();
    if host.is_empty() { None } else { Some(host) }
}

/// Pfad+Query einer URL (für Pfad-Regeln), ohne Fragment.
fn url_path(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    match rest.find('/') {
        Some(i) => rest[i..].split('#').next().unwrap_or("").to_string(),
        None => "/".into(),
    }
}

fn valid_domain(d: &str) -> bool {
    !d.is_empty()
        && d.len() <= 253
        && d.contains('.')
        && !d.starts_with('.')
        && !d.ends_with('.')
        && d.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// Optionen (`$script,third-party`) zu einer Ressourcen-Bitmaske; None = überspringen.
fn kind_mask(opts: &str) -> Option<u32> {
    let mut m = 0u32;
    for o in opts.split(',') {
        let o = o.trim();
        if o.starts_with('~') {
            return None; // negierte Optionen: vorsichtshalber überspringen
        }
        m |= match o {
            "script" => K_SCRIPT,
            "image" => K_IMG,
            "stylesheet" => K_CSS,
            "media" => K_MEDIA,
            "font" => K_FONT,
            "xmlhttprequest" => K_XHR,
            "subdocument" => K_SUB,
            "document" => K_DOC,
            "other" => K_OTHER,
            // Diese Optionen schränken die Domain nicht ein, die wir blocken.
            "third-party" | "3p" | "ping" | "websocket" | "object" | "popup" | "important" => 0,
            _ => return None, // $domain=, $redirect usw.: überspringen
        };
    }
    Some(m)
}

/// Domain (+ optionaler Pfad-Präfix) aus einer ABP-/Hosts-Zeile.
fn url_domain_path(rule: &str) -> Option<(String, String)> {
    // Hosts-Format: "0.0.0.0 domain" / "127.0.0.1 domain"
    if let Some((ip, dom)) = rule.split_once(' ') {
        if ip.starts_with("0.0.0.0") || ip.starts_with("127.") {
            let d = dom.trim().trim_end_matches('.').to_lowercase();
            return valid_domain(&d).then(|| (d, String::new()));
        }
    }
    let r = rule.trim_start_matches('|');
    let r = r.strip_prefix("http://").or_else(|| r.strip_prefix("https://")).unwrap_or(r);
    let r = r.strip_prefix("||").unwrap_or(r);
    let end = r.find(['^', '/']).unwrap_or(r.len());
    let domain = r[..end].trim_end_matches('.').to_lowercase();
    if !valid_domain(&domain) {
        return None;
    }
    let mut path = String::new();
    if let Some(rest) = r[end..].strip_prefix('/') {
        // Nur der literale Anfang bis zum ersten Wildcard.
        let p = rest.split('*').next().unwrap_or("");
        if !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || "-._~/?=&%+".contains(c)) {
            path = format!("/{p}");
        }
    }
    Some((domain, path))
}

// ---- Laufzeit: ein globaler Blocker + Request-Hook pro Tab ----

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

static BLOCKER: OnceLock<RwLock<Blocker>> = OnceLock::new();

pub fn init(data_dir: &Path) {
    let _ = BLOCKER.set(RwLock::new(Blocker::load(data_dir)));
}

/// Blocker aus der Platte neu aufbauen (nach Listen-Änderungen).
pub fn reload(data_dir: &Path) {
    if let Some(b) = BLOCKER.get() {
        *b.write().unwrap() = Blocker::load(data_dir);
    }
}

/// Dateiname einer Listen-URL unter filters\ (lesbar, deterministisch).
fn list_file(url: &str) -> String {
    let mut s: String =
        url.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    s.truncate(120);
    s.push_str(".txt");
    s
}

/// Liste herunterladen und ablegen – ohne Blocker-Lock, damit Seiten währenddessen
/// weiter geladen werden. Gibt die Zahl der Regeln zurück.
pub fn download_list(url: &str, dir: &Path) -> Result<usize, String> {
    use std::io::Read;
    let url = url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Nur http(s)-URLs".into());
    }
    let resp = ureq::get(url).set("User-Agent", "Glassea-Filterbot").call().map_err(|e| e.to_string())?;
    let mut body = String::new();
    resp.into_reader()
        .take(16 * 1024 * 1024)
        .read_to_string(&mut body)
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    crate::write_atomic(&dir.join(list_file(url)), body.as_bytes()).map_err(|e| e.to_string())?;
    Ok(body
        .lines()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with(['!', '['])
        })
        .count())
}

fn is_blocked(url: &str, kind: u32) -> bool {
    BLOCKER.get().map(|b| b.read().unwrap().is_blocked_kind(url, kind)).unwrap_or(false)
}

/// Zugriff auf den globalen Blocker (z. B. Shields umschalten).
pub fn with<R>(f: impl FnOnce(&mut Blocker) -> R) -> Option<R> {
    BLOCKER.get().map(|b| f(&mut b.write().unwrap()))
}

/// WebView2-Ressourcen-Kontext -> Bitmaske für `is_blocked_kind`.
fn context_bit(ctx: webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> u32 {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    match ctx {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => K_DOC,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => K_CSS,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => K_IMG,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => K_MEDIA,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => K_FONT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => K_SCRIPT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST => K_XHR,
        _ => K_OTHER,
    }
}

/// Menschenlesbares Label für eine Ressourcen-Bitmaske (Shields-Panel).
pub fn kind_label(kind: u32) -> &'static str {
    match kind {
        K_SCRIPT => "Skript",
        K_IMG => "Bild",
        K_XHR => "XHR",
        K_SUB => "Frame",
        K_CSS => "CSS",
        K_MEDIA => "Media",
        K_FONT => "Font",
        K_DOC => "Seite",
        _ => "Sonstiges",
    }
}

/// Hängt den Request-Hook an eine WebView: blockierte Requests enden als 403,
/// jeder Block zählt `blocks` hoch und landet als "host|Typ" im Log (Badge/Panel).
pub fn install(
    webview: &wry::WebView,
    blocks: Arc<AtomicU64>,
    log: Arc<std::sync::Mutex<HashMap<String, u64>>>,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2_2, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    };
    use webview2_com::{take_pwstr, WebResourceRequestedEventHandler};
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    let Ok(core) = webview.webview().cast::<ICoreWebView2>() else { return };
    let Ok(core2) = core.cast::<ICoreWebView2_2>() else { return };
    let Ok(env) = (unsafe { core2.Environment() }) else { return };
    unsafe {
        let _ = core.AddWebResourceRequestedFilter(windows_core::w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
    }
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |_sender, args| {
        let Some(args) = args else { return Ok(()) };
        let req = unsafe { args.Request() }?;
        let mut pw = Default::default();
        unsafe { req.Uri(&mut pw) }?;
        let url = take_pwstr(pw);
        let mut ctx = Default::default();
        unsafe { args.ResourceContext(&mut ctx) }?;
        if !is_blocked(&url, context_bit(ctx)) {
            return Ok(());
        }
        blocks.fetch_add(1, Ordering::Relaxed);
        // Für das Shields-Panel mitloggen, was und wie blockiert wurde (gedeckelt).
        if let Some(host) = host_of(&url) {
            let mut l = log.lock().unwrap();
            if l.len() < 500 {
                *l.entry(format!("{host}|{}", kind_label(context_bit(ctx)))).or_insert(0) += 1;
            }
        }
        // Ganze Seite blockiert: eigene Hinweisseite statt nacktem 403 – man kann fortsetzen.
        if context_bit(ctx) == K_DOC {
            let html = interstitial_html(&url);
            if let Some(stream) = unsafe { windows62::Win32::UI::Shell::SHCreateMemStream(Some(html.as_bytes())) } {
                if let Ok(resp) = unsafe {
                    env.CreateWebResourceResponse(
                        &stream,
                        200,
                        windows_core::w!("OK"),
                        windows_core::w!("Content-Type: text/html; charset=utf-8"),
                    )
                } {
                    let _ = unsafe { args.SetResponse(&resp) };
                }
            }
            return Ok(());
        }
        // Leerer Stream als Antwort-Inhalt – aus derselben windows-Version wie webview2-com.
        let Some(empty) = (unsafe { windows62::Win32::UI::Shell::SHCreateMemStream(None) }) else {
            return Ok(());
        };
        let resp = unsafe {
            env.CreateWebResourceResponse(&empty, 403, windows_core::w!("Blocked"), windows_core::w!(""))?
        };
        unsafe { args.SetResponse(&resp) }?;
        Ok(())
    }));
    let mut token = 0;
    unsafe {
        let _ = core.add_WebResourceRequested(&handler, &mut token);
    }
}

/// Hinweisseite für blockierte Dokumente: erklärt kurz und bietet „Weiter zur Webseite".
fn interstitial_html(url: &str) -> String {
    let host = host_of(url).unwrap_or_default();
    format!(
        r#"<!doctype html><meta charset="utf-8"><title>Seite blockiert</title>
<style>
html,body{{margin:0;height:100%;font:14px "Segoe UI",system-ui,sans-serif;background:#1c1b22;color:#fff;display:grid;place-items:center}}
.card{{max-width:420px;margin:16px;padding:24px 28px;border:1px solid rgba(255,255,255,.12);border-radius:14px;text-align:center}}
h1{{font-size:18px;margin:0 0 8px}}p{{color:rgba(255,255,255,.75);margin:0 0 18px;line-height:1.5}}
button{{font:inherit;padding:9px 16px;margin:0 4px;border-radius:9px;border:1px solid rgba(255,255,255,.2);cursor:pointer}}
#go{{background:#60cdff;color:#000;font-weight:600;border:0}}#back{{background:transparent;color:#fff}}
</style>
<div class="card"><h1>Seite blockiert</h1>
<p><b>{host}</b> steht auf der Blockliste (Werbe-/Tracker-Domain).</p>
<button id="go">Weiter zur Webseite</button><button id="back">Zurück</button></div>
<script>
document.getElementById('go').onclick = () => {{ if (window.ipc) window.ipc.postMessage('gsbypass ' + location.href); }};
document.getElementById('back').onclick = () => history.back();
</script>"#,
        host = host
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocker(raw: &str) -> Blocker {
        let mut b = Blocker::default();
        b.parse(raw);
        b
    }

    #[test]
    fn blocks_domain_and_subdomains_only() {
        let b = blocker("||ads.example.com^\n! Kommentar\n/ads?[0-9]+/\n");
        assert!(b.is_blocked("https://ads.example.com/x.js"));
        assert!(b.is_blocked("https://sub.ads.example.com/x.js"));
        assert!(!b.is_blocked("https://notads.example.com/x.js"));
        assert!(!b.is_blocked("https://example.com/x.js"));
    }

    #[test]
    fn exception_wins() {
        let b = blocker("||doubleclick.net^\n@@||doubleclick.net^\n");
        assert!(!b.is_blocked("https://ad.doubleclick.net/pixel"));
    }

    #[test]
    fn hosts_format_and_unknown_options_skipped() {
        let b = blocker("0.0.0.0 tracker.example\n||ads.example^$domain=news.example\n||ads.example^$script\n");
        assert!(b.is_blocked("https://tracker.example/a"));
        // $domain= wird übersprungen, $script blockt nur Skripte.
        assert!(!b.is_blocked_kind("https://ads.example/a.png", K_IMG));
        assert!(b.is_blocked_kind("https://ads.example/a.js", K_SCRIPT));
    }

    #[test]
    fn path_rules_are_precise() {
        let b = blocker("||cdn.example.com/ads/\n");
        assert!(b.is_blocked("https://cdn.example.com/ads/banner.png"));
        assert!(!b.is_blocked("https://cdn.example.com/real/content.png"));
    }

    #[test]
    fn shields_off_disables_blocking() {
        let mut b = blocker("||ads.example.com^\n");
        assert!(b.is_blocked("https://ads.example.com/x"));
        b.shields_off.insert("example.com".into());
        assert!(!b.is_blocked("https://ads.example.com/x"));
        assert!(b.shields_on("other.com"));
    }

    #[test]
    fn cosmetic_css_per_domain_with_exception() {
        let b = blocker("##.ad-generic\n##.ad-hidden\nexample.com##.ad-span\nexample.com#@#.ad-hidden\n");
        let css = b.cosmetic_css("www.example.com");
        assert!(css.contains(".ad-generic"));
        assert!(css.contains(".ad-span"));
        assert!(!css.contains(".ad-hidden{"));
        let other = b.cosmetic_css("other.org");
        assert!(other.contains(".ad-hidden")); // Ausnahme gilt nur für example.com
        assert!(!other.contains(".ad-span{"));
    }

    #[test]
    fn rejects_css_breakout_and_bad_domains() {
        let b = blocker("example.com##}.x{display:block\n||bad domain^\n||evil.example^$domain=a.com\n");
        assert!(b.cosmetic_css("example.com").is_empty());
        assert!(!b.is_blocked("https://evil.example/x"));
    }

    #[test]
    fn bait_selectors_not_hidden_generically() {
        let b = blocker("##.adsbox\n##.ad-normal\nexample.com##.adsbox\n");
        let css = b.cosmetic_css("other.org");
        assert!(!css.contains(".adsbox"));
        assert!(css.contains(".ad-normal"));
        // Domain-spezifisch ist Absicht und bleibt erlaubt.
        assert!(b.cosmetic_css("example.com").contains(".adsbox"));
    }

    #[test]
    fn host_parsing() {
        assert_eq!(host_of("https://user:pw@Host.Example:443/a?b").as_deref(), Some("host.example"));
        assert_eq!(host_of("http://example.com"), Some("example.com".to_string()));
        assert_eq!(url_path("https://example.com/a/b?q=1#x"), "/a/b?q=1");
    }
}
