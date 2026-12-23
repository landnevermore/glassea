//! Firefox-Import (Lesezeichen + Verlauf) aus places.sqlite und Glassea-Startseite.
use rusqlite::Connection;
use std::path::{Path, PathBuf};

pub struct FirefoxData {
    pub history: Vec<(String, String)>,
    pub popular: Vec<(String, String)>, // am meisten besuchte Seiten
}

/// Neuestes Firefox-Profil (nach places.sqlite-mtime). Wird von Lesezeichen- und Passwort-Import geteilt.
pub fn profile_dir() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    let root = PathBuf::from(appdata).join("Mozilla").join("Firefox").join("Profiles");
    std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("places.sqlite").is_file())
        .max_by_key(|p| {
            std::fs::metadata(p.join("places.sqlite"))
                .and_then(|m| m.modified())
                .ok()
        })
}

fn rows(conn: &Connection, sql: &str) -> Vec<(String, String)> {
    let Ok(mut stmt) = conn.prepare(sql) else { return vec![] };
    let Ok(mapped) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) else {
        return vec![];
    };
    mapped.flatten().collect()
}

/// Liest das zuletzt benutzte Firefox-Profil. Firefox lockt die DB im Betrieb,
/// darum wird auf einer Kopie (inkl. WAL) gearbeitet.
pub fn import(profile: &Path) -> Option<FirefoxData> {
    with_places(profile, |conn| {
        Some(FirefoxData {
            history: rows(conn, "SELECT COALESCE(NULLIF(title, ''), url), url FROM moz_places \
                 WHERE visit_count > 0 AND url LIKE 'http%' ORDER BY last_visit_date DESC LIMIT 100"),
            popular: rows(conn, "SELECT COALESCE(NULLIF(title, ''), url), url FROM moz_places \
                 WHERE visit_count > 1 AND url LIKE 'http%' ORDER BY visit_count DESC LIMIT 24"),
        })
    })
}

/// Arbeitet auf einer Kopie von places.sqlite (Firefox lockt die DB im Betrieb).
fn with_places<T>(profile: &Path, f: impl FnOnce(&Connection) -> Option<T>) -> Option<T> {
    let src = profile.join("places.sqlite");
    let tmp = std::env::temp_dir().join("profox-ff-import");
    std::fs::create_dir_all(&tmp).ok()?;
    std::fs::copy(&src, tmp.join("places.sqlite")).ok()?;
    for ext in ["-wal", "-shm"] {
        let from = src.with_file_name(format!("places.sqlite{ext}"));
        if from.exists() {
            let _ = std::fs::copy(&from, tmp.join(format!("places.sqlite{ext}")));
        }
    }
    let conn = Connection::open(tmp.join("places.sqlite")).ok()?;
    let out = f(&conn);
    drop(conn);
    let _ = std::fs::remove_dir_all(&tmp);
    out
}

pub struct FfNode {
    pub title: String,
    pub url: Option<String>,
    pub children: Vec<FfNode>,
}

/// Lesezeichen-Ordnerbaum aus den Firefox-Wurzeln (Menü + Toolbar).
pub fn import_tree(profile: &Path) -> Vec<FfNode> {
    with_places(profile, |conn| {
        let mut stmt = conn
            .prepare(
                "SELECT b.id, b.parent, b.type, b.title, p.url FROM moz_bookmarks b \
                 LEFT JOIN moz_places p ON b.fk = p.id WHERE b.type IN (1, 2)",
            )
            .ok()?;
        let data: Vec<(i64, i64, String, Option<String>)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(4)?,
                ))
            })
            .ok()?
            .flatten()
            .collect();
        let mut meta: std::collections::HashMap<i64, (String, Option<String>)> = Default::default();
        let mut children: std::collections::HashMap<i64, Vec<i64>> = Default::default();
        for (id, parent, title, url) in data {
            children.entry(parent).or_default().push(id);
            meta.insert(id, (title, url));
        }
        fn build(
            id: i64,
            depth: usize,
            children: &std::collections::HashMap<i64, Vec<i64>>,
            meta: &std::collections::HashMap<i64, (String, Option<String>)>,
        ) -> FfNode {
            let (title, url) = meta.get(&id).cloned().unwrap_or_default();
            let kids = if depth < 8 {
                children
                    .get(&id)
                    .map(|c| c.iter().map(|x| build(*x, depth + 1, children, meta)).collect())
                    .unwrap_or_default()
            } else {
                vec![]
            };
            FfNode { title, url, children: kids }
        }
        let mut out = vec![];
        for root in [2i64, 3] {
            for c in children.get(&root).into_iter().flatten() {
                out.push(build(*c, 0, &children, &meta));
            }
        }
        Some(out)
    })
    .unwrap_or_default()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn hue(s: &str) -> u32 {
    s.bytes().fold(0u32, |h, b| (h * 31 + b as u32) % 360)
}

