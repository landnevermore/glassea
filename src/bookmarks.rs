//! Lesezeichen-Baum mit Ordnern, Drag-&-Drop-Operationen und Persistenz.
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Entry {
    Bookmark { id: u64, title: String, url: String },
    Folder {
        id: u64,
        name: String,
        #[serde(default)]
        color: Option<String>,
        items: Vec<Entry>,
    },
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Store {
    next_id: u64,
    pub items: Vec<Entry>,
}

impl Entry {
    fn id(&self) -> u64 {
        match self {
            Entry::Bookmark { id, .. } | Entry::Folder { id, .. } => *id,
        }
    }
}

fn find_folder_mut<'a>(items: &'a mut Vec<Entry>, id: u64) -> Option<&'a mut Vec<Entry>> {
    for e in items.iter_mut() {
        if let Entry::Folder { id: fid, items: children, .. } = e {
            if *fid == id {
                return Some(children);
            }
            if let Some(v) = find_folder_mut(children, id) {
                return Some(v);
            }
        }
    }
    None
}

fn find_entry_mut<'a>(items: &'a mut Vec<Entry>, id: u64) -> Option<&'a mut Entry> {
    if let Some(pos) = items.iter().position(|e| e.id() == id) {
        return items.get_mut(pos);
    }
    for e in items.iter_mut() {
        if let Entry::Folder { items: children, .. } = e {
            if let Some(x) = find_entry_mut(children, id) {
                return Some(x);
            }
        }
    }
    None
}

fn take(items: &mut Vec<Entry>, id: u64) -> Option<Entry> {
    if let Some(pos) = items.iter().position(|e| e.id() == id) {
        return Some(items.remove(pos));
    }
    for e in items.iter_mut() {
        if let Entry::Folder { items: children, .. } = e {
            if let Some(x) = take(children, id) {
                return Some(x);
            }
        }
    }
    None
}

fn find_folder<'a>(items: &'a [Entry], id: u64) -> Option<&'a [Entry]> {
    for e in items {
        if let Entry::Folder { id: fid, items: children, .. } = e {
            if *fid == id {
                return Some(children);
            }
            if let Some(v) = find_folder(children, id) {
                return Some(v);
            }
        }
    }
    None
}

fn find_entry<'a>(items: &'a [Entry], id: u64) -> Option<&'a Entry> {
    for e in items {
        if e.id() == id {
            return Some(e);
        }
        if let Entry::Folder { items: children, .. } = e {
            if let Some(x) = find_entry(children, id) {
                return Some(x);
            }
        }
    }
    None
}

/// Enthält der Eintrag (als Ordner) selbst das Ziel? -> Move wäre ein Zyklus.
fn entry_contains(e: &Entry, id: u64) -> bool {
    match e {
        Entry::Folder { items, .. } => items.iter().any(|c| c.id() == id || entry_contains(c, id)),
        _ => false,
    }
}

/// Elternordner eines Eintrags (None = oberste Ebene).
fn parent_of(items: &[Entry], id: u64) -> Option<u64> {
    for e in items {
        if let Entry::Folder { id: fid, items: children, .. } = e {
            if children.iter().any(|c| c.id() == id) {
                return Some(*fid);
            }
            if let Some(p) = parent_of(children, id) {
                return Some(p);
            }
        }
    }
    None
}

fn find_url(items: &[Entry], url: &str) -> Option<u64> {
    for e in items {
        match e {
            Entry::Bookmark { id, url: u, .. } if u == url => return Some(*id),
            Entry::Folder { items, .. } => {
                if let Some(id) = find_url(items, url) {
                    return Some(id);
                }
            }
            _ => {}
        }
    }
    None
}

impl Store {
    pub fn load(path: &Path) -> Option<Self> {
        let raw = std::fs::read(path).ok()?;
        match serde_json::from_slice(&raw) {
            Ok(s) => Some(s),
            Err(_) => {
                // Kaputte Datei nie still verwerfen: Original als .corrupt behalten.
                let _ = std::fs::rename(path, path.with_extension("json.corrupt"));
                None
            }
        }
    }

