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
        let target = dir.join(&stem);
        if target.join("manifest.json").exists() {
            continue; // schon entpackt
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let Some(offset) = payload_offset(&ext, &bytes) else { continue };
        let Ok(mut archive) = zip::ZipArchive::new(std::io::Cursor::new(&bytes[offset..])) else {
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