fn links(items: &[(String, String)], kind: &str, hot: &std::collections::HashSet<String>) -> String {
    items
        .iter()
        .map(|(title, url)| {
            let host = url.split("://").nth(1).unwrap_or(url);
            let host = host.split('/').next().unwrap_or(host);
            let letter = title.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
            let mark = if hot.contains(url) { " hot" } else { "" };
            // Favicon raten; der Buchstabe bleibt als Fallback, bis das Bild geladen ist.
            let fav = if url.starts_with("http") {
                format!("<img class=\"fav\" alt=\"\" loading=\"lazy\" decoding=\"async\" referrerpolicy=\"no-referrer\" \
                         src=\"https://{}/favicon.ico\" onload=\"this.parentElement.style.color='transparent'\" \
                         onerror=\"this.remove()\">", esc(host))
            } else {
                String::new()
            };
            // Bookmarklets (javascript:) und data:-URLs nicht verlinken – die Startseite hat window.ipc.
            let href_attr = if url.starts_with("https://") || url.starts_with("http://") {
                format!("href=\"{}\"", esc(url))
            } else {
                String::new()
            };
            format!(
                "<a class=\"tile{mark}\" data-f {href} title=\"{u}\" style=\"--h:{h}\" data-k=\"{kind}\">\
                 <span class=\"ava\">{l}{fav}</span><span class=\"meta\"><span class=\"ttl\">{t}</span>\
                 <span class=\"host\">{host}</span></span></a>",
                href = href_attr,
                u = esc(url),
                t = esc(title),
                l = esc(&letter),
                h = hue(title),
                host = esc(host),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

const TEMPLATE: &str = include_str!("../ui/start.html");

/// JSON für die Einbettung ins Startseiten-Script: `<` escapen, damit kein
/// `</script>` aus Nutzerdaten den Dokumentkontext verlassen kann.
pub fn cfg_json(cfg: &serde_json::Value) -> String {
    serde_json::to_string(cfg)
        .unwrap_or_else(|_| "{}".into())
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

pub fn start_page(
    local: &[(String, String)],
    data: Option<&FirefoxData>,
    _note: &str,
    accent: &str,
    cfg: &serde_json::Value,
) -> String {
    let (history, popular) = match data {
        Some(d) => (d.history.as_slice(), d.popular.as_slice()),
        None => (&[][..], &[][..]),
    };
    let hot: std::collections::HashSet<String> = popular.iter().map(|(_, u)| u.clone()).collect();
    // Apps = Lesezeichen + am meisten besuchte + zuletzt besuchte Seiten (nach URL dedupliziert).
    let mut apps: Vec<(String, String)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (title, url) in local.iter().chain(popular.iter()).chain(history.iter()) {
        if seen.insert(url.clone()) {
            apps.push((title.clone(), url.clone()));
        }
    }
    apps.truncate(24);
    TEMPLATE
        .replace("__THEME__", include_str!("../ui/theme.css"))
        .replace("__WIDGETS__", include_str!("../ui/widgets.js"))
        .replace("__DND__", include_str!("../ui/dnd.js"))
        .replace("{{ACCENT}}", accent)
        .replace("{{START_CFG}}", &cfg_json(cfg))
        .replace("{{APP_COUNT}}", &apps.len().to_string())
        .replace("{{APPS}}", &links(&apps, "App", &hot))
}
