//! Bitwarden-Autofill v0 über die Bitwarden-CLI (`bw`).
//!
//! Es gibt keinen Extension-API-Zugriff auf fremde Vaults, deshalb laufen Status,
//! Entsperren und Liste als Kindprozesse. Der Session-Key lebt ausschließlich im
//! Speicher dieses Prozesses (Zeroize beim Verwerfen) – nie in profile.json oder auf Platte.
//!
//! Hinweis zu `bw unlock`: Primär wird `bw unlock --raw` mit dem Master-Passwort auf stdin
//! versucht. Bitwarden CLI 2026.x akzeptiert gepiptes stdin ggf. nicht – dann fällt die
//! Funktion auf `bw unlock --raw --passwordenv GLASSEA_BW_MASTER` zurück, wobei das
//! Master-Passwort ausschließlich in der Umgebung des Kindprozesses gesetzt wird.
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zeroize::Zeroize;

pub const DEFAULT_BIN: &str = "bw";
pub const TIMEOUT: Duration = Duration::from_secs(10);
pub const PASSWORD_ENV: &str = "GLASSEA_BW_MASTER";
const MAX_OUTPUT: usize = 16 * 1024 * 1024;
const SESSION_MAX: usize = 4096;
const PATH_MAX: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Locked,
    Unlocked,
    Unauthenticated,
}

/// Session-Key von `bw unlock --raw`; wird beim Verwerfen überschrieben.
pub struct Session(String);

