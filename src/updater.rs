//! Selbst-Update über GitHub Releases: prüfen, herunterladen, beim Beenden ersetzen.
//! Das Repo ist öffentlich, daher reicht die GitHub-API ohne Token.
use std::io::Read;
use std::path::{Path, PathBuf};

pub const REPO: &str = "landnevermore/glassea";
const ASSET: &str = "glassea.exe";
const SIG_ASSET: &str = "glassea.exe.sig";
const UA: &str = "Glassea-Updater";

/// Ed25519-Public-Key der Release-Signatur (base64, 32 Bytes).
/// Der private Schlüssel liegt nur außerhalb des Repos (CI-Secret `GLASSEA_SIGNING_KEY`).
const RELEASE_PUBKEY: &str = "FlnwLramnL3Dwa7f8SPiJFUWcSztX1HQwfbtZwvQc90=";

#[derive(Clone, Default)]
pub struct State {
    pub latest: String,
    pub ready: bool,
    pub error: String,
    pub notes: String,
}

/// Eingebettete Release-Notes aller Versionen (eine Quelle mit dem Repo).
pub const CHANGELOG: &str = include_str!("../CHANGELOG.md");

/// Abschnitt für eine Version aus der CHANGELOG.md, z. B. "## [0.2.0] - …".
pub fn changelog_for(version: &str) -> String {
    let head = format!("## [{version}]");
    let Some(start) = CHANGELOG.find(&head) else { return String::new() };
    let rest = &CHANGELOG[start..];
    let end = rest[1..].find("\n## [").map(|i| i + 1).unwrap_or(rest.len());
    rest[..end].trim().to_string()
}

/// Kurzfassung der Notes der laufenden Version (eine Toast-Zeile).
pub fn summary_for_current() -> String {
    let mut parts = Vec::new();
    for line in changelog_for(env!("CARGO_PKG_VERSION")).lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("## ") || line.starts_with("### ") {
            continue;
        }
        parts.push(line.trim_start_matches("- ").to_string());
    }
    let mut s = parts.join(" · ");
    if s.chars().count() > 220 {
        s = s.chars().take(217).collect::<String>() + "…";
    }
    s
}

/// "1.2.10" > "1.2.9"; Vorab-Suffixe (-rc.1) zählen als kleiner.
pub fn is_newer(latest: &str, current: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        v.split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    }
    let (a, b) = (parts(latest), parts(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    !latest.contains('-') && current.contains('-')
}

fn http_get(url: &str) -> Result<Vec<u8>, String> {
    let resp = ureq::get(url)
        .set("User-Agent", UA)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    resp.into_reader().read_to_end(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

fn release_key() -> Result<ed25519_dalek::VerifyingKey, String> {
    use base64::Engine;
    let raw = base64::engine::general_purpose::STANDARD
        .decode(RELEASE_PUBKEY)
        .map_err(|_| "Release-Schlüssel ist kein base64".to_string())?;
    let raw: [u8; 32] =
        raw.try_into().map_err(|_| "Release-Schlüssel sind nicht 32 Bytes".to_string())?;
    ed25519_dalek::VerifyingKey::from_bytes(&raw).map_err(|_| "Release-Schlüssel ungültig".to_string())
}

/// Prüft die Signatur der heruntergeladenen exe gegen den eingebetteten Schlüssel.
fn verify_exe(exe: &[u8], sig_b64: &[u8], key: &ed25519_dalek::VerifyingKey) -> Result<(), String> {
    use base64::Engine;
    let sig_b64 = std::str::from_utf8(sig_b64).map_err(|_| "Update-Signatur unlesbar".to_string())?;
    let sig = base64::engine::general_purpose::STANDARD
        .decode(sig_b64.trim())
        .map_err(|_| "Update-Signatur unlesbar".to_string())?;
    let sig = ed25519_dalek::Signature::from_slice(&sig)
        .map_err(|_| "Update-Signatur ungültig".to_string())?;
    key.verify_strict(exe, &sig)
        .map_err(|_| "Update-Signatur passt nicht zur heruntergeladenen exe".to_string())
}

/// Prüft GitHub auf eine neuere Version und lädt die exe nach `<data>/update`.
/// `Ok((version, notes))` = Update bereit · `Err("")` = alles aktuell · `Err(text)` = Fehler.
pub fn check_and_stage(data: &Path) -> Result<(String, String), String> {
    let body = http_get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))?;
    let v: serde_json::Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    if tag.is_empty() || !is_newer(&tag, env!("CARGO_PKG_VERSION")) {
        return Err(String::new());
    }
    let notes = v["body"].as_str().unwrap_or("").to_string();
    let asset_url = |name: &str| {
        v["assets"]
            .as_array()
            .and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(name)))
            .and_then(|x| x["browser_download_url"].as_str())
            .map(str::to_string)
    };
    let url = asset_url(ASSET).ok_or("Kein exe-Asset im Release")?;
    let exe = http_get(&url)?;
    if exe.len() < 1_000_000 || !exe.starts_with(b"MZ") {
        return Err("Heruntergeladene Datei ist keine exe".into());
    }
    let sig_url = asset_url(SIG_ASSET).ok_or("Release ohne Signatur – Update abgelehnt")?;
    let sig = http_get(&sig_url)?;
    verify_exe(&exe, &sig, &release_key()?)?;
    let dir = data.join("update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("glassea.exe.new");
    std::fs::write(&tmp, &exe).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(ASSET)).map_err(|e| e.to_string())?;
    let _ = std::fs::write(dir.join("version.txt"), &tag);
    Ok((tag, notes))
}