    pub fn save(&self, path: &Path) {
        if let Ok(json) = serde_json::to_vec(self) {
            let _ = crate::write_atomic(path, &json);
        }
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn add_folder(&mut self, parent: Option<u64>) -> u64 {
        let id = self.new_id();
        self.insert_at(Entry::Folder { id, name: "Neuer Ordner".into(), color: None, items: vec![] }, parent);
        id
    }

    /// Hängt einen Eintrag in einen Ordner (oder an die oberste Ebene).
    fn insert_at(&mut self, entry: Entry, parent: Option<u64>) {
        match parent.and_then(|p| find_folder_mut(&mut self.items, p)) {
            Some(items) => items.push(entry),
            None => self.items.push(entry),
        }
    }

    pub fn add_bookmark(&mut self, title: String, url: String, parent: Option<u64>) -> u64 {
        let id = self.new_id();
        let title = if title.is_empty() { url.clone() } else { title };
        self.insert_at(Entry::Bookmark { id, title, url }, parent);
        id
    }

    pub fn rename(&mut self, id: u64, name: &str) -> bool {
        match find_entry_mut(&mut self.items, id) {
            Some(Entry::Folder { name: n, .. }) => { *n = name.to_string(); true }
            Some(Entry::Bookmark { title, .. }) => { *title = name.to_string(); true }
            None => false,
        }
    }

    pub fn set_color(&mut self, id: u64, color: Option<String>) -> bool {
        match find_entry_mut(&mut self.items, id) {
            Some(Entry::Folder { color: c, .. }) => { *c = color; true }
            _ => false,
        }
    }

    pub fn remove(&mut self, id: u64) -> bool {
        take(&mut self.items, id).is_some()
    }

    pub fn contains_url(&self, url: &str) -> bool {
        find_url(&self.items, url).is_some()
    }

    /// Stern-Toggle: URL vorhanden -> entfernen, sonst als Lesezeichen anlegen.
    /// Gibt zurück, ob die URL danach als Lesezeichen existiert.
    pub fn toggle_url(&mut self, title: String, url: String) -> bool {
        if let Some(id) = find_url(&self.items, &url) {
            self.remove(id);
            false
        } else {
            let id = self.new_id();
            self.items.push(Entry::Bookmark { id, title, url });
            true
        }
    }

    /// Verschiebt einen Eintrag in einen Ordner (oder an die oberste Ebene bei None).
    pub fn move_to(&mut self, id: u64, target: Option<u64>) -> bool {
        self.move_to_pos(id, target, usize::MAX)
    }

    /// Verschiebt `id` an Position `index` in `target` (None = oberste Ebene).
    /// Verweigert Zyklen: ein Ordner kann nicht in seinen eigenen Nachfahren wandern.
    pub fn move_to_pos(&mut self, id: u64, target: Option<u64>, mut index: usize) -> bool {
        if target == Some(id) {
            return false;
        }
        if let (Some(t), Some(subtree)) = (target, find_entry(&self.items, id)) {
            if entry_contains(subtree, t) {
                return false;
            }
        }
        // Quelle liegt im selben Zielordner vor dem Einfügepunkt -> Index verschiebt sich beim Entfernen.
        let src_pos = match target {
            None => self.items.iter().position(|e| e.id() == id),
            Some(t) => find_folder(&self.items, t).and_then(|items| items.iter().position(|e| e.id() == id)),
        };
        if let Some(p) = src_pos {
            if p < index {
                index -= 1;
            }
        }
        let Some(entry) = take(&mut self.items, id) else { return false };
        match target {
            None => {
                let i = index.min(self.items.len());
                self.items.insert(i, entry);
                true
            }
            Some(t) => match find_folder_mut(&mut self.items, t) {
                Some(items) => {
                    let i = index.min(items.len());
                    items.insert(i, entry);
                    true
                }
                None => {
                    // Ziel existiert nicht mehr: zurück an die oberste Ebene statt Datenverlust.
                    self.items.push(entry);
                    false
                }
            },
        }
    }

    /// Legt `a` und `b` in einen neuen Ordner (im Elternordner von `b`) und gibt dessen id zurück.
    pub fn group_into_folder(&mut self, a: u64, b: u64) -> Option<u64> {
        if a == b {
            return None;
        }
        let parent = parent_of(&self.items, b);
        let id = self.new_id();
        self.insert_at(
            Entry::Folder { id, name: "Neuer Ordner".into(), color: None, items: vec![] },
            parent,
        );
        if !self.move_to(a, Some(id)) || !self.move_to(b, Some(id)) {
            return None;
        }
        Some(id)
    }

    /// Übernimmt den Firefox-Ordnerbaum (einmalig bei Erstimport).
    pub fn from_firefox(&mut self, nodes: Vec<crate::firefox::FfNode>) {
        let mut items = convert(nodes, self);
        self.items.append(&mut items);
    }
}

fn convert(nodes: Vec<crate::firefox::FfNode>, store: &mut Store) -> Vec<Entry> {
    let mut out = vec![];
    for n in nodes {
        if let Some(url) = n.url {
            let id = store.new_id();
            let title = if n.title.is_empty() { url.clone() } else { n.title };
            out.push(Entry::Bookmark { id, title, url });
        } else {
            let children = convert(n.children, store);
            if !children.is_empty() {
                let id = store.new_id();
                let name = if n.title.is_empty() { "Ordner".into() } else { n.title };
                out.push(Entry::Folder { id, name, color: None, items: children });
            }
        }
    }
    out
}

// --- Netscape-HTML-Export/Import + Chromium-Bookmarks-JSON ------------------

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn html_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let Some(end) = rest.find(';') else { out.push_str(rest); break };
        let ent = &rest[1..end];
        let val = match ent {
            "amp" => Some("&".to_string()),
            "lt" => Some("<".to_string()),
            "gt" => Some(">".to_string()),
            "quot" => Some("\"".to_string()),
            "apos" => Some("'".to_string()),
            "nbsp" => Some("\u{a0}".to_string()),
            _ if ent.starts_with('#') => {
                let (radix, digits) = match ent[1..].strip_prefix('x').or_else(|| ent[1..].strip_prefix('X')) {
                    Some(h) => (16, h),
                    None => (10, &ent[1..]),
                };
                u32::from_str_radix(digits, radix).ok().and_then(char::from_u32).map(|c| c.to_string())
            }
            _ => None,
        };
        match val {
            Some(v) => { out.push_str(&v); rest = &rest[end + 1..]; }
            None => { out.push('&'); rest = &rest[1..]; }
        }
    }
    out.push_str(rest);
    out
}

