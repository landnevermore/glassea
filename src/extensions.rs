//! Extension-Ordner vorbereiten: .crx (Chromium) und .xpi (Firefox) entpacken.
//!
//! Firefox-Extensions laufen in Chromium nur, wenn sie kompatibel sind
//! (chrome.*-API statt browser.*, kein Manifest-V2-only). Wir entpacken sie
//! best effort und bereinigen das Manifest, mehr geht ohne Firefox-Engine nicht.
use std::path::Path;

pub fn prepare(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if ext != "crx" && ext != "xpi" {
            continue;
        }
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        // „..crx" hätte den Stem „." – das würde in den Extensions-Root entpacken.
        if stem.is_empty() || stem == "." || stem == ".." { continue; }
        let target = dir.join(&stem);
        if target.join("manifest.json").exists() {
            continue; // schon entpackt
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let Some(payload) = payload_offset(&ext, &bytes).and_then(|o| bytes.get(o..)) else { continue };
        let Ok(mut archive) = zip::ZipArchive::new(std::io::Cursor::new(payload)) else {
            continue;
        };
        if archive.extract(&target).is_err() {
            let _ = std::fs::remove_dir_all(&target);
            continue;
        }
        if ext == "xpi" {
            sanitize_firefox_manifest(&target);
        }
    }
    // Alte Installationen lagen unter dem rohen Platzhalter (__MSG_name__):
    // umbenennen, sobald der echte Name aus _locales aufgelöst werden kann.
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !path.is_dir() || !name.contains("__MSG_") {
            continue;
        }
        let Some((real, _, _, _)) = describe(&path) else { continue };
        let Some(folder) = folder_name(&real) else { continue };
        let target = dir.join(folder);
        if target != path && !target.exists() {
            let _ = std::fs::rename(&path, &target);
        }
    }
}

/// Name, Beschreibung, Version und Manifest-Version einer entpackten Extension.
pub fn describe(dir: &Path) -> Option<(String, String, String, u64)> {
    let raw = std::fs::read_to_string(dir.join("manifest.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let locale = v["default_locale"].as_str().unwrap_or("en");
    let localize = |key: &str| {
        msg_name(v[key].as_str().unwrap_or(""), locale, |loc| {
            std::fs::read_to_string(dir.join("_locales").join(loc).join("messages.json")).ok()
        })
    };
    let version = v["version"].as_str().unwrap_or("?").to_string();
    let mv = v["manifest_version"].as_u64().unwrap_or(0);
    Some((localize("name"), localize("description"), version, mv))
}

/// Hat die Extension eine Options-Seite bzw. per Enterprise-Policy verwaltbare Einstellungen?
/// Nur normale, relative Komponenten – Manifest-Pfade dürfen den Extension-Ordner nicht verlassen.
fn manifest_path(dir: &Path, rel: &str) -> Option<std::path::PathBuf> {
    let p = Path::new(rel);
    if !p.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    Some(dir.join(p))
}

/// Liest eine Datei aus dem Extension-Ordner, begrenzt auf 1 MiB.
fn read_capped(path: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 1 << 20 {
        return None;
    }
    std::fs::read(path).ok()
}

/// (options-Seite, Anzahl der managed-storage-Felder)
pub fn settings_info(dir: &Path) -> (bool, usize) {
    let Ok(raw) = std::fs::read_to_string(dir.join("manifest.json")) else { return (false, 0) };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { return (false, 0) };
    let options = !v["options_ui"].is_null() || !v["options_page"].is_null();
    let managed = v["storage"]["managed_schema"]
        .as_str()
        .and_then(|p| manifest_path(dir, p))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|s| s["properties"].as_object().map(|o| o.len()))
        .unwrap_or(0);
    (options, managed)
}

/// Icon der Extension als Data-URL: die Leisten-Webview darf keine lokalen Dateien laden.
pub fn icon_data_url(dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(dir.join("manifest.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let icons = v["icons"].as_object()?;
    let sizes: Vec<(u64, &str)> = icons
        .iter()
        .filter_map(|(k, val)| Some((k.parse().ok()?, val.as_str()?)))
        .collect();
    // Größtes Icon bis 128px (scharf, aber als Data-URL klein), sonst das kleinste.
    let (_, rel) = sizes
        .iter()
        .filter(|(s, _)| *s <= 128)
        .max_by_key(|(s, _)| *s)
        .or_else(|| sizes.iter().min_by_key(|(s, _)| *s))?;
    let path = manifest_path(dir, rel)?;
    let bytes = read_capped(&path)?;
    let mime = match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() {
        "svg" => "image/svg+xml",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "image/png",
    };
    use base64::Engine;
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    ))
}

/// Löst `__MSG_key__` über die messages.json einer Locale auf (Chrome-Konvention,
/// Key case-insensitive, Fallback auf englische Locales). Ohne Platzhalter: unverändert.
pub fn msg_name(raw: &str, locale: &str, mut load: impl FnMut(&str) -> Option<String>) -> String {
    let Some(key) = raw.strip_prefix("__MSG_").and_then(|s| s.strip_suffix("__")) else {
        return raw.to_string();
    };
    let mut tries = vec![locale.to_string()];
    for fb in ["en", "en_US", "en_GB"] {
        if !tries.iter().any(|t| t == fb) {
            tries.push(fb.to_string());
        }
    }
    for loc in tries {
        let Some(json) = load(&loc) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) else { continue };
        let entry = v.get(key).or_else(|| {
            v.as_object()
                .and_then(|o| o.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, val)| val))
        });
        if let Some(m) = entry.and_then(|e| e["message"].as_str()) {
            return m.to_string();
        }
    }
    key.to_string()
}

