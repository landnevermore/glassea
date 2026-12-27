//! Website-Berechtigungen (Kamera, Mikrofon, Standort, …):
//! Standard = ablehnen; pro Domain explizit erlaubt in profox-data\permissions.json.
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_CAMERA,
    COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ, COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION,
    COREWEBVIEW2_PERMISSION_KIND_MICROPHONE, COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS,
    COREWEBVIEW2_PERMISSION_STATE_ALLOW, COREWEBVIEW2_PERMISSION_STATE_DENY, ICoreWebView2,
};

static PERMS: OnceLock<RwLock<HashMap<String, Vec<String>>>> = OnceLock::new();

fn path() -> std::path::PathBuf {
    crate::data_dir().join("permissions.json")
}

pub fn init() {
    let map = std::fs::read_to_string(path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let _ = PERMS.set(RwLock::new(map));
}

pub fn kind_name(kind: COREWEBVIEW2_PERMISSION_KIND) -> &'static str {
    match kind {
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => "microphone",
        COREWEBVIEW2_PERMISSION_KIND_CAMERA => "camera",
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => "geolocation",
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => "notifications",
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => "clipboard",
        _ => "other",
    }
}

pub fn allowed(host: &str, kind: &str) -> bool {
    PERMS
        .get()
        .map(|m| {
            m.read()
                .unwrap()
                .get(&host.to_lowercase())
                .map(|v| v.iter().any(|k| k == kind))
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

/// Umschalten und speichern; Rückgabe = neuer Zustand.
pub fn toggle(host: &str, kind: &str) -> bool {
    let Some(m) = PERMS.get() else { return false };
    let mut m = m.write().unwrap();
    let host = host.to_lowercase();
    let v = m.entry(host.clone()).or_default();
    let on = if let Some(i) = v.iter().position(|k| k == kind) {
        v.remove(i);
        false
    } else {
        v.push(kind.to_string());
        true
    };
    if v.is_empty() {
        m.remove(&host);
    }
    if let Ok(json) = serde_json::to_string_pretty(&*m) {
        let _ = crate::write_atomic(&path(), json.as_bytes());
    }
    on
}

/// Zustand der wichtigsten Berechtigungen einer Domain für die UI.
pub fn state(host: &str) -> serde_json::Value {
    let m = PERMS.get().map(|m| m.read().unwrap().clone()).unwrap_or_default();
    let v = m.get(&host.to_lowercase()).cloned().unwrap_or_default();
    let has = |k: &str| v.iter().any(|x| x == k);
    serde_json::json!({
        "camera": has("camera"),
        "microphone": has("microphone"),
        "geolocation": has("geolocation"),
    })
}

/// Hängt die Berechtigungs-Prüfung an eine WebView: erlaubt nur, was in permissions.json steht.
pub fn attach(webview: &wry::WebView) {
    use webview2_com::{take_pwstr, PermissionRequestedEventHandler};
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    let Ok(core) = webview.webview().cast::<ICoreWebView2>() else { return };
    let handler = PermissionRequestedEventHandler::create(Box::new(move |_sender, args| {
        let Some(args) = args else { return Ok(()) };
        let mut pw = Default::default();
        unsafe { args.Uri(&mut pw) }?;
        let host = crate::blocking::host_of(&take_pwstr(pw)).unwrap_or_default();
        let mut kind = Default::default();
        unsafe { args.PermissionKind(&mut kind) }?;
        let allow = allowed(&host, kind_name(kind));
        unsafe {
            args.SetState(if allow {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW
            } else {
                COREWEBVIEW2_PERMISSION_STATE_DENY
            })
        }?;
        Ok(())
    }));
    let mut token = 0;
    unsafe {
        let _ = core.add_PermissionRequested(&handler, &mut token);
    }
}
