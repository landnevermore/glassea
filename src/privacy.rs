//! Privacy-Defaults: HTTPS-only (Standard an) und Löschen von Website-Daten.
//!
//! HTTPS-only stuft http://-Navigationen jeder Tab-Webview auf https:// hoch – auch
//! Links und Redirects aus Seiten. Nur explizit geladene http://-URLs (Adressleiste,
//! Lesezeichen, Verlauf, …) gelten als vom Nutzer gewollt. Schlägt die hochgestufte
//! Navigation fehl, wird einmal auf die ursprüngliche http://-URL zurückgefallen und
//! der Host für diese Sitzung als „http-ok“ gemerkt (keine Endlosschleife).
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE, COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE,
    COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES, COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE,
    ICoreWebView2, ICoreWebView2Profile2, ICoreWebView2_13,
};
use webview2_com::{
    ClearBrowsingDataCompletedHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, take_pwstr,
};
use windows_core::Interface;
use wry::{WebView, WebViewExtWindows};

struct Upgrade {
    nav_id: u64, // NavigationId der hochgestuften https-Navigation (0 bis sie startet)
    http: String,
    https: String,
}

#[derive(Default)]
struct State {
    enabled: bool,
    typed: HashMap<u64, String>,    // Tab -> explizit geladene http://-URL
    upgrade: HashMap<u64, Upgrade>, // Tab -> laufende Hochstufung
    http_ok: HashSet<String>,       // Hosts, die in dieser Sitzung http-only funktionieren
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State { enabled: true, ..Default::default() }))
}

/// Einstellung aus dem Profil übernehmen (fehlend = an).
pub fn set_enabled(on: bool) {
    state().lock().unwrap().enabled = on;
}

pub fn enabled() -> bool {
    state().lock().unwrap().enabled
}

/// Explizite Shell-Navigation merken, damit ihre http://-URL (auch bei Reload) gilt.
pub fn note_typed(tab_id: u64, url: &str) {
    let mut st = state().lock().unwrap();
    if is_http(url) {
        st.typed.insert(tab_id, url.to_string());
    } else {
        st.typed.remove(&tab_id);
    }
    st.upgrade.remove(&tab_id);
}

fn is_http(u: &str) -> bool {
    u.get(..7).map(|s| s.eq_ignore_ascii_case("http://")).unwrap_or(false)
}

fn is_https(u: &str) -> bool {
    u.get(..8).map(|s| s.eq_ignore_ascii_case("https://")).unwrap_or(false)
}

/// Reine Entscheidung: https-Ziel für eine Navigation, oder None wenn sie durch darf.
fn upgrade_target(
    uri: &str,
    typed: Option<&str>,
    enabled: bool,
    http_ok: &HashSet<String>,
) -> Option<String> {
    if !enabled || !is_http(uri) || typed == Some(uri) {
        return None;
    }
    let host = crate::blocking::host_of(uri)?.to_ascii_lowercase();
    if http_ok.contains(&host) {
        return None;
    }
    Some(format!("https://{}", &uri["http://".len()..]))
}

/// Reine Entscheidung: nach fehlgeschlagener HTTPS-Navigation einmal auf http zurück.
fn fallback_target(https_uri: &str, original_http: &str, success: bool) -> Option<String> {
    if success || !is_https(https_uri) || !is_http(original_http) {
        return None;
    }
    if crate::blocking::host_of(https_uri)? != crate::blocking::host_of(original_http)? {
        return None;
    }
    Some(original_http.to_string())
}