/// Ordnername aus dem Manifest-Namen: nur dateisystem-taugliche Zeichen.
pub fn folder_name(name: &str) -> Option<String> {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { '_' })
        .collect();
    let s = s.trim().trim_matches('.').to_string();
    (!s.is_empty()).then_some(s)
}

/// Sind alle Extension-Ordner schon im WebView2-Profil registriert?
/// Erneutes AddBrowserExtension bei jedem Start lässt Extensions wie AdBlock glauben,
/// sie seien neu installiert (→ Werbe-Tabs pro Start).
pub fn all_registered(dir: &Path, prefs: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(prefs) else { return false };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { return false };
    let Some(settings) = v["extensions"]["settings"].as_object() else { return false };
    let paths: Vec<String> = settings
        .values()
        .filter_map(|e| e["path"].as_str().map(|p| p.to_lowercase()))
        .collect();
    let dirs: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    !dirs.is_empty()
        && dirs
            .iter()
            .all(|d| paths.iter().any(|p| p == &d.to_string_lossy().to_lowercase()))
}

fn payload_offset(ext: &str, b: &[u8]) -> Option<usize> {
    if ext != "crx" {
        return Some(0);
    }
    if b.get(..4)? != b"Cr24" {
        return None;
    }
    let u32_at = |i: usize| -> Option<u32> { Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?)) };
    match u32_at(4)? {
        2 => Some(16 + u32_at(8)? as usize + u32_at(12)? as usize),
        3 => Some(12 + u32_at(8)? as usize),
        _ => None,
    }
}

fn sanitize_firefox_manifest(target: &Path) {
    let path = target.join("manifest.json");
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(obj) = v.as_object_mut() {
                obj.remove("browser_specific_settings");
                obj.remove("applications");
            }
            if let Ok(out) = serde_json::to_string_pretty(&v) {
                let _ = std::fs::write(&path, out);
            }
        }
    }
    let _ = std::fs::write(
        target.join("GLASSEA-README.txt"),
        "Aus einem Firefox-XPI entpackt.\n\
         Firefox-Extensions nutzen browser.*-APIs und oft Manifest V2 - in der\n\
         Chromium-Engine (WebView2) laufen sie nur, wenn sie kompatibel sind\n\
         (MV3 + chrome.*-API). Nicht kompatible Extensions werden beim Start ignoriert.\n",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_localized_name_case_insensitive() {
        let name = msg_name("__MSG_name__", "en_US", |loc| {
            (loc == "en_US").then(|| r#"{ "NAME": { "message": "AdBlock" } }"#.to_string())
        });
        assert_eq!(name, "AdBlock");
    }

    #[test]
    fn keeps_plain_name_and_unresolved_key() {
        assert_eq!(msg_name("AdBlock", "en", |_| None), "AdBlock");
        assert_eq!(msg_name("__MSG_missing__", "en", |_| None), "missing");
    }
}
