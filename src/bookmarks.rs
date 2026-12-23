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

#[derive(Serialize, Deserialize, Default)]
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