/// Hängt HTTPS-only an eine Tab-Webview (NavigationStarting + NavigationCompleted).
pub fn attach(webview: &WebView, id: u64) {
    let Ok(core) = webview.webview().cast::<ICoreWebView2>() else { return };
    let start_core = core.clone();
    let start = NavigationStartingEventHandler::create(Box::new(move |_sender, args| {
        let Some(args) = args else { return Ok(()) };
        let mut pw = Default::default();
        unsafe { args.Uri(&mut pw) }?;
        let uri = take_pwstr(pw);
        let mut nid = 0u64;
        unsafe { args.NavigationId(&mut nid) }?;
        let target = {
            let mut st = state().lock().unwrap();
            let typed = st.typed.get(&id).cloned();
            let target = upgrade_target(&uri, typed.as_deref(), st.enabled, &st.http_ok);
            if let Some(up) = target.clone() {
                st.upgrade.insert(
                    id,
                    Upgrade { nav_id: 0, http: uri.clone(), https: up },
                );
            } else if let Some(u) = st.upgrade.get_mut(&id) {
                if u.https == uri && u.nav_id == 0 {
                    u.nav_id = nid; // unsere hochgestufte Navigation läuft jetzt
                } else if u.https != uri && u.http != uri {
                    st.upgrade.remove(&id);
                }
            }
            target
        };
        if let Some(up) = target {
            unsafe { args.SetCancel(true) }?;
            let uri = windows_core::HSTRING::from(up.as_str());
            if unsafe { start_core.Navigate(&uri) }.is_err() {
                state().lock().unwrap().upgrade.remove(&id);
            }
        }
        Ok(())
    }));
    let done_core = core.clone();
    let done = NavigationCompletedEventHandler::create(Box::new(move |_sender, args| {
        let Some(args) = args else { return Ok(()) };
        let mut ok = windows_core::BOOL(0);
        unsafe { args.IsSuccess(&mut ok) }?;
        let mut nid = 0u64;
        unsafe { args.NavigationId(&mut nid) }?;
        let fallback = {
            let mut st = state().lock().unwrap();
            if ok.as_bool() {
                st.upgrade.remove(&id);
                None
            } else if st.upgrade.get(&id).map(|u| u.nav_id == nid && nid != 0).unwrap_or(false) {
                let u = st.upgrade.remove(&id).unwrap();
                fallback_target(&u.https, &u.http, false).map(|orig| {
                    if let Some(host) = crate::blocking::host_of(&orig) {
                        st.http_ok.insert(host.to_ascii_lowercase());
                    }
                    orig
                })
            } else {
                None // abgebrochene Original-Navigation oder fremder Fehler
            }
        };
        if let Some(orig) = fallback {
            let uri = windows_core::HSTRING::from(orig.as_str());
            let _ = unsafe { done_core.Navigate(&uri) };
        }
        Ok(())
    }));
    let mut t_start = 0;
    let mut t_done = 0;
    unsafe {
        let _ = core.add_NavigationStarting(&start, &mut t_start);
        let _ = core.add_NavigationCompleted(&done, &mut t_done);
    }
}

/// Cookies, Cache und DOM-Storage des gemeinsamen WebView2-Profils leeren.
pub fn clear_web_data(webview: &WebView) -> bool {
    let Ok(core) = webview.webview().cast::<ICoreWebView2_13>() else { return false };
    let Ok(profile) = (unsafe { core.Profile() }) else { return false };
    let Ok(profile2) = profile.cast::<ICoreWebView2Profile2>() else { return false };
    let kinds = COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES
        | COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE
        | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE
        | COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE;
    let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |_| Ok(())));
    unsafe { profile2.ClearBrowsingData(kinds, &handler) }.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_http_except_typed_or_known_host() {
        let ok = HashSet::from(["known.example".into()]);
        assert_eq!(
            upgrade_target("http://example.com/a?b=1", None, true, &ok).as_deref(),
            Some("https://example.com/a?b=1")
        );
        assert_eq!(
            upgrade_target("HTTP://Example.COM/", None, true, &ok).as_deref(),
            Some("https://Example.COM/")
        );
        assert_eq!(upgrade_target("http://example.com/", Some("http://example.com/"), true, &ok), None);
        assert_eq!(upgrade_target("http://known.example/x", None, true, &ok), None);
        assert_eq!(upgrade_target("http://example.com/", None, false, &ok), None);
        assert_eq!(upgrade_target("https://example.com/", None, true, &ok), None);
        assert_eq!(upgrade_target("about:blank", None, true, &ok), None);
    }

    #[test]
    fn falls_back_once_for_same_host() {
        assert_eq!(
            fallback_target("https://example.com/a", "http://example.com/a", false).as_deref(),
            Some("http://example.com/a")
        );
        assert_eq!(fallback_target("https://example.com/a", "http://example.com/a", true), None);
        assert_eq!(fallback_target("https://a.example/", "http://b.example/", false), None);
        assert_eq!(fallback_target("http://example.com/", "http://example.com/", false), None);
    }
}
