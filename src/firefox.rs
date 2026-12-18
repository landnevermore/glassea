//! Firefox-Import (Lesezeichen + Verlauf) aus places.sqlite und Glassea-Startseite.
use rusqlite::Connection;
use std::path::{Path, PathBuf};

pub struct FirefoxData {
    pub bookmarks: Vec<(String, String)>, // (Titel, URL)
    pub history: Vec<(String, String)>,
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
            bookmarks: rows(conn, "SELECT MIN(COALESCE(b.title, p.url)), p.url FROM moz_bookmarks b \
                 JOIN moz_places p ON b.fk = p.id WHERE b.type = 1 AND p.url NOT LIKE 'place:%' \
                 GROUP BY p.url ORDER BY 1 COLLATE NOCASE"),
            history: rows(conn, "SELECT COALESCE(NULLIF(title, ''), url), url FROM moz_places \
                 WHERE visit_count > 0 AND url LIKE 'http%' ORDER BY last_visit_date DESC LIMIT 100"),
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

fn links(items: &[(String, String)], kind: &str) -> String {
    items
        .iter()
        .map(|(title, url)| {
            let host = url.split("://").nth(1).unwrap_or(url);
            let host = host.split('/').next().unwrap_or(host);
            format!(
                "<a href=\"{u}\" title=\"{u}\" style=\"--h:{h}\" data-k=\"{kind}\">\
                 <span class=\"ttl\">{t}</span><span class=\"host\">{host}</span></a>",
                u = esc(url),
                t = esc(title),
                h = hue(title),
                host = esc(host),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

const TEMPLATE: &str = r#"<!doctype html>
<html lang="de">
<head>
<meta charset="utf-8">
<title>Glassea Start</title>
<style>
  :root { color-scheme: dark; --accent: {{ACCENT}};
    --bg: #1c1b22; --card: rgba(255, 255, 255, .05); --stroke: rgba(255, 255, 255, .08);
    --text: #fff; --sub: rgba(255, 255, 255, .6); }
  @media (prefers-color-scheme: light) {
    :root { --bg: #f3f3f3; --card: rgba(255, 255, 255, .72); --stroke: rgba(0, 0, 0, .07);
      --text: rgba(0, 0, 0, .9); --sub: rgba(0, 0, 0, .55); }
  }
  * { box-sizing: border-box; }
  body { margin: 0; min-height: 100vh; background: var(--bg); color: var(--text);
    font: 14px "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; }
  body::before { content: ''; position: fixed; inset: 0; pointer-events: none;
    background:
      radial-gradient(700px 340px at 50% -140px, color-mix(in srgb, var(--accent) 30%, transparent), transparent),
      radial-gradient(520px 320px at 85% 110%, color-mix(in srgb, var(--accent) 12%, transparent), transparent); }
  main { position: relative; max-width: 1080px; margin: 0 auto; padding: 64px 32px 48px; }
  h1 { margin: 0 0 8px; text-align: center; font-size: 38px; font-weight: 700; letter-spacing: 1px; }
  .pron { text-align: center; margin: 0 0 26px; color: var(--sub); font-size: 13px; letter-spacing: 1px; }
  h1 span { background: linear-gradient(90deg, var(--accent), #fa5d17);
    -webkit-background-clip: text; background-clip: text; color: transparent; }
  .searchwrap { position: relative; max-width: 680px; margin: 0 auto; }
  #q { width: 100%; padding: 15px 20px; font: 15px inherit; color: var(--text);
    background: color-mix(in srgb, var(--card) 80%, transparent); border: 1px solid var(--stroke);
    border-radius: 14px; outline: none; backdrop-filter: blur(24px);
    box-shadow: 0 10px 36px rgba(0, 0, 0, .28); transition: border-color .15s, box-shadow .15s; }
  #q:focus { border-color: var(--accent);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 25%, transparent), 0 10px 36px rgba(0, 0, 0, .28); }
  #sugg { position: absolute; left: 0; right: 0; top: calc(100% + 6px); display: none;
    background: var(--bg); border: 1px solid var(--stroke); border-radius: 10px; overflow: hidden;
    box-shadow: 0 16px 40px rgba(0, 0, 0, .4); z-index: 5; }
  #sugg.show { display: block; }
  #sugg a { display: flex; gap: 10px; align-items: center; padding: 9px 14px; text-decoration: none;
    color: var(--text); overflow: hidden; }
  #sugg a:hover, #sugg a.sel { background: color-mix(in srgb, var(--accent) 18%, transparent); }
  #sugg .k { font-size: 10px; text-transform: uppercase; color: var(--sub);
    border: 1px solid var(--stroke); border-radius: 4px; padding: 1px 5px; flex: none; }
  #sugg .t { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  h2 { display: flex; align-items: baseline; gap: 8px; font-size: 12px; text-transform: uppercase;
    letter-spacing: 1.5px; color: var(--sub); margin: 40px 0 12px; font-weight: 600; }
  h2 .count { color: var(--accent); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 10px; }
  .grid a { display: flex; flex-direction: column; gap: 3px; padding: 12px 14px; border-radius: 12px;
    text-decoration: none; color: var(--text); border: 1px solid var(--stroke); overflow: hidden;
    background: linear-gradient(135deg, hsl(var(--h) 60% 30% / .5), var(--card) 65%);
    transition: transform .12s, border-color .12s; }
  .grid a:hover { transform: translateY(-2px);
    border-color: color-mix(in srgb, var(--accent) 50%, var(--stroke)); }
  .grid a .ttl { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .grid a .host { font-size: 11px; color: var(--sub); white-space: nowrap; overflow: hidden;
    text-overflow: ellipsis; }
  @media (prefers-color-scheme: light) {
    .grid a { background: linear-gradient(135deg, hsl(var(--h) 70% 86% / .9), var(--card) 65%); }
  }
  details { margin-top: 12px; }
  summary { cursor: pointer; color: var(--sub); font-size: 12px; text-transform: uppercase;
    letter-spacing: 1.5px; font-weight: 600; }
  .hint { color: var(--sub); margin-top: 24px; }
  /* minimalistischer Scrollbar: erscheint erst bei Hover */
  ::-webkit-scrollbar { width: 10px; height: 10px; }
  ::-webkit-scrollbar-track { background: transparent; }
  ::-webkit-scrollbar-thumb { background-color: transparent; border-radius: 5px;
    border: 3px solid transparent; background-clip: content-box; }
  html:hover::-webkit-scrollbar-thumb { background-color: rgba(255, 255, 255, .2); }
  ::-webkit-scrollbar-thumb:hover { background-color: rgba(255, 255, 255, .35); }
  @media (prefers-color-scheme: light) {
    html:hover::-webkit-scrollbar-thumb { background-color: rgba(0, 0, 0, .2); }
    ::-webkit-scrollbar-thumb:hover { background-color: rgba(0, 0, 0, .35); }
  }
</style>
</head>
<body>
<main>
<h1><span>Glass</span>ea</h1>
<div class="pron">[GLASS SEA] · /ˈɡlæs siː/</div>
<div class="searchwrap">
  <input id="q" placeholder="Suchen oder Adresse eingeben…" autofocus>
  <div id="sugg"></div>
</div>
<h2>Lesezeichen <span class="count">{{BOOKMARK_COUNT}}</span></h2>
<div class="grid">
{{BOOKMARKS}}
</div>
<details>
<summary>Verlauf ({{HISTORY_COUNT}})</summary>
<div class="grid">
{{HISTORY}}
</div>
</details>
{{HINT}}
</main>
<script>
  const q = document.getElementById('q');
  const sugg = document.getElementById('sugg');
  const entries = [];
  document.querySelectorAll('.grid a').forEach((a) => entries.push({
    url: a.href, title: a.querySelector('.ttl').textContent, kind: a.dataset.k || 'Seite',
  }));
  let sel = -1;
  function renderSugg() {
    const v = q.value.trim().toLowerCase();
    sugg.textContent = '';
    sel = -1;
    if (!v) { sugg.classList.remove('show'); return; }
    const seen = new Set();
    const hits = entries.filter((e) => (e.title + ' ' + e.url).toLowerCase().includes(v))
      .filter((e) => !seen.has(e.url) && (seen.add(e.url), true)).slice(0, 6);
    hits.push({ url: 'https://www.google.com/search?q=' + encodeURIComponent(q.value.trim()),
      title: 'Suche nach "' + q.value.trim() + '"', kind: 'Suche' });
    for (const h of hits) {
      const a = document.createElement('a');
      a.href = h.url;
      const k = document.createElement('span'); k.className = 'k'; k.textContent = h.kind;
      const t = document.createElement('span'); t.className = 't'; t.textContent = h.title;
      a.append(k, t);
      sugg.append(a);
    }
    sugg.classList.add('show');
  }
  function move(d) {
    const items = [...sugg.querySelectorAll('a')];
    if (!items.length) return;
    sel = (sel + d + items.length) % items.length;
    items.forEach((a, i) => a.classList.toggle('sel', i === sel));
    items[sel].scrollIntoView({ block: 'nearest' });
  }
  q.addEventListener('input', renderSugg);
  q.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); move(1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); move(-1); }
    else if (e.key === 'Escape') { sugg.classList.remove('show'); }
    else if (e.key === 'Enter') {
      const items = [...sugg.querySelectorAll('a')];
      if (sel >= 0 && items[sel]) { location.href = items[sel].href; return; }
      const v = q.value.trim();
      if (!v) return;
      location.href = /^[a-z][a-z0-9+.-]*:/i.test(v) ? v : 'https://www.google.com/search?q=' + encodeURIComponent(v);
    }
  });
  document.addEventListener('click', (e) => {
    if (!e.target.closest('.searchwrap')) sugg.classList.remove('show');
  });
</script>
</body>
</html>
"#;

pub fn start_page(data: Option<&FirefoxData>, note: &str, accent: &str) -> String {
    let (bookmarks, history) = match data {
        Some(d) => (d.bookmarks.as_slice(), d.history.as_slice()),
        None => (&[][..], &[][..]),
    };
    let mut hint = String::new();
    if data.is_none() {
        hint.push_str(
            "<p class=\"hint\">Keine Firefox-Daten gefunden. Gesucht wird unter \
             %APPDATA%\\Mozilla\\Firefox\\Profiles\\*\\places.sqlite.</p>",
        );
    }
    if !note.is_empty() {
        hint.push_str(&format!("<p class=\"hint\">{}</p>", esc(note)));
    }
    TEMPLATE
        .replace("{{ACCENT}}", accent)
        .replace("{{BOOKMARK_COUNT}}", &bookmarks.len().to_string())
        .replace("{{HISTORY_COUNT}}", &history.len().to_string())
        .replace("{{BOOKMARKS}}", &links(bookmarks, "Lesezeichen"))
        .replace("{{HISTORY}}", &links(history, "Verlauf"))
        .replace("{{HINT}}", &hint)
}
