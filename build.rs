fn main() {
    println!("cargo:rerun-if-changed=src/main.rs");
    println!("cargo:rerun-if-changed=ui/chrome.html");
    println!("cargo:rerun-if-changed=assets/glassea.ico");
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/glassea.ico");
        let v = env!("CARGO_PKG_VERSION");
        let parts: Vec<u64> = v.split('.').map(|p| p.parse().unwrap_or(0)).collect();
        let num = |i: usize| parts.get(i).copied().unwrap_or(0);
        let ver = (num(0) << 48) | (num(1) << 32) | (num(2) << 16);
        res.set_version_info(winres::VersionInfo::FILEVERSION, ver);
        res.set_version_info(winres::VersionInfo::PRODUCTVERSION, ver);
        res.set("FileVersion", v);
        res.set("ProductVersion", v);
        res.compile().expect("Icon-Ressource kompilieren");
    }
    js_syntax_check();
}

/// Eingebettete JS-Blöcke aus `src/main.rs` mit `node --check` prüfen, falls Node installiert ist.
/// Ein Syntaxfehler in CONTENT_JS würde sonst still die komplette Seite lahmlegen.
fn js_syntax_check() {
    if std::process::Command::new("node").arg("--version").output().is_err() {
        return; // kein Node -> Check überspringen
    }
    let Ok(src) = std::fs::read_to_string("src/main.rs") else { return };
    let marker = "const CONTENT_JS: &str = r#\"";
    let mut rest = src.as_str();
    while let Some(s) = rest.find(marker) {
        let body = &rest[s + marker.len()..];
        let Some(e) = body.find("\"#;") else { break };
        let js = body[..e].replace("__BG__", "#202020");
        let tmp = std::env::temp_dir().join("glassea-build-check.js");
        if std::fs::write(&tmp, js).is_err() {
            return;
        }
        if let Ok(out) = std::process::Command::new("node").arg("--check").arg(&tmp).output() {
            if !out.status.success() {
                panic!("JS-Syntaxfehler in CONTENT_JS: {}", String::from_utf8_lossy(&out.stderr));
            }
        }
        rest = &body[e..];
    }
}