impl Session {
    pub fn new(key: impl Into<String>) -> Self {
        Session(key.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Login-Eintrag aus `bw list items`; das Passwort bleibt bis zum Füllen in Rust.
pub struct Item {
    pub name: String,
    pub username: String,
    pub password: String,
    pub uris: Vec<String>,
}

impl Drop for Item {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

/// Einstellung "bitwarden" (an/aus, Default aus) im Shell-Profil.
pub fn enabled(profile: &Value) -> bool {
    profile
        .get("settings")
        .and_then(|s| s.get("bitwarden"))
        .and_then(|v| v.as_str())
        == Some("1")
}

/// Optionaler Pfad zur `bw`-Binary (`settings.bitwarden_path`), sonst `bw` aus PATH.
pub fn binary(profile: &Value) -> String {
    profile
        .get("settings")
        .and_then(|s| s.get("bitwarden_path"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().trim_matches('"').trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_BIN)
        .to_string()
}

/// Validiert den optionalen CLI-Pfad: max. 1024 Zeichen, keine Steuerzeichen,
/// keine cmd.exe-Metazeichen (docs/SAFETY.md: „Kein cmd.exe für Fremd-Strings").
pub fn validate_binary_path(path: &str) -> Result<(), String> {
    let p = path.trim().trim_matches('"');
    if p.is_empty() {
        return Ok(());
    }
    if p.len() > PATH_MAX {
        return Err("Ungültiger Pfad zur Bitwarden CLI (max. 1024 Zeichen).".to_string());
    }
    if p.chars().any(|c| c.is_control()) {
        return Err("Ungültiger Pfad zur Bitwarden CLI (keine Steuerzeichen).".to_string());
    }
    if p.chars().any(|c| matches!(c, '&' | '|' | '<' | '>' | '^' | '%' | '!' | '"' | '\'' | '`' | '$' | ';')) {
        return Err("Ungültiger Pfad zur Bitwarden CLI (enthält cmd-Metazeichen).".to_string());
    }
    Ok(())
}

/// Status-JSON von `bw status` auswerten (reine Funktion).
pub fn parse_status(json: &str) -> Result<Status, String> {
    let v: Value = serde_json::from_str(json.trim_start_matches('\u{feff}'))
        .map_err(|_| "Ungültige Ausgabe von bw status".to_string())?;
    let s = v.get("status").and_then(|x| x.as_str()).unwrap_or("");
    match s.to_ascii_lowercase().as_str() {
        "locked" => Ok(Status::Locked),
        "unlocked" => Ok(Status::Unlocked),
        "unauthenticated" => Ok(Status::Unauthenticated),
        _ => Err("Unbekannter Bitwarden-Status".to_string()),
    }
}

fn normalize_host(raw: &str) -> Option<String> {
    let h = raw.trim().trim_end_matches('.').to_ascii_lowercase();
    let h = h.strip_prefix("www.").unwrap_or(&h).to_string();
    if h.is_empty()
        || h.len() > 253
        || !h.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return None;
    }
    Some(h)
}

/// Strikte ASCII-DNS-Prüfung für den Suchbegriff (kein cmd.exe-Metazeichen möglich).
pub fn valid_host(host: &str) -> bool {
    normalize_host(host).is_some()
}

/// (Schema, Host ohne `www.`, Port oder Default) einer http(s)-URL/URI (reine Funktion).
fn parse_url_parts(url: &str) -> Option<(Option<String>, String, Option<u16>)> {
    let u = url.trim();
    if u.is_empty() {
        return None;
    }
    let (scheme, rest) = match u.split_once("://") {
        Some((s, rest)) => {
            let s = s.to_ascii_lowercase();
            if !matches!(s.as_str(), "http" | "https") {
                return None;
            }
            (Some(s), rest)
        }
        None => {
            if u.contains(':') || u.contains(char::is_whitespace) {
                return None;
            }
            (None, u)
        }
    };
    let auth = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    if auth.is_empty() {
        return None;
    }
    let (raw_host, port_str) = if let Some(v6) = auth.strip_prefix('[') {
        match v6.split_once(']') {
            Some((h, tail)) => (format!("[{h}]"), tail.trim_start_matches(':')),
            None => return None,
        }
    } else {
        match auth.rsplit_once(':') {
            Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h.to_string(), p),
            Some(_) => return None,
            None => (auth.to_string(), ""),
        }
    };
    let host = normalize_host(&raw_host)?;
    let port = match scheme.as_deref() {
        Some("http") => Some(if port_str.is_empty() { 80 } else { port_str.parse::<u16>().ok()? }),
        Some("https") => Some(if port_str.is_empty() { 443 } else { port_str.parse::<u16>().ok()? }),
        _ => if port_str.is_empty() { None } else { Some(port_str.parse::<u16>().ok()?) },
    };
    Some((scheme, host, port))
}

/// Host aus einer URL oder URI (reine Funktion): ohne Schema, Port, Pfad, `www.`.
pub fn host_from_url(url: &str) -> String {
    parse_url_parts(url).map(|(_, h, _)| h).unwrap_or_default()
}

/// Passt eine Vault-URI zum Seiten-Host? (exakt oder Subdomäne in beide Richtungen)
pub fn host_matches(uri: &str, host: &str) -> bool {
    let Some((_, h, _)) = parse_url_parts(uri) else { return false };
    let Some(target) = normalize_host(host) else { return false };
    h == target
        || h.ends_with(&format!(".{target}"))
        || target.ends_with(&format!(".{h}"))
}

/// Suchbegriff für `bw list items --search`: Domain ohne `www.`.
pub fn search_term(host: &str) -> &str {
    let h = host.trim();
    h.strip_prefix("www.").unwrap_or(h)
}

/// JSON-Liste von `bw list items` in Login-Einträge umwandeln (reine Funktion).
/// Nicht-Login-Einträge (Notiz, Karte, Identität) werden übersprungen; Passwort-
/// Kopien im JSON-Value werden anschließend genullt.
pub fn parse_items(json: &str) -> Result<Vec<Item>, String> {
    let mut v: Value = serde_json::from_str(json.trim_start_matches('\u{feff}'))
        .map_err(|_| "Ungültige Ausgabe von bw list items".to_string())?;
    let res = extract_items(&v);
    zeroize_json_passwords(&mut v);
    res
}

fn zeroize_json_passwords(v: &mut Value) {
    let Some(arr) = v.as_array_mut() else { return };
    for it in arr {
        if let Some(login) = it.get_mut("login") {
            if let Some(Value::String(s)) = login.get_mut("password") {
                s.zeroize();
            }
        }
    }
}

fn extract_items(v: &Value) -> Result<Vec<Item>, String> {
    let arr = v
        .as_array()
        .ok_or_else(|| "Ungültige Ausgabe von bw list items".to_string())?;
    let text = |v: Option<&Value>| v.and_then(|x| x.as_str()).unwrap_or("").to_string();
    let mut out = Vec::new();
    for it in arr {
        if it.get("type").and_then(|t| t.as_u64()) != Some(1) {
            continue;
        }
        let Some(login) = it.get("login") else { continue };
        let mut uris = Vec::new();
        if let Some(list) = login.get("uris").and_then(|u| u.as_array()) {
            for u in list {
                if let Some(uri) = u.get("uri").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                    uris.push(uri.to_string());
                }
            }
        }
        if let Some(uri) = login.get("uri").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
            uris.push(uri.to_string());
        }
        out.push(Item {
            name: text(it.get("name")),
            username: text(login.get("username")),
            password: text(login.get("password")),
            uris,
        });
    }
    Ok(out)
}

/// Passt eine Vault-URI exakt zu Schema/Host/Port der Seite?
/// HTTP-Seiten bekommen nie HTTPS-Zugangsdaten (und umgekehrt).
fn uri_matches(uri: &str, pscheme: &str, phost: &str, pport: Option<u16>) -> bool {
    if !host_matches(uri, phost) {
        return false;
    }
    let Some((ischeme, _ihost, iport)) = parse_url_parts(uri) else { return false };
    match ischeme {
        Some(s) => s == pscheme && iport == pport,
        None => {
            // URI ohne Schema (z. B. "example.com/login") nur für HTTPS annehmen.
            if pscheme != "https" {
                return false;
            }
            match iport {
                Some(ip) => Some(ip) == pport,
                None => true,
            }
        }
    }
}

/// Auswahl auf Einträge filtern, deren URI zu Origin (Schema/Host/Port) der Seite passt.
/// Ein leerer/ungültiger Host oder reines Host-Argument (Tests) gilt als HTTPS.
pub fn filter_items(items: Vec<Item>, origin_or_host: &str) -> Vec<Item> {
    let (pscheme, phost, pport) = match origin_or_host.split_once("://") {
        Some(_) => match parse_url_parts(origin_or_host) {
            Some((Some(s), h, p)) => (s, h, p),
            _ => return Vec::new(),
        },
        None => match normalize_host(origin_or_host) {
            Some(h) => ("https".to_string(), h, Some(443)),
            None => return Vec::new(),
        },
    };
    items
        .into_iter()
        .filter(|it| it.uris.iter().any(|u| uri_matches(u, &pscheme, &phost, pport)))
        .collect()
}

/// Ausgabe von `bw unlock --raw` als Session-Key prüfen (reine Funktion).
/// Bitwarden-Zeichensatz (Base64 + `-`/`_`), max. 4096 Zeichen.
pub fn parse_session(out: &str) -> Result<Session, String> {
    let key = out.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if key.is_empty() || key.len() > SESSION_MAX {
        return Err("Bitwarden hat keinen gültigen Session-Key geliefert".to_string());
    }
    if !key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_'))
    {
        return Err("Bitwarden hat einen ungültigen Session-Key geliefert".to_string());
    }
    Ok(Session::new(key.to_string()))
}

/// Kommando-Ausführung abstrahiert, damit Ablauf/Argumente ohne echte `bw`-Installation testbar sind.
pub trait CommandRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        stdin: Option<&str>,
        env: Option<(&str, &str)>,
    ) -> Result<String, String>;
}

pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        stdin: Option<&str>,
        env: Option<(&str, &str)>,
    ) -> Result<String, String> {
        run_command(program, args, stdin, env, TIMEOUT)
    }
}

pub fn status_with(bin: &str, r: &dyn CommandRunner) -> Result<Status, String> {
    parse_status(&r.run(bin, &["status"], None, None)?)
}

fn should_try_passwordenv(err: &str) -> bool {
    let e = err.to_ascii_lowercase();
    !(e.contains("invalid master password")
        || e.contains("incorrect master password")
        || e.contains("nicht verfügbar")
        || e.contains("nicht gefunden"))
}

fn unlock_passwordenv(bin: &str, master: &str, r: &dyn CommandRunner) -> Result<Session, String> {
    let mut out = r.run(
        bin,
        &["unlock", "--raw", "--passwordenv", PASSWORD_ENV],
        None,
        Some((PASSWORD_ENV, master)),
    )?;
    let res = parse_session(&out);
    out.zeroize();
    res
}

pub fn unlock_with(bin: &str, master: &str, r: &dyn CommandRunner) -> Result<Session, String> {
    match r.run(bin, &["unlock", "--raw"], Some(master), None) {
        Ok(mut out) => {
            let parsed = parse_session(&out);
            out.zeroize();
            match parsed {
                Ok(s) => Ok(s),
                // CLI hat stdin ignoriert und nichts/ungültiges geliefert → Fallback.
                Err(_) => unlock_passwordenv(bin, master, r),
            }
        }
        Err(e) if should_try_passwordenv(&e) => unlock_passwordenv(bin, master, r),
        Err(e) => Err(e),
    }
}

/// `bw list items --search <host>`; die Session geht ausschließlich über `BW_SESSION`
/// in die Umgebung des Kindprozesses (nicht als argv).
pub fn list_with(
    bin: &str,
    host: &str,
    session: Option<&Session>,
    r: &dyn CommandRunner,
) -> Result<Vec<Item>, String> {
    let term = search_term(host);
    if term.is_empty() {
        return Ok(Vec::new());
    }
    if !valid_host(term) {
        return Err("Ungültiger Host für Bitwarden-Suche".to_string());
    }
    let args = ["list", "items", "--search", term];
    let env = session.map(|s| ("BW_SESSION", s.as_str()));
    let mut out = r.run(bin, &args, None, env)?;
    let res = parse_items(&out).map(|items| filter_items(items, host));
    out.zeroize();
    res
}

pub fn lock_with(bin: &str, session: Option<&Session>, r: &dyn CommandRunner) -> Result<(), String> {
    let env = session.map(|s| ("BW_SESSION", s.as_str()));
    r.run(bin, &["lock"], None, env).map(|_| ())
}

/// Entsperren und direkt die Einträge für den Host laden. Ein Listenfehler verwirft den
/// erfolgreichen Unlock nicht (Session bleibt nutzbar).
pub fn unlock_and_list_with(
    bin: &str,
    master: &str,
    host: &str,
    r: &dyn CommandRunner,
) -> Result<(Session, Result<Vec<Item>, String>), String> {
    let session = unlock_with(bin, master, r)?;
    let items = list_with(bin, host, Some(&session), r);
    Ok((session, items))
}

fn output_too_large() -> String {
    format!("Bitwarden CLI: Ausgabe größer als {} MiB", MAX_OUTPUT / (1024 * 1024))
}

fn timeout_error(timeout: Duration) -> String {
    if timeout.as_secs() >= 1 {
        format!("Zeitüberschreitung nach {} s", timeout.as_secs())
    } else {
        format!("Zeitüberschreitung nach {} ms", timeout.as_millis())
    }
}