fn html_attr(tag: &str, name: &str) -> Option<String> {
    let b = tag.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'"' || b[i] == b'/') { i += 1; }
        let start = i;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'-') { i += 1; }
        let key = &tag[start..i];
        while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
        let val = if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
            let quote = if i < b.len() && (b[i] == b'"' || b[i] == b'\'') { let q = b[i]; i += 1; Some(q) } else { None };
            let vstart = i;
            while i < b.len() {
                if let Some(q) = quote {
                    if b[i] == q { break; }
                } else if b[i].is_ascii_whitespace() || b[i] == b'>' {
                    break;
                }
                i += 1;
            }
            let v = tag[vstart..i].to_string();
            if quote.is_some() && i < b.len() { i += 1; }
            Some(v)
        } else { None };
        if key.eq_ignore_ascii_case(name) {
            return val.map(|v| html_unescape(&v));
        }
    }
    None
}

enum RawNode {
    Link { title: String, url: String },
    Folder { name: String, children: Vec<RawNode> },
}

fn write_html_nodes(items: &[Entry], depth: usize, out: &mut String) {
    let pad = "    ".repeat(depth);
    for e in items {
        match e {
            Entry::Bookmark { title, url, .. } => {
                out.push_str(&format!("{pad}<DT><A HREF=\"{}\">{}</A>\n", html_escape(url), html_escape(title)));
            }
            Entry::Folder { name, items, .. } => {
                out.push_str(&format!("{pad}<DT><H3>{}</H3>\n{pad}<DL><p>\n", html_escape(name)));
                write_html_nodes(items, depth + 1, out);
                out.push_str(&format!("{pad}</DL><p>\n"));
            }
        }
    }
}

fn fold_dl(stack: &mut Vec<(Option<String>, Vec<RawNode>)>) {
    if stack.len() <= 1 { return; }
    let (name, children) = stack.pop().unwrap();
    let parent = stack.last_mut().unwrap();
    match name {
        Some(name) => parent.1.push(RawNode::Folder { name, children }),
        None => parent.1.extend(children),
    }
}

/// Einfacher, toleranter Parser für Netscape-Bookmark-HTML (H3/DL/A, Entities).
fn parse_netscape_html(text: &str) -> Vec<RawNode> {
    let mut stack: Vec<(Option<String>, Vec<RawNode>)> = vec![(None, vec![])];
    let mut pending: Option<String> = None;
    let mut i = 0;
    while let Some(rel) = text[i..].find('<') {
        let open = i + rel;
        let Some(rel_end) = text[open..].find('>') else { break };
        let end = open + rel_end;
        let tag = &text[open + 1..end];
        let lower = tag.to_ascii_lowercase();
        let after = end + 1;
        if lower.starts_with("dl") {
            stack.push((pending.take(), vec![]));
            i = after;
        } else if lower.starts_with("/dl") {
            fold_dl(&mut stack);
            i = after;
        } else if lower.starts_with("h3") {
            let Some(close) = text[after..].to_ascii_lowercase().find("</h3>") else { i = after; continue };
            pending = Some(html_unescape(text[after..after + close].trim()).trim().to_string());
            i = after + close + 5;
        } else if lower == "a" || lower.starts_with("a ") {
            let href = html_attr(tag, "href").unwrap_or_default();
            let Some(close) = text[after..].to_ascii_lowercase().find("</a>") else { i = after; continue };
            if !href.is_empty() {
                let title = html_unescape(text[after..after + close].trim()).trim().to_string();
                stack.last_mut().unwrap().1.push(RawNode::Link { title, url: href });
            }
            i = after + close + 4;
        } else {
            i = after;
        }
    }
    while stack.len() > 1 { fold_dl(&mut stack); }
    stack.pop().map(|(_, items)| items).unwrap_or_default()
}