fn staged(data: &Path) -> Option<PathBuf> {
    let p = data.join("update").join(ASSET);
    p.exists().then_some(p)
}

/// Ersetzt die laufende exe durch das gestagte Update. Windows erlaubt das Umbenennen
/// der laufenden Datei; danach kann die neue exe an den alten Platz kopiert werden.
pub fn apply(exe: &Path, data: &Path) -> Result<(), String> {
    if exe.parent().map(|p| p.to_string_lossy().contains("\\target\\")).unwrap_or(false) {
        return Err("Entwicklungs-Build: Update wird nicht installiert".into());
    }
    let Some(staged) = staged(data) else { return Err("Kein Update heruntergeladen".into()) };
    let old = exe.with_file_name("glassea.old.exe");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("Umbenennen fehlgeschlagen: {e}"))?;
    if let Err(e) = std::fs::copy(&staged, exe) {
        let _ = std::fs::rename(&old, exe); // Rollback
        return Err(format!("Kopieren fehlgeschlagen: {e}"));
    }
    let _ = std::fs::remove_file(&staged);
    let _ = std::fs::remove_file(data.join("update").join("version.txt"));
    Ok(())
}

/// Beim Beenden: gestagtes Update still installieren (ohne Neustart).
pub fn apply_at_exit(data: &Path) {
    if staged(data).is_none() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = apply(&exe, data);
    }
}

/// Sofort installieren und neu starten.
pub fn apply_now(data: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    apply(&exe, data)?;
    crate::hidden(std::process::Command::new(&exe)).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// Alte exe vom letzten Update entfernen (läuft beim nächsten Start).
/// `true`, wenn tatsächlich gerade ein Update installiert wurde.
pub fn take_old() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let old = exe.with_file_name("glassea.old.exe");
    let had = old.exists();
    let _ = std::fs::remove_file(&old);
    had
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn version_compare() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        assert!(!is_newer("1.0.0-rc.1", "1.0.0"));
        assert!(is_newer("1.0.0", "1.0.0-rc.1"));
    }

    #[test]
    fn apply_replaces_exe_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("glassea-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("update")).unwrap();
        let exe = dir.join("glassea.exe");
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(dir.join("update").join("glassea.exe"), b"new-exe").unwrap();
        super::apply(&exe, &dir).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new-exe");
        assert!(!dir.join("update").join("glassea.exe").exists());
        assert!(dir.join("glassea.old.exe").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn changelog_section_parsed() {
        let sec = super::changelog_for("0.2.0");
        assert!(sec.contains("Self-update"), "Abschnitt 0.2.0: {sec}");
        assert!(!sec.contains("## [0.1.0]"), "endet vor der nächsten Version");
    }

    #[test]
    fn exe_signatur_geprueft() {
        use base64::Engine;
        use ed25519_dalek::Signer;
        let key = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
        let vk = key.verifying_key();
        let exe = b"MZ-test-exe";
        let sig = base64::engine::general_purpose::STANDARD.encode(key.sign(exe).to_bytes());
        assert!(super::verify_exe(exe, sig.as_bytes(), &vk).is_ok());
        assert!(super::verify_exe(b"MZ-manipuliert", sig.as_bytes(), &vk).is_err());
        assert!(super::verify_exe(exe, b"kein base64!", &vk).is_err());
    }

    #[test]
    fn eingebetteter_schluessel_ist_gueltig() {
        assert!(super::release_key().is_ok());
    }

    #[test]
    fn echte_release_signatur_verifiziert() {
        // Mit dem Release-Schlüssel via `openssl pkeyutl -sign -rawin` signiert:
        // beweist, dass die CI-Signatur zur eingebetteten Prüfung passt. Bei
        // Schlüssel-Wechsel neu signieren.
        let sig = "xslh6JBHe88eEDN+t7zzxRHlf9gl+InlHjEiwAFxsqZ3lI1bbD7VW8bE0Pyr+zHy/aw5NLW+TPftO3EhXom9Dw==";
        let key = super::release_key().unwrap();
        assert!(super::verify_exe(b"glassea-release-fixture", sig.as_bytes(), &key).is_ok());
    }
}