/// Kindprozess mit Timeout, ohne Konsolenfenster; gibt stdout zurück.
/// Fehlertexte enthalten nie stdin (Master-Passwort) oder stdout-Secrets.
pub fn run_command(
    program: &str,
    args: &[&str],
    stdin: Option<&str>,
    env: Option<(&str, &str)>,
    timeout: Duration,
) -> Result<String, String> {
    let exe = resolve_program(program)?;
    let mut cmd = match &exe {
        Program::Direct(p) => {
            let mut c = std::process::Command::new(p);
            c.args(args);
            c
        }
        Program::Node { node, script } => {
            let mut c = std::process::Command::new(node);
            c.arg(script).args(args);
            c
        }
        Program::CmdShim(p) => {
            let mut line = cmd_quote(p);
            for a in args {
                line.push(' ');
                line.push_str(&cmd_quote(a));
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let mut c = std::process::Command::new("cmd.exe");
                // Eine einzige rohe Kommandozeile: cmd /S /C "…" (Quote-Zeichen nicht von
                // Rusts MSVCRT-Quoting kaputt machen lassen).
                c.raw_arg(format!("/D /V:OFF /S /C \"{line}\""));
                c
            }
            #[cfg(not(windows))]
            {
                let mut c = std::process::Command::new("cmd.exe");
                c.args(["/D", "/V:OFF", "/S", "/C", &line]);
                c
            }
        }
    };
    if let Some((k, v)) = env {
        cmd.env(k, v);
    }
    cmd.stdin(if stdin.is_some() {
        std::process::Stdio::piped()
    } else {
        std::process::Stdio::null()
    })
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::piped());
    let mut cmd = crate::hidden(cmd);
    let mut child = cmd
        .spawn()
        .map_err(|_| format!("Bitwarden CLI nicht verfügbar: {program}"))?;
    // Reader-Threads zuerst starten, damit das Schreiben auf stdin nicht an vollen Pipes hängt.
    let overflow = Arc::new(AtomicBool::new(false));
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();
    let out_overflow = overflow.clone();
    let out_thread = std::thread::spawn(move || read_limited(out_pipe, out_overflow));
    let err_overflow = overflow.clone();
    let err_thread = std::thread::spawn(move || read_limited(err_pipe, err_overflow));
    if let Some(input) = stdin {
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(input.as_bytes());
            let _ = pipe.write_all(b"\n");
            // pipe fällt hier und schließt stdin (EOF für bw).
        }
    }
    let deadline = Instant::now() + timeout;
    let status = loop {
        if overflow.load(Ordering::Relaxed) {
            kill_process(&mut child);
            let _ = out_thread.join();
            let _ = err_thread.join();
            return Err(output_too_large());
        }
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(_) => {
                kill_process(&mut child);
                let _ = out_thread.join();
                let _ = err_thread.join();
                return Err("Bitwarden CLI: Prozessfehler".to_string());
            }
        }
        if Instant::now() >= deadline {
            kill_process(&mut child);
            let _ = out_thread.join();
            let _ = err_thread.join();
            return Err(timeout_error(timeout));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let out_res = out_thread
        .join()
        .unwrap_or_else(|_| Err("Bitwarden CLI: Lesefehler".to_string()));
    let err_res = err_thread
        .join()
        .unwrap_or_else(|_| Err("Bitwarden CLI: Lesefehler".to_string()));
    if overflow.load(Ordering::Relaxed) {
        return Err(output_too_large());
    }
    let mut stdout = out_res?;
    let mut stderr = err_res?;
    if !status.success() {
        let msg = stderr
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("")
            .to_string();
        stdout.zeroize();
        stderr.zeroize();
        if !msg.is_empty() {
            return Err(msg);
        }
        return Err(format!(
            "Bitwarden CLI endete mit Code {}",
            status.code().unwrap_or(-1)
        ));
    }
    Ok(stdout)
}

fn kill_process(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        // Auch npm-Shim-Kinder (cmd.exe -> node) beenden, sonst hängen die Pipes.
        let _ = crate::hidden(std::process::Command::new("taskkill"))
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn read_limited<R: Read>(pipe: Option<R>, overflow: Arc<AtomicBool>) -> Result<String, String> {
    let Some(mut pipe) = pipe else { return Ok(String::new()) };
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() + n > MAX_OUTPUT {
                    buf.zeroize();
                    chunk.zeroize();
                    overflow.store(true, Ordering::Relaxed);
                    return Err(output_too_large());
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Err(e) => {
                buf.zeroize();
                chunk.zeroize();
                return Err(format!("Bitwarden CLI: Lesefehler: {e}"));
            }
        }
    }
    chunk.zeroize();
    let s = String::from_utf8_lossy(&buf).to_string();
    buf.zeroize();
    Ok(s)
}

enum Program {
    Direct(String),
    Node { node: String, script: String },
    CmdShim(String),
}