fn chrome_nodes(v: &serde_json::Value) -> Vec<RawNode> {
    let mut out = vec![];
    let Some(children) = v.get("children").and_then(|c| c.as_array()) else { return out };
    for c in children {
        let name = c["name"].as_str().unwrap_or("").to_string();
        match c["type"].as_str().unwrap_or("") {
            "url" => {
                if let Some(url) = c["url"].as_str() {
                    out.push(RawNode::Link { title: name, url: url.to_string() });
                }
            }
            "folder" => out.push(RawNode::Folder { name, children: chrome_nodes(c) }),
            _ => {}
        }
    }
    out
}

fn parse_chromium_json(text: &str) -> Result<Vec<RawNode>, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("Ungültige JSON: {e}"))?;
    let roots = v.get("roots").ok_or("Keine roots im Bookmarks-JSON")?;
    let mut out = vec![];
    for key in ["bookmark_bar", "other", "synced"] {
        if let Some(root) = roots.get(key) {
            out.extend(chrome_nodes(root));
        }
    }
    if out.is_empty() {
        return Err("Keine Lesezeichen gefunden".into());
    }
    Ok(out)
}

impl Store {
    /// Netscape-Bookmark-Datei (von Chrome/Edge/Firefox importierbar).
    pub fn export_html(&self) -> String {
        let mut out = String::from(
            "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
             <!-- This is an automatically generated file.\n\
                  It will be read and overwritten.\n\
                  DO NOT EDIT! -->\n\
             <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
             <TITLE>Bookmarks</TITLE>\n\
             <H1>Bookmarks</H1>\n\
             <DL><p>\n",
        );
        write_html_nodes(&self.items, 1, &mut out);
        out.push_str("</DL><p>\n");
        out
    }

    /// Hängt importierte Knoten an, dedupliziert global per URL. Gibt die Anzahl neuer Lesezeichen zurück.
    fn insert_raw(&mut self, nodes: Vec<RawNode>, parent: Option<u64>, total: &mut usize) {
        for n in nodes {
            match n {
                RawNode::Link { title, url } => {
                    if url.is_empty() || self.contains_url(&url) { continue; }
                    self.add_bookmark(title, url, parent);
                    *total += 1;
                }
                RawNode::Folder { name, children } => {
                    let id = self.add_folder(parent);
                    self.rename(id, &name);
                    let before = *total;
                    self.insert_raw(children, Some(id), total);
                    if *total == before {
                        self.remove(id); // leere Ordner nicht übernehmen
                    }
                }
            }
        }
    }

    pub fn import_html(&mut self, text: &str) -> usize {
        let mut total = 0;
        self.insert_raw(parse_netscape_html(text), None, &mut total);
        total
    }

    pub fn import_chromium_json(&mut self, text: &str) -> Result<usize, String> {
        let nodes = parse_chromium_json(text)?;
        let mut total = 0;
        self.insert_raw(nodes, None, &mut total);
        Ok(total)
    }