fn resolve_program(program: &str) -> Result<Program, String> {
    let p = program.trim().trim_matches('"');
    if p.is_empty() {
        return Err("Bitwarden CLI nicht verfügbar: leerer Pfad".to_string());
    }
    if p.contains('\\') || p.contains('/') {
        let path = Path::new(p);
        if path.is_file() && path.extension().is_some() {
            return Ok(wrap_program(path));
        }
        if let Some(parent) = path.parent() {
            let parent = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if let Some(cand) = candidates_in_dir(parent, name).into_iter().next() {
                return Ok(wrap_program(&cand));
            }
        }
        return Err(format!("Bitwarden CLI nicht verfügbar: {p}"));
    }
    let dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    for dir in dirs {
        if let Some(cand) = candidates_in_dir(&dir, p).into_iter().next() {
            return Ok(wrap_program(&cand));
        }
    }
    Err(format!("Bitwarden CLI nicht verfügbar: {p}"))
}

fn candidates_in_dir(dir: &Path, name: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if name.is_empty() {
        return out;
    }
    if Path::new(name).extension().is_some() {
        let cand = dir.join(name);
        if cand.is_file() {
            out.push(cand);
        }
        return out;
    }
    #[cfg(windows)]
    {
        // .exe zuerst, dann .cmd/.bat, extensionlose Dateien (npm-Shim) nur als letzter Fallback.
        for suffix in [".exe", ".cmd", ".bat", ""] {
            let cand = dir.join(format!("{name}{suffix}"));
            if cand.is_file() {
                out.push(cand);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let cand = dir.join(name);
        if cand.is_file() {
            out.push(cand);
        }
        let cand = dir.join(format!("{name}.exe"));
        if cand.is_file() {
            out.push(cand);
        }
    }
    out
}

fn wrap_program(path: &Path) -> Program {
    #[cfg(windows)]
    {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "cmd" || ext == "bat" {
            // npm-Shim (.cmd) auf `node <script>` auflösen, um cmd.exe ganz zu vermeiden.
            if let Some(prog) = resolve_npm_shim(path) {
                return prog;
            }
            return Program::CmdShim(path.to_string_lossy().to_string());
        }
    }
    Program::Direct(path.to_string_lossy().to_string())
}

#[cfg(windows)]
fn find_node(shim_dir: &Path) -> Option<String> {
    let local = shim_dir.join("node.exe");
    if local.is_file() {
        return Some(local.to_string_lossy().to_string());
    }
    let dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    for dir in dirs {
        let c = dir.join("node.exe");
        if c.is_file() {
            return Some(c.to_string_lossy().to_string());
        }
    }
    None
}

/// Erkennt den typischen npm-Shim (`.cmd`/`.bat`), der mit `%dp0%\node_modules\...\bw.js`
/// `node` startet, und liefert stattdessen direkt `node <script>`.
#[cfg(windows)]
fn resolve_npm_shim(path: &Path) -> Option<Program> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 64 * 1024 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes).to_string();
    let dir = path.parent()?;
    let dir_s = dir.to_string_lossy().replace('/', "\\");
    for tok in text.split('"') {
        if !tok.to_ascii_lowercase().ends_with(".js") {
            continue;
        }
        let mut t = tok.trim().to_string();
        let low = t.to_ascii_lowercase();
        for marker in ["%~dp0", "%dp0%"] {
            if let Some(pos) = low.find(marker) {
                let after = &t[pos + marker.len()..];
                let sep = if after.starts_with('\\') || after.starts_with('/') || dir_s.ends_with('\\') {
                    ""
                } else {
                    "\\"
                };
                t = format!("{}{}{}{}", &t[..pos], dir_s, sep, after);
                break;
            }
        }
        let script = PathBuf::from(t.replace('/', "\\"));
        if script.is_file() {
            if let Some(node) = find_node(dir) {
                return Some(Program::Node {
                    node,
                    script: script.to_string_lossy().to_string(),
                });
            }
        }
    }
    None
}

/// Quoting für `cmd.exe /C`: Leerzeichen/Metazeichen in Anführungszeichen; `"` wird
/// verdoppelt, `%` ist durch die Validierung der Eingaben (Pfad, DNS-Host, Session)
/// ausgeschlossen.
fn cmd_quote(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string();
    }
    if arg.contains('"') || arg.contains('\r') || arg.contains('\n') {
        return format!("\"{}\"", arg.replace('"', "\"\""));
    }
    if arg
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '&' | '|' | '<' | '>' | '^' | '(' | ')' | '%' | '!'))
    {
        format!("\"{arg}\"")
    } else {
        arg.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct MockRunner {
        calls: RefCell<Vec<(String, Vec<String>, Option<String>, Option<(String, String)>)>>,
        responses: RefCell<Vec<Result<String, String>>>,
    }

    impl MockRunner {
        fn new(responses: Vec<Result<String, String>>) -> Self {
            MockRunner {
                calls: RefCell::new(Vec::new()),
                responses: RefCell::new(responses),
            }
        }
    }

    impl CommandRunner for MockRunner {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            stdin: Option<&str>,
            env: Option<(&str, &str)>,
        ) -> Result<String, String> {
            self.calls.borrow_mut().push((
                program.to_string(),
                args.iter().map(|s| s.to_string()).collect(),
                stdin.map(str::to_string),
                env.map(|(k, v)| (k.to_string(), v.to_string())),
            ));
            let mut r = self.responses.borrow_mut();
            if r.is_empty() {
                return Err("keine Antwort".into());
            }
            r.remove(0)
        }
    }

    #[test]
    fn status_parsing() {
        assert_eq!(parse_status(r#"{"status":"locked"}"#).unwrap(), Status::Locked);
        assert_eq!(parse_status(r#"{"status":"unlocked"}"#).unwrap(), Status::Unlocked);
        assert_eq!(parse_status(r#"{"status":"unauthenticated"}"#).unwrap(), Status::Unauthenticated);
        assert!(parse_status("kein json").is_err());
        assert!(parse_status(r#"{"status":"other"}"#).is_err());
        assert!(parse_status("{}").is_err());
    }

    #[test]
    fn settings_reading_and_path_validation() {
        let on = serde_json::json!({"settings": {"bitwarden": "1", "bitwarden_path": " C:\\Tools\\bw.exe "}});
        assert!(enabled(&on));
        assert_eq!(binary(&on), "C:\\Tools\\bw.exe");
        let off = serde_json::json!({"settings": {"bitwarden": "0"}});
        assert!(!enabled(&off));
        assert_eq!(binary(&off), "bw");
        let default = serde_json::json!({});
        assert!(!enabled(&default));
        assert_eq!(binary(&default), "bw");
        let quoted = serde_json::json!({"settings": {"bitwarden_path": "\"C:\\Program Files\\bw.exe\""}});
        assert_eq!(binary(&quoted), "C:\\Program Files\\bw.exe");
        assert!(validate_binary_path("C:\\Program Files (x86)\\Bitwarden CLI\\bw.exe").is_ok());
        assert!(validate_binary_path("").is_ok());
        assert!(validate_binary_path("C:\\Tools\\bw.exe & calc").is_err());
        assert!(validate_binary_path("C:\\Tools\\bw.exe|calc").is_err());
        assert!(validate_binary_path("C:\\Tools\\bw.exe%PATH%").is_err());
        assert!(validate_binary_path("C:\\Tools\\bw.exe\" & calc").is_err());
        assert!(validate_binary_path("C:\\Tools\\bw.exe\ncalc").is_err());
    }

    #[test]
    fn host_parsing_and_matching() {
        assert_eq!(host_from_url("https://www.Bank.de:8443/login?x=1"), "bank.de");
        assert_eq!(host_from_url("http://login.example.com/a"), "login.example.com");
        assert_eq!(host_from_url("https://user:pw@sub.example.org:443/"), "sub.example.org");
        assert_eq!(host_from_url("example.com/path"), "example.com");
        assert_eq!(host_from_url("about:blank"), "");
        assert_eq!(host_from_url("data:text/html,x"), "");
        assert_eq!(host_from_url("file:///C:/x.html"), "");
        assert_eq!(host_from_url("androidapp://com.example.app"), "");
        assert_eq!(host_from_url("https://example.com:notaport/"), "");
        assert_eq!(host_from_url("https://example.com&calc/"), "");
        assert!(valid_host("github.com"));
        assert!(valid_host("login.example.com"));
        assert!(!valid_host("example.com & calc"));
        assert!(!valid_host("example.com/path"));
        assert!(!valid_host(""));
        assert!(host_matches("https://example.com/login", "www.example.com"));
        assert!(host_matches("https://www.example.com", "example.com"));
        assert!(host_matches("https://login.example.com", "example.com"));
        assert!(!host_matches("https://evil-example.com", "example.com"));
        assert!(!host_matches("https://other.org", "example.com"));
        assert_eq!(search_term("www.example.com"), "example.com");
        assert_eq!(search_term("example.com"), "example.com");
    }

    const ITEMS: &str = r#"[
      {"id":"a1","name":"GitHub","type":1,"login":{"username":"alice","password":"geheim1",
        "uris":[{"uri":"https://github.com/login"}]}},
      {"id":"a2","name":"GitHub www","type":1,"login":{"username":"bob","password":"geheim2",
        "uris":[{"uri":"https://www.github.com/"},{"uri":"https://gist.github.com/"}]}},
      {"id":"a3","name":"Notiz","type":2,"notes":"kein Login"},
      {"id":"a4","name":"Andere Seite","type":1,"login":{"username":"carol","password":"geheim3",
        "uris":[{"uri":"https://example.org/"}]}},
      {"id":"a5","name":"Ohne URI","type":1,"login":{"username":"dave","password":"geheim4"}},
      {"id":"a6","name":"Nur HTTP","type":1,"login":{"username":"erin","password":"geheim5",
        "uris":[{"uri":"http://plain.example.com/login"}]}}
    ]"#;

    #[test]
    fn item_parsing_and_filtering() {
        let items = parse_items(ITEMS).unwrap();
        assert_eq!(items.len(), 5, "Karten/Notizen übersprungen");
        assert_eq!(items[0].name, "GitHub");
        assert_eq!(items[0].username, "alice");
        assert_eq!(items[0].password, "geheim1");
        assert_eq!(items[0].uris, vec!["https://github.com/login".to_string()]);

        let gh = filter_items(parse_items(ITEMS).unwrap(), "github.com");
        assert_eq!(gh.len(), 2);
        assert_eq!(gh[0].username, "alice");
        assert_eq!(gh[1].username, "bob");

        let gh = filter_items(parse_items(ITEMS).unwrap(), "https://github.com");
        assert_eq!(gh.len(), 2);
        let gh_port = filter_items(parse_items(ITEMS).unwrap(), "https://github.com:443");
        assert_eq!(gh_port.len(), 2);
        assert!(filter_items(parse_items(ITEMS).unwrap(), "https://github.com:8443").is_empty());
        assert!(
            filter_items(parse_items(ITEMS).unwrap(), "http://github.com").is_empty(),
            "http darf keine https-Credentials bekommen"
        );
        assert!(filter_items(parse_items(ITEMS).unwrap(), "https://plain.example.com").is_empty());
        let http = filter_items(parse_items(ITEMS).unwrap(), "http://plain.example.com");
        assert_eq!(http.len(), 1);
        assert_eq!(http[0].username, "erin");

        let org = filter_items(parse_items(ITEMS).unwrap(), "https://www.example.org");
        assert_eq!(org.len(), 1);
        assert_eq!(org[0].username, "carol");

        assert!(filter_items(parse_items(ITEMS).unwrap(), "").is_empty());
        assert!(filter_items(parse_items(ITEMS).unwrap(), "unknown.test").is_empty());
        assert!(parse_items("kein json").is_err());
        assert!(parse_items("{}").is_err());
    }

    #[test]
    fn session_parsing() {
        assert_eq!(parse_session("  KEY123  \n").unwrap().as_str(), "KEY123");
        assert_eq!(parse_session("abc+/_-==").unwrap().as_str(), "abc+/_-==");
        assert!(parse_session("").is_err());
        assert!(parse_session("   ").is_err());
        assert!(parse_session("a\nb").is_err());
        assert!(parse_session("KEY;calc").is_err());
        assert!(parse_session("KEY with space").is_err());
        assert!(parse_session(&"a".repeat(SESSION_MAX + 1)).is_err());
    }

    #[test]
    fn mock_runner_commands() {
        let r = MockRunner::new(vec![Ok(r#"{"status":"locked"}"#.into())]);
        assert_eq!(status_with("bw", &r).unwrap(), Status::Locked);
        assert_eq!(r.calls.borrow()[0].1, vec!["status"]);
        assert!(r.calls.borrow()[0].3.is_none());

        let r = MockRunner::new(vec![Ok("SESSIONKEY".into())]);
        let s = unlock_with("C:\\bw.exe", "master pw", &r).unwrap();
        assert_eq!(s.as_str(), "SESSIONKEY");
        {
            let calls = r.calls.borrow();
            assert_eq!(calls[0].0, "C:\\bw.exe");
            assert_eq!(calls[0].1, vec!["unlock", "--raw"]);
            assert_eq!(calls[0].2.as_deref(), Some("master pw"));
            assert!(calls[0].3.is_none());
        }

        let r = MockRunner::new(vec![Ok(ITEMS.into())]);
        let s = Session::new("KEY");
        let list = list_with("bw", "github.com", Some(&s), &r).unwrap();
        assert_eq!(list.len(), 2);
        {
            let calls = r.calls.borrow();
            assert_eq!(calls[0].1, vec!["list", "items", "--search", "github.com"]);
            assert!(
                !calls[0].1.iter().any(|a| a == "--session" || a == "KEY"),
                "Session-Key darf nicht in argv stehen"
            );
            assert_eq!(
                calls[0].3,
                Some(("BW_SESSION".to_string(), "KEY".to_string()))
            );
        }

        let r = MockRunner::new(vec![Ok(ITEMS.into())]);
        let list = list_with("bw", "github.com", None, &r).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(r.calls.borrow()[0].1, vec!["list", "items", "--search", "github.com"]);
        assert!(r.calls.borrow()[0].3.is_none());

        let r = MockRunner::new(vec![Ok("".into())]);
        lock_with("bw", Some(&s), &r).unwrap();
        assert_eq!(r.calls.borrow()[0].1, vec!["lock"]);
        assert_eq!(
            r.calls.borrow()[0].3,
            Some(("BW_SESSION".to_string(), "KEY".to_string()))
        );

        let r = MockRunner::new(vec![Ok("[]".into())]);
        assert!(list_with("bw", "example.com & calc", Some(&s), &r).is_err());
        assert!(r.calls.borrow().is_empty(), "ungültiger Host startet kein Kommando");
    }

    #[test]
    fn unlock_falls_back_to_passwordenv_when_stdin_is_ignored() {
        let r = MockRunner::new(vec![
            Err("Master password is required.".into()),
            Ok("KEY2".into()),
        ]);
        let s = unlock_with("bw", "master pw", &r).unwrap();
        assert_eq!(s.as_str(), "KEY2");
        let calls = r.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].1, vec!["unlock", "--raw"]);
        assert_eq!(calls[0].2.as_deref(), Some("master pw"));
        assert_eq!(
            calls[1].1,
            vec!["unlock", "--raw", "--passwordenv", PASSWORD_ENV]
        );
        assert!(calls[1].2.is_none());
        assert_eq!(
            calls[1].3,
            Some((PASSWORD_ENV.to_string(), "master pw".to_string()))
        );

        // Falsches Master-Passwort → kein zweiter Versuch
        let r = MockRunner::new(vec![Err("Invalid master password.".into())]);
        match unlock_with("bw", "falsch", &r) {
            Err(e) => assert_eq!(e, "Invalid master password."),
            Ok(_) => panic!("Fehler erwartet"),
        }
        assert_eq!(r.calls.borrow().len(), 1);
    }

    #[test]
    fn unlock_and_list_keeps_session_on_list_error() {
        let r = MockRunner::new(vec![Ok("KEY".into()), Err("Liste kaputt".into())]);
        let (s, items) = unlock_and_list_with("bw", "master", "example.com", &r).unwrap();
        assert_eq!(s.as_str(), "KEY");
        match items {
            Err(e) => assert_eq!(e, "Liste kaputt"),
            Ok(_) => panic!("Listenfehler erwartet"),
        }
    }

    #[test]
    fn missing_binary_is_reported() {
        let err = run_command("glassea-gibt-es-nicht-xyz", &["--version"], None, None, Duration::from_secs(1))
            .unwrap_err();
        assert!(err.contains("nicht verfügbar"), "{err}");
    }

    #[test]
    fn cmd_quote_quotes_spaces_and_metacharacters() {
        assert_eq!(cmd_quote("simple"), "simple");
        assert_eq!(cmd_quote("a b"), "\"a b\"");
        assert_eq!(cmd_quote("a&b"), "\"a&b\"");
        assert_eq!(cmd_quote(""), "\"\"");
    }

    #[test]
    fn read_limited_reports_max_output() {
        let data = std::io::repeat(b'x').take(MAX_OUTPUT as u64 + 1);
        let flag = Arc::new(AtomicBool::new(false));
        let err = read_limited(Some(data), flag.clone()).unwrap_err();
        assert!(err.contains("Ausgabe größer"), "{err}");
        assert!(flag.load(Ordering::Relaxed));

        let ok = std::io::Cursor::new(b"hallo".to_vec());
        let flag = Arc::new(AtomicBool::new(false));
        assert_eq!(read_limited(Some(ok), flag).unwrap(), "hallo");
    }

    #[cfg(windows)]
    #[test]
    fn resolve_program_prefers_exe_then_cmd_then_extensionless() {
        let dir = std::env::temp_dir().join(format!(
            "glassea-bw-resolve-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("bw");
        let cmd = dir.join("bw.cmd");
        let exe = dir.join("bw.exe");
        std::fs::write(&target, "").unwrap();
        std::fs::write(&cmd, "@echo off\r\n").unwrap();
        std::fs::write(&exe, "").unwrap();

        let p = target.to_string_lossy().to_string();
        match resolve_program(&p).unwrap() {
            Program::Direct(x) => assert!(x.to_ascii_lowercase().ends_with("bw.exe"), "{x}"),
            _ => panic!(".exe muss Vorrang haben"),
        }
        std::fs::remove_file(&exe).unwrap();
        match resolve_program(&p).unwrap() {
            Program::CmdShim(x) => assert!(x.to_ascii_lowercase().ends_with("bw.cmd"), "{x}"),
            _ => panic!(".cmd muss vor extensionloser Datei kommen"),
        }
        // npm-Shim: .cmd verweist auf node_modules\...\bw.js -> node <script> direkt
        let js_dir = dir.join("node_modules").join("@bitwarden").join("cli").join("build");
        std::fs::create_dir_all(&js_dir).unwrap();
        let js = js_dir.join("bw.js");
        std::fs::write(&js, "console.log('x');").unwrap();
        std::fs::write(dir.join("node.exe"), "").unwrap();
        std::fs::write(&cmd, "@ECHO off\r\n\"%dp0%\\node_modules\\@bitwarden\\cli\\build\\bw.js\" %*\r\n").unwrap();
        match resolve_program(&p).unwrap() {
            Program::Node { node, script } => {
                assert!(node.to_ascii_lowercase().ends_with("node.exe"), "{node}");
                assert!(script.to_ascii_lowercase().ends_with("bw.js"), "{script}");
            }
            _ => panic!("npm-Shim muss zu node <script> aufgelöst werden"),
        }
        std::fs::remove_file(&cmd).unwrap();
        match resolve_program(&p).unwrap() {
            Program::Direct(x) => assert!(x.ends_with("bw"), "{x}"),
            _ => panic!("extensionlose Datei nur als letzter Fallback"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn timeout_kills_child_process() {
        let t0 = Instant::now();
        let err = run_command(
            "cmd.exe",
            &["/C", "ping", "-n", "6", "127.0.0.1"],
            None,
            None,
            Duration::from_millis(300),
        )
        .unwrap_err();
        assert!(err.contains("Zeitüberschreitung"), "{err}");
        assert!(t0.elapsed() < Duration::from_secs(5), "Timeout muss den Prozess beenden");
    }
}