    /// Sync-Merge: hängt alle Lesezeichen aus `other` an, die per normalisierter URL noch fehlen
    /// (Vereinigung mit Dedupe, Ordnerstruktur von `other` bleibt erhalten).
    /// Nur `http://`/`https://`-URLs, Titel/URL begrenzt.
    /// Gibt die Anzahl neu aufgenommener Lesezeichen zurück.
    pub fn merge_missing(&mut self, other: &Store) -> usize {
        fn collect_keys(items: &[Entry], keys: &mut std::collections::HashSet<String>) {
            for e in items {
                match e {
                    Entry::Bookmark { url, .. } => {
                        keys.insert(crate::sync::url_key(url));
                    }
                    Entry::Folder { items, .. } => collect_keys(items, keys),
                }
            }
        }
        fn filter(items: &[Entry], keys: &mut std::collections::HashSet<String>) -> Vec<RawNode> {
            let mut out = Vec::new();
            for e in items {
                match e {
                    Entry::Bookmark { title, url, .. } => {
                        let url = url.trim();
                        if !crate::history_url_ok(url) {
                            continue;
                        }
                        if !keys.insert(crate::sync::url_key(url)) {
                            continue;
                        }
                        let clean_title: String = title.trim().chars().take(512).collect();
                        let clean_url: String = url.chars().take(4096).collect();
                        out.push(RawNode::Link { title: clean_title, url: clean_url });
                    }
                    Entry::Folder { name, items, .. } => {
                        let children = filter(items, keys);
                        if !children.is_empty() {
                            out.push(RawNode::Folder {
                                name: name.chars().take(256).collect(),
                                children,
                            });
                        }
                    }
                }
            }
            out
        }
        let mut keys = std::collections::HashSet::new();
        collect_keys(&self.items, &mut keys);
        let nodes = filter(&other.items, &mut keys);
        let mut total = 0;
        self.insert_raw(nodes, None, &mut total);
        total
    }
}

/// Datum im Format YYYY-MM-DD für den Export-Dateinamen (UTC-Tage seit Epoche).
pub fn date_stamp() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0) as i64;
    let (y, m, d) = civil_date(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Howard Hinnant: Tage seit 1970-01-01 -> (Jahr, Monat, Tag).
fn civil_date(days: i64) -> (i64, u64, u64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + (m <= 2) as i64, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_matches_netscape_format_and_escapes() {
        let mut s = Store::default();
        let f = s.add_folder(None);
        s.rename(f, "A & B");
        s.add_bookmark("T <1>".into(), "https://e.test/?a=1&b=2".into(), Some(f));
        let html = s.export_html();
        assert!(html.starts_with("<!DOCTYPE NETSCAPE-Bookmark-file-1>"));
        assert!(html.contains("<DT><H3>A &amp; B</H3>"));
        assert!(html.contains("<DT><A HREF=\"https://e.test/?a=1&amp;b=2\">T &lt;1&gt;</A>"));
    }

    #[test]
    fn html_import_roundtrip_and_dedupe() {
        let html = "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<DL><p>\n\
            <DT><H3>Ordner &amp; mehr</H3>\n<DL><p>\n\
            <DT><A HREF=\"https://a.test/?x=1&amp;y=2\" ADD_DATE=\"1\">A &lt;B&gt;</A>\n\
            <DT><A HREF=\"https://a.test/?x=1&amp;y=2\">Dup</A>\n\
            </DL><p>\n</DL><p>\n";
        let mut s = Store::default();
        assert_eq!(s.import_html(&html), 1);
        assert_eq!(s.import_html(&html), 0);
        assert_eq!(s.items.len(), 1);
        match &s.items[0] {
            Entry::Folder { name, items, .. } => {
                assert_eq!(name, "Ordner & mehr");
                assert_eq!(items.len(), 1);
                assert!(matches!(&items[0], Entry::Bookmark { title, url, .. }
                    if title == "A <B>" && url == "https://a.test/?x=1&y=2"));
            }
            _ => panic!("Ordner erwartet"),
        }
    }

    #[test]
    fn chromium_json_import_and_dedupe() {
        let json = r#"{"roots":{"bookmark_bar":{"children":[
            {"type":"url","name":"Erste","url":"https://a.test"},
            {"type":"folder","name":"Leer","children":[]},
            {"type":"folder","name":"Unter","children":[
                {"type":"url","name":"Zweite","url":"https://b.test"}]}
        ]},"other":{"children":[
            {"type":"url","name":"Dup","url":"https://a.test"}]}}}"#;
        let mut s = Store::default();
        assert_eq!(s.import_chromium_json(json), Ok(2));
        assert_eq!(s.items.len(), 2);
        assert!(matches!(&s.items[0], Entry::Bookmark { url, .. } if url == "https://a.test"));
        assert!(matches!(&s.items[1], Entry::Folder { name, items, .. }
            if name == "Unter" && items.len() == 1));
        assert!(s.import_chromium_json("nope").is_err());
    }

    #[test]
    fn html_attr_handles_quotes_and_entities() {
        assert_eq!(html_attr("A HREF='https://a.test/?x=1&amp;y=2' ADD_DATE='1'", "href"),
            Some("https://a.test/?x=1&y=2".into()));
        assert_eq!(html_attr("H3 ADD_DATE=\"1\"", "href"), None);
    }

    #[test]
    fn civil_date_epoch_and_leap_year() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(20_813), (2026, 12, 26));
    }
}
