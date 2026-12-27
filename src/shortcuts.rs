//! Zentrale Shortcut- und Maus-Gesten-Tabelle.
//!
//! Eine Quelle für Rust (Validierung/Persistenz in `profile.json` unter
//! `settings.shortcuts` bzw. `settings.gestures`) und die Webviews
//! (`ui/shortcuts.js` matcht die vom Rust-Teil gelieferten Bindings).
use serde_json::Value;

pub struct Action {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub default: &'static str,
}

/// Alle Tastaturaktionen der Leiste (ui/chrome.html) und Seiten (CONTENT_JS).
pub const ACTIONS: &[Action] = &[
    // Tabs
    Action { id: "tab.new", label: "Neuer Tab", group: "Tabs", default: "Ctrl+T" },
    Action { id: "tab.close", label: "Tab schließen", group: "Tabs", default: "Ctrl+W" },
    Action { id: "tab.reopen", label: "Zuletzt geschlossenen Tab wieder öffnen", group: "Tabs", default: "Ctrl+Shift+T" },
    Action { id: "tab.search", label: "Tab-Suche", group: "Tabs", default: "Ctrl+Shift+A" },
    Action { id: "tab.split", label: "Split View umschalten", group: "Tabs", default: "Alt+Shift+S" },
    Action { id: "tab.private", label: "Neues privates Fenster", group: "Tabs", default: "Ctrl+Shift+N" },
    // Navigation
    Action { id: "nav.address", label: "Adressleiste fokussieren", group: "Navigation", default: "Ctrl+L" },
    Action { id: "nav.find", label: "Auf der Seite suchen", group: "Navigation", default: "Ctrl+F" },
    Action { id: "nav.reload", label: "Neu laden", group: "Navigation", default: "F5" },
    Action { id: "nav.reloadAlt", label: "Neu laden (Alternative)", group: "Navigation", default: "Ctrl+R" },
    Action { id: "nav.print", label: "Seite drucken", group: "Navigation", default: "Ctrl+P" },
    Action { id: "nav.reader", label: "Reader-Ansicht umschalten", group: "Navigation", default: "Ctrl+Alt+R" },
    Action { id: "nav.passwords", label: "Passwörter öffnen", group: "Navigation", default: "Ctrl+Shift+P" },
    Action { id: "nav.commandcenter", label: "Kommandopalette / User Space", group: "Navigation", default: "Ctrl+K" },
    // Darstellung
    Action { id: "view.zoomin", label: "Vergrößern", group: "Darstellung", default: "Ctrl+=" },
    Action { id: "view.zoominAlt", label: "Vergrößern (Alternative)", group: "Darstellung", default: "Ctrl+Shift+=" },
    Action { id: "view.zoomout", label: "Verkleinern", group: "Darstellung", default: "Ctrl+-" },
    Action { id: "view.zoomreset", label: "Zoom zurücksetzen", group: "Darstellung", default: "Ctrl+0" },
    Action { id: "view.fullscreen", label: "Vollbild umschalten", group: "Darstellung", default: "F11" },
    Action { id: "view.screenshot", label: "Screenshot speichern", group: "Darstellung", default: "Ctrl+Shift+S" },
    // Lesezeichen
    Action { id: "bookmarks.undo", label: "Letzte Lesezeichen-Änderung zurücknehmen", group: "Lesezeichen", default: "Ctrl+Z" },
];

pub const GESTURE_DIRS: [&str; 4] = ["left", "right", "up", "down"];

/// Standard-Gestenmapping (Richtung -> Gesten-Aktion).
pub const GESTURE_DEFAULTS: [(&str, &str); 4] = [
    ("left", "nav.back"),
    ("right", "nav.forward"),
    ("up", "tab.new"),
    ("down", "tab.close"),
];

/// Aktionen, die einer Maus-Geste zugeordnet werden können.
pub const GESTURE_ACTIONS: &[(&str, &str)] = &[
    ("nav.back", "Zurück"),
    ("nav.forward", "Vorwärts"),
    ("nav.home", "Startseite"),
    ("nav.reload", "Neu laden"),
    ("nav.reader", "Reader-Ansicht"),
    ("nav.find", "Auf der Seite suchen"),
    ("tab.new", "Neuer Tab"),
    ("tab.close", "Tab schließen"),
    ("tab.reopen", "Zuletzt geschlossenen Tab wieder öffnen"),
    ("tab.search", "Tab-Suche"),
    ("view.fullscreen", "Vollbild"),
];

pub const GESTURE_MIN_MOVE: f64 = 16.0;
pub const GESTURE_SEG: f64 = 48.0;

/// Bearbeitungs-/Systemkombinationen: werden nicht als Shortcut akzeptiert.
/// Gleiche Liste wie `BLOCKED_COMBOS` in ui/shortcuts.js.
pub const BLOCKED_COMBOS: &[&str] = &[
    "Ctrl+C", "Ctrl+V", "Ctrl+X", "Ctrl+A", "Ctrl+Y", "Alt+F4", "F12", "Shift+Tab",
];

/// Browserreservierte Kombinationen: erlaubt, der Editor kennzeichnet sie aber.
pub const BROWSER_RESERVED: &[&str] = &["F5", "F11", "Ctrl+W"];

pub fn dir_label(dir: &str) -> &'static str {
    match dir {
        "left" => "Nach links",
        "right" => "Nach rechts",
        "up" => "Nach oben",
        "down" => "Nach unten",
        _ => "Richtung",
    }
}

pub fn action(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.id == id)
}

pub fn gesture_action_known(id: &str) -> bool {
    GESTURE_ACTIONS.iter().any(|(a, _)| *a == id)
}

fn normalize_key(raw: &str) -> Option<String> {
    let k = raw.trim();
    if k.is_empty() {
        return None;
    }
    if k == "+" || k == "=" {
        return Some("=".into());
    }
    let chars: Vec<char> = k.chars().collect();
    if chars.len() == 1 {
        // Identische Einzelzeichen-Allowlist wie ProfoxShortcuts.singleChar in ui/shortcuts.js:
        // ASCII-Grafikzeichen (inkl. Shift-Symbole wie '!'), '+' -> '=', deutsche Umlaute.
        let c = chars[0];
        if c == ' ' {
            return Some("Space".into());
        }
        if c == '+' {
            return Some("=".into());
        }
        if c.is_ascii_alphabetic() {
            return Some(c.to_ascii_uppercase().to_string());
        }
        if c.is_ascii_graphic() {
            return Some(c.to_string());
        }
        return match c {
            'ä' | 'Ä' => Some("Ä".into()),
            'ö' | 'Ö' => Some("Ö".into()),
            'ü' | 'Ü' => Some("Ü".into()),
            'ß' => Some("ß".into()),
            _ => None,
        };
    }
    let low = k.to_ascii_lowercase();
    let named = match low.as_str() {
        "space" => "Space",
        "escape" | "esc" => "Escape",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "PageUp",
        "pagedown" | "pgdn" => "PageDown",
        "arrowup" | "up" => "ArrowUp",
        "arrowdown" | "down" => "ArrowDown",
        "arrowleft" | "left" => "ArrowLeft",
        "arrowright" | "right" => "ArrowRight",
        _ => {
            if let Some(num) = low.strip_prefix('f') {
                if let Ok(n) = num.parse::<u8>() {
                    if (1..=24).contains(&n) {
                        return Some(format!("F{n}"));
                    }
                }
            }
            return None;
        }
    };
    Some(named.to_string())
}

/// Kanonische Form einer Tastenkombination, z. B. "ctrl+shift+t" -> "Ctrl+Shift+T",
/// "Ctrl++" -> "Ctrl+=". `None` für ungültige oder reine Modifier-Eingaben.
/// Gleiche Normalisierung wie `ProfoxShortcuts.comboFromEvent` in ui/shortcuts.js.
/// Meta/Win wird nicht unterstützt (Rust lehnt den Token ab, JS verwirft `metaKey`).
/// AltGr: Windows meldet AltGr als Ctrl+Alt; das JS verwirft `getModifierState('AltGraph')`
/// vor der Normalisierung, in der Tabelle sind daher nur echte Ctrl+Alt-Kombis (z. B. Reader).
pub fn canonical_combo(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let (mods, key_raw) = if let Some(rest) = s.strip_suffix("++") {
        (rest, "+")
    } else if let Some(pos) = s.rfind('+') {
        (&s[..pos], &s[pos + 1..])
    } else {
        ("", s)
    };
    let key = normalize_key(key_raw)?;
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    if !mods.trim().is_empty() {
        for part in mods.split('+') {
            match part.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" => alt = true,
                "shift" => shift = true,
                _ => return None,
            }
        }
    }
    let is_fkey = key.len() >= 2
        && key.starts_with('F')
        && key[1..].chars().all(|c| c.is_ascii_digit())
        && key[1..].parse::<u8>().map(|n| (1..=24).contains(&n)).unwrap_or(false);
    if !ctrl && !alt && !shift && !is_fkey {
        return None;
    }
    let mut parts: Vec<&str> = Vec::with_capacity(4);
    if ctrl {
        parts.push("Ctrl");
    }
    if alt {
        parts.push("Alt");
    }
    if shift {
        parts.push("Shift");
    }
    parts.push(&key);
    Some(parts.join("+"))
}

/// Bearbeitungs-/Systemkombination? Identisch zu `ProfoxShortcuts.comboBlocked` in ui/shortcuts.js.
pub fn combo_blocked(combo: &str) -> bool {
    let c = canonical_combo(combo).unwrap_or_else(|| combo.trim().to_string());
    if BLOCKED_COMBOS.contains(&c.as_str()) {
        return true;
    }
    let parts: Vec<&str> = c.split('+').collect();
    let key = parts.last().copied().unwrap_or("");
    let is_fkey = key.len() >= 2
        && key.starts_with('F')
        && key[1..].chars().all(|ch| ch.is_ascii_digit());
    parts.contains(&"Shift") && !parts.contains(&"Ctrl") && !parts.contains(&"Alt") && !is_fkey
}

/// Browserreservierte Kombination? Identisch zu `ProfoxShortcuts.isBrowserReserved`.
#[allow(dead_code)] // Laufzeit nutzt BROWSER_RESERVED als JSON in ui/shortcuts.js; Rust-Test prüft Parität.
pub fn is_browser_reserved(combo: &str) -> bool {
    let c = canonical_combo(combo).unwrap_or_else(|| combo.trim().to_string());
    BROWSER_RESERVED.contains(&c.as_str())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub default: String,
    pub combo: String,
    pub custom: bool,
}

/// Defaults mit den Nutzer-Overrides aus `profile.json` (`settings.shortcuts`) zusammenführen.
/// Unbekannte IDs und ungültige Kombinationen fallen auf den Default zurück.
pub fn merge(profile: &Value) -> Vec<Binding> {
    let overrides = profile
        .get("settings")
        .and_then(|s| s.get("shortcuts"))
        .and_then(|v| v.as_object());
    ACTIONS
        .iter()
        .map(|a| {
            let ov = overrides
                .and_then(|m| m.get(a.id))
                .and_then(|v| v.as_str())
                .and_then(canonical_combo);
            let combo = ov.unwrap_or_else(|| a.default.to_string());
            let custom = combo != a.default;
            Binding {
                id: a.id,
                label: a.label,
                group: a.group,
                default: a.default.to_string(),
                combo,
                custom,
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub combo: String,
    pub ids: Vec<String>,
}

/// Doppelt belegte Kombinationen in Tabellenreihenfolge der ersten Belegung.
pub fn conflicts(bindings: &[Binding]) -> Vec<Conflict> {
    let mut groups: Vec<Conflict> = Vec::new();
    for b in bindings {
        if let Some(g) = groups.iter_mut().find(|g| g.combo == b.combo) {
            g.ids.push(b.id.to_string());
        } else {
            groups.push(Conflict { combo: b.combo.clone(), ids: vec![b.id.to_string()] });
        }
    }
    groups.retain(|g| g.ids.len() > 1);
    groups
}

/// Aktuelle Gestenbindung pro Richtung (Default + Overrides aus `settings.gestures`;
/// leerer String = bewusst deaktiviert).
pub fn gesture_map(profile: &Value) -> Vec<(&'static str, String)> {
    let overrides = profile
        .get("settings")
        .and_then(|s| s.get("gestures"))
        .and_then(|v| v.as_object());
    GESTURE_DIRS
        .iter()
        .map(|dir| {
            let def = GESTURE_DEFAULTS
                .iter()
                .find(|(d, _)| d == dir)
                .map(|(_, a)| *a)
                .unwrap_or("");
            let val = match overrides.and_then(|m| m.get(*dir)) {
                Some(Value::String(s)) if s.is_empty() => "",
                Some(Value::String(s)) if gesture_action_known(s) => s.as_str(),
                _ => def,
            };
            (*dir, val.to_string())
        })
        .collect()
}

/// Kompletter Client-Payload für Leiste und Seiten (Tabelle + gemergte Bindings + Gesten).
pub fn client_cfg(profile: &Value) -> Value {
    let bindings = merge(profile);
    let conflicts = conflicts(&bindings);
    let mut gestures = serde_json::Map::new();
    for (dir, act) in gesture_map(profile) {
        gestures.insert(dir.to_string(), Value::String(act));
    }
    let mut gesture_defaults = serde_json::Map::new();
    for (dir, act) in GESTURE_DEFAULTS {
        gesture_defaults.insert(dir.to_string(), Value::String(act.to_string()));
    }
    serde_json::json!({
        "actions": bindings.iter().map(|b| serde_json::json!({
            "id": b.id,
            "label": b.label,
            "group": b.group,
            "default": b.default,
            "combo": b.combo,
            "custom": b.custom,
        })).collect::<Vec<_>>(),
        "conflicts": conflicts.iter().map(|c| serde_json::json!({
            "combo": c.combo,
            "ids": c.ids,
        })).collect::<Vec<_>>(),
        "gestures": gestures,
        "gestureDefaults": gesture_defaults,
        "blockedCombos": BLOCKED_COMBOS,
        "browserReserved": BROWSER_RESERVED,
        "gestureActions": GESTURE_ACTIONS.iter()
            .map(|(id, label)| serde_json::json!({ "id": id, "label": label }))
            .collect::<Vec<_>>(),
        "gestureDirs": GESTURE_DIRS.iter()
            .map(|d| serde_json::json!({ "id": d, "label": dir_label(d) }))
            .collect::<Vec<_>>(),
        "gestureMinMove": GESTURE_MIN_MOVE,
    })
}

pub fn client_cfg_json(profile: &Value) -> String {
    client_cfg(profile).to_string()
}

/// Init-Script-Fragment für Seiten: Akzentfarbe fürs Gesten-Overlay + gemergte Bindings.
pub fn content_boot(profile: &Value, accent: &str) -> String {
    format!(
        "window.__profoxAccent = {}; window.__profoxShortcutCfg = {};",
        serde_json::to_string(accent).unwrap_or_else(|_| "\"#60cdff\"".into()),
        client_cfg_json(profile)
    )
}

/// Laufzeit-Push der aktuellen Bindings an eine Leiste oder Seite.
pub fn apply_js(profile: &Value) -> String {
    format!(
        "window.__profoxApplyShortcuts && window.__profoxApplyShortcuts({});",
        client_cfg_json(profile)
    )
}

fn settings_object_mut(profile: &mut Value) -> Option<&mut serde_json::Map<String, Value>> {
    let o = profile.as_object_mut()?;
    let s = o.entry("settings").or_insert_with(|| Value::Object(serde_json::Map::new()));
    s.as_object_mut()
}

fn map_in_settings<'a>(
    settings: &'a mut serde_json::Map<String, Value>,
    key: &str,
) -> &'a mut serde_json::Map<String, Value> {
    if !matches!(settings.get(key), Some(Value::Object(_))) {
        settings.insert(key.to_string(), Value::Object(serde_json::Map::new()));
    }
    settings.get_mut(key).and_then(|v| v.as_object_mut()).unwrap()
}

fn cleanup_settings_map(settings: &mut serde_json::Map<String, Value>, key: &str) {
    let empty = settings
        .get(key)
        .and_then(|v| v.as_object())
        .map(|m| m.is_empty())
        .unwrap_or(false);
    if empty {
        settings.remove(key);
    }
}

/// Override für eine Aktion setzen. Gleich dem Default -> Eintrag entfernen.
pub fn set_binding(profile: &mut Value, id: &str, combo: &str) -> Result<(), String> {
    let act = action(id).ok_or_else(|| "Unbekannte Aktion".to_string())?;
    let combo = canonical_combo(combo).ok_or_else(|| "Ungültige Tastenkombination".to_string())?;
    if combo_blocked(&combo) {
        return Err("Kombination ist reserviert (Bearbeitung/System)".to_string());
    }
    let Some(s) = settings_object_mut(profile) else {
        return Err("Profil nicht beschreibbar".to_string());
    };
    {
        let map = map_in_settings(s, "shortcuts");
        if combo == act.default {
            map.remove(id);
        } else {
            map.insert(id.to_string(), Value::String(combo));
        }
    }
    cleanup_settings_map(s, "shortcuts");
    Ok(())
}

/// Einzelnen Override (`Some(id)`) oder alle Shortcut-Overrides (`None`) zurücksetzen.
pub fn reset_binding(profile: &mut Value, id: Option<&str>) -> Result<(), String> {
    if let Some(id) = id {
        action(id).ok_or_else(|| "Unbekannte Aktion".to_string())?;
    }
    let Some(s) = profile
        .as_object_mut()
        .and_then(|o| o.get_mut("settings"))
        .and_then(|v| v.as_object_mut())
    else {
        return Ok(());
    };
    if let Some(map) = s.get_mut("shortcuts").and_then(|v| v.as_object_mut()) {
        match id {
            Some(id) => {
                map.remove(id);
            }
            None => map.clear(),
        }
    }
    cleanup_settings_map(s, "shortcuts");
    Ok(())
}

/// Gesten-Override für eine Richtung setzen (`""` = keine Aktion).
pub fn set_gesture(profile: &mut Value, dir: &str, act: &str) -> Result<(), String> {
    if !GESTURE_DIRS.contains(&dir) {
        return Err("Unbekannte Richtung".to_string());
    }
    if !act.is_empty() && !gesture_action_known(act) {
        return Err("Unbekannte Aktion".to_string());
    }
    let default = GESTURE_DEFAULTS
        .iter()
        .find(|(d, _)| *d == dir)
        .map(|(_, a)| *a)
        .unwrap_or("");
    let Some(s) = settings_object_mut(profile) else {
        return Err("Profil nicht beschreibbar".to_string());
    };
    {
        let map = map_in_settings(s, "gestures");
        if act == default {
            map.remove(dir);
        } else {
            map.insert(dir.to_string(), Value::String(act.to_string()));
        }
    }
    cleanup_settings_map(s, "gestures");
    Ok(())
}

pub fn reset_gestures(profile: &mut Value) {
    if let Some(s) = profile
        .as_object_mut()
        .and_then(|o| o.get_mut("settings"))
        .and_then(|v| v.as_object_mut())
    {
        s.remove("gestures");
    }
}

/// Richtungssegmente einer Mausbewegung (max. 3) – gleiche Logik wie
/// `ProfoxShortcuts.gestureDirection` in ui/shortcuts.js (Paritätstest über
/// scripts/shortcuts-cases.json).
#[allow(dead_code)]
pub fn gesture_direction(points: &[(f64, f64)]) -> Vec<&'static str> {
    let Some(first) = points.first() else { return Vec::new(); };
    let active = points.iter().any(|p| {
        ((p.0 - first.0).powi(2) + (p.1 - first.1).powi(2)).sqrt() >= GESTURE_MIN_MOVE
    });
    if !active {
        return Vec::new();
    }
    let mut out: Vec<&'static str> = Vec::new();
    let mut anchor = *first;
    for p in points.iter().skip(1) {
        let dx = p.0 - anchor.0;
        let dy = p.1 - anchor.1;
        if dx.abs().max(dy.abs()) < GESTURE_SEG {
            continue;
        }
        let dir = if dx.abs() >= dy.abs() {
            if dx > 0.0 { "right" } else { "left" }
        } else if dy > 0.0 {
            "down"
        } else {
            "up"
        };
        if out.last().copied() != Some(dir) {
            out.push(dir);
        }
        anchor = *p;
        if out.len() >= 3 {
            break;
        }
    }
    if out.is_empty() {
        let last = *points.last().unwrap();
        let dx = last.0 - first.0;
        let dy = last.1 - first.1;
        if (dx * dx + dy * dy).sqrt() < GESTURE_MIN_MOVE {
            return Vec::new();
        }
        out.push(if dx.abs() >= dy.abs() {
            if dx > 0.0 { "right" } else { "left" }
        } else if dy > 0.0 {
            "down"
        } else {
            "up"
        });
    }
    out
}

/// v1: nur Einzelrichtungen lösen eine Aktion aus; Sequenzen bleiben ohne Aktion.
#[allow(dead_code)]
pub fn gesture_action<'a>(map: &'a [(&'a str, &'a str)], seq: &[&str]) -> Option<&'a str> {
    if seq.len() != 1 {
        return None;
    }
    map.iter()
        .find(|(d, _)| *d == seq[0])
        .and_then(|(_, a)| if a.is_empty() { None } else { Some(*a) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cases() -> Value {
        serde_json::from_str(include_str!("../scripts/shortcuts-cases.json")).unwrap()
    }

    #[test]
    fn table_defaults_are_valid_and_unique() {
        let mut ids = std::collections::HashSet::new();
        let mut defaults = std::collections::HashSet::new();
        for a in ACTIONS {
            assert!(ids.insert(a.id), "doppelte Aktions-ID: {}", a.id);
            assert!(!a.label.is_empty() && !a.group.is_empty(), "Label/Gruppe fehlt: {}", a.id);
            let canon = canonical_combo(a.default).expect("Default muss gültig sein");
            assert_eq!(canon, a.default, "Default nicht kanonisch: {}", a.id);
            assert!(defaults.insert(a.default), "doppelter Default: {} ({})", a.default, a.id);
        }
    }

    #[test]
    fn gesture_defaults_are_valid() {
        for (dir, act) in GESTURE_DEFAULTS {
            assert!(GESTURE_DIRS.contains(&dir));
            assert!(gesture_action_known(act), "unbekannte Gesten-Aktion {act}");
        }
        // Gleiche Bezeichnungen in der Editor-Liste, jede Aktion nur einmal.
        let mut ids = std::collections::HashSet::new();
        for (id, label) in GESTURE_ACTIONS {
            assert!(ids.insert(*id));
            assert!(!label.is_empty());
        }
    }

    #[test]
    fn canonical_combo_matches_cases() {
        for case in cases()["combos"].as_array().unwrap() {
            let input = case[0].as_str().unwrap();
            let want = case[1].as_str().map(str::to_string);
            assert_eq!(canonical_combo(input), want, "combo {input:?}");
        }
        // "Ctrl+=" und "Ctrl++" landen beide auf kanonisch "Ctrl+=";
        // "+ mit Shift" bleibt als "Ctrl+Shift+=" erhalten.
        assert_eq!(canonical_combo("ctrl+shift+t").as_deref(), Some("Ctrl+Shift+T"));
        assert_eq!(canonical_combo("Ctrl++").as_deref(), Some("Ctrl+="));
        assert_eq!(canonical_combo("Ctrl+=").as_deref(), Some("Ctrl+="));
        assert_eq!(canonical_combo("Ctrl+Shift+=").as_deref(), Some("Ctrl+Shift+="));
        assert_eq!(canonical_combo("Ctrl+Shift+!").as_deref(), Some("Ctrl+Shift+!"));
        assert_eq!(canonical_combo("Ctrl+Alt+Ä").as_deref(), Some("Ctrl+Alt+Ä"));
        assert_eq!(canonical_combo("Ctrl+ü").as_deref(), Some("Ctrl+Ü"));
        assert_eq!(canonical_combo("Ctrl+Meta+T"), None);
        assert_eq!(canonical_combo("F5").as_deref(), Some("F5"));
        assert_eq!(canonical_combo("T"), None);
    }

    #[test]
    fn event_combos_roundtrip_through_canonical_combo() {
        // Gemeinsamer Paritätstest: Event (JS) -> Combo -> Rust canonical_combo.
        // Die JS-Seite prüft Event -> Combo in scripts/test-shortcuts.mjs mit derselben Datei.
        for case in cases()["events"].as_array().unwrap() {
            let want = case[1].as_str().unwrap();
            if want.is_empty() {
                continue;
            }
            assert_eq!(
                canonical_combo(want).as_deref(),
                Some(want),
                "Event-Combo nicht kanonisch/ungültig in Rust: {want}"
            );
        }
    }

    #[test]
    fn blocked_and_browser_reserved_combos_match_cases() {
        let c = cases();
        for combo in c["blocked"].as_array().unwrap() {
            let combo = combo.as_str().unwrap();
            assert!(combo_blocked(combo), "sollte blockiert sein: {combo}");
        }
        for combo in c["blockedOk"].as_array().unwrap() {
            let combo = combo.as_str().unwrap();
            assert!(!combo_blocked(combo), "sollte erlaubt sein: {combo}");
        }
        for combo in c["reserved"].as_array().unwrap() {
            let combo = combo.as_str().unwrap();
            assert!(is_browser_reserved(combo), "sollte browserreserviert sein: {combo}");
        }
        for combo in c["reservedOk"].as_array().unwrap() {
            let combo = combo.as_str().unwrap();
            assert!(!is_browser_reserved(combo), "sollte nicht browserreserviert sein: {combo}");
        }
        // set_binding lehnt Bearbeitungskombis ab, F5/F11/Ctrl+W bleiben (mit Warnung) erlaubt.
        let mut p = json!({});
        assert!(set_binding(&mut p, "tab.new", "Ctrl+C").is_err());
        assert!(set_binding(&mut p, "tab.new", "Shift+ArrowUp").is_err());
        assert!(set_binding(&mut p, "tab.new", "Alt+F4").is_err());
        assert!(set_binding(&mut p, "tab.new", "F12").is_err());
        assert!(set_binding(&mut p, "tab.new", "Shift+Tab").is_err());
        assert!(p["settings"].get("shortcuts").is_none());
        assert!(set_binding(&mut p, "tab.new", "F5").is_ok());
        let list = merge(&p);
        assert_eq!(list.iter().find(|b| b.id == "tab.new").unwrap().combo, "F5");
        assert_eq!(conflicts(&list).len(), 1);
        assert!(set_binding(&mut p, "tab.search", "Ctrl+Shift+!").is_ok());
        assert!(set_binding(&mut p, "tab.private", "Ctrl+Alt+Ä").is_ok());
    }

    #[test]
    fn merge_defaults_and_overrides() {
        let empty = json!({});
        let list = merge(&empty);
        assert_eq!(list.len(), ACTIONS.len());
        for b in &list {
            assert_eq!(b.combo, b.default);
            assert!(!b.custom);
        }
        assert!(conflicts(&list).is_empty());

        // Override gilt.
        let p = json!({ "settings": { "shortcuts": { "tab.new": "Ctrl+Shift+N" } } });
        let list = merge(&p);
        let b = list.iter().find(|x| x.id == "tab.new").unwrap();
        assert_eq!(b.combo, "Ctrl+Shift+N");
        assert!(b.custom);

        // Ungültiger Override / unbekannte ID -> Default, kein Fehler.
        let p = json!({ "settings": { "shortcuts": {
            "tab.new": "T", "tab.close": "Ctrl+T", "gibt.es.nicht": "Ctrl+Q"
        } } });
        let list = merge(&p);
        assert_eq!(list.iter().find(|x| x.id == "tab.new").unwrap().combo, "Ctrl+T");
        assert!(!list.iter().find(|x| x.id == "tab.new").unwrap().custom);
        assert_eq!(list.iter().find(|x| x.id == "tab.close").unwrap().combo, "Ctrl+T");
        assert_eq!(list.len(), ACTIONS.len());

        // Override == Default -> nicht custom.
        let p = json!({ "settings": { "shortcuts": { "nav.reload": "f5" } } });
        let list = merge(&p);
        let b = list.iter().find(|x| x.id == "nav.reload").unwrap();
        assert_eq!(b.combo, "F5");
        assert!(!b.custom);
    }

    #[test]
    fn conflict_detection_finds_duplicates_in_table_order() {
        let p = json!({ "settings": { "shortcuts": {
            "tab.close": "Ctrl+T", "nav.find": "F5"
        } } });
        let list = merge(&p);
        let c = conflicts(&list);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0], Conflict { combo: "Ctrl+T".into(), ids: vec!["tab.new".into(), "tab.close".into()] });
        // nav.find (Tabellenposition Navigation) kommt vor nav.reload?
        // nav.find steht in ACTIONS vor nav.reload -> Reihenfolge der ersten Belegung.
        assert_eq!(c[1], Conflict { combo: "F5".into(), ids: vec!["nav.find".into(), "nav.reload".into()] });

        // F5 bleibt erlaubt (Warnung nur bei Dopplung).
        let p = json!({ "settings": { "shortcuts": { "tab.close": "F5" } } });
        let list = merge(&p);
        assert_eq!(list.iter().find(|x| x.id == "tab.close").unwrap().combo, "F5");
        assert_eq!(conflicts(&list), vec![Conflict {
            combo: "F5".into(), ids: vec!["tab.close".into(), "nav.reload".into()],
        }]);
    }

    #[test]
    fn mutations_validate_and_cleanup() {
        let mut p = json!({ "name": "Test" });
        // Override setzen.
        set_binding(&mut p, "tab.new", "ctrl+shift+t").unwrap();
        assert_eq!(p["settings"]["shortcuts"]["tab.new"], "Ctrl+Shift+T");
        // Default setzen entfernt den Eintrag und räumt leere Map auf.
        set_binding(&mut p, "tab.new", "Ctrl+T").unwrap();
        assert!(p["settings"].get("shortcuts").is_none());
        // Ungültige Eingaben werden abgelehnt und ändern nichts.
        assert!(set_binding(&mut p, "tab.new", "T").is_err());
        assert!(set_binding(&mut p, "gibt.es.nicht", "Ctrl+Q").is_err());
        assert!(p["settings"].get("shortcuts").is_none());
        // Setzen + einzeln zurücksetzen.
        set_binding(&mut p, "tab.new", "Ctrl+Shift+N").unwrap();
        set_binding(&mut p, "tab.close", "Ctrl+Shift+W").unwrap();
        reset_binding(&mut p, Some("tab.new")).unwrap();
        assert!(p["settings"]["shortcuts"].get("tab.new").is_none());
        assert_eq!(p["settings"]["shortcuts"]["tab.close"], "Ctrl+Shift+W");
        // Alles zurücksetzen.
        reset_binding(&mut p, None).unwrap();
        assert!(p["settings"].get("shortcuts").is_none());
        assert!(reset_binding(&mut p, Some("gibt.es.nicht")).is_err());
    }

    #[test]
    fn gesture_map_merges_and_validates() {
        let p = json!({});
        let m = gesture_map(&p);
        assert_eq!(m.len(), 4);
        assert_eq!(m.iter().find(|(d, _)| *d == "left").unwrap().1, "nav.back");
        assert_eq!(m.iter().find(|(d, _)| *d == "down").unwrap().1, "tab.close");

        let p = json!({ "settings": { "gestures": {
            "left": "nav.reload", "right": "", "up": "gibt.es.nicht"
        } } });
        let m = gesture_map(&p);
        assert_eq!(m.iter().find(|(d, _)| *d == "left").unwrap().1, "nav.reload");
        assert_eq!(m.iter().find(|(d, _)| *d == "right").unwrap().1, "");
        assert_eq!(m.iter().find(|(d, _)| *d == "up").unwrap().1, "tab.new");
        assert_eq!(m.iter().find(|(d, _)| *d == "down").unwrap().1, "tab.close");
    }

    #[test]
    fn gesture_mutations_validate_and_cleanup() {
        let mut p = json!({});
        set_gesture(&mut p, "left", "nav.reload").unwrap();
        assert_eq!(p["settings"]["gestures"]["left"], "nav.reload");
        set_gesture(&mut p, "right", "").unwrap();
        assert_eq!(p["settings"]["gestures"]["right"], "");
        assert!(set_gesture(&mut p, "left", "gibt.es.nicht").is_err());
        assert!(set_gesture(&mut p, "diagonal", "nav.back").is_err());
        // Zurück auf Default entfernt den Eintrag.
        set_gesture(&mut p, "left", "nav.back").unwrap();
        assert!(p["settings"]["gestures"].get("left").is_none());
        assert_eq!(p["settings"]["gestures"]["right"], "");
        // Reset entfernt die gesamte Gesten-Map.
        reset_gestures(&mut p);
        assert!(p["settings"].get("gestures").is_none());
    }

    #[test]
    fn gesture_direction_matches_cases() {
        for case in cases()["gestures"].as_array().unwrap() {
            let pts: Vec<(f64, f64)> = case["points"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()))
                .collect();
            let want: Vec<String> = case["want"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            let got: Vec<String> = gesture_direction(&pts).into_iter().map(str::to_string).collect();
            assert_eq!(got, want, "points {pts:?}");
        }
        let map = [("left", "nav.back"), ("right", "nav.forward"), ("up", "tab.new"), ("down", "tab.close")];
        assert_eq!(gesture_action(&map, &["left"]), Some("nav.back"));
        assert_eq!(gesture_action(&map, &["down", "up"]), None);
        assert_eq!(gesture_action(&map, &[]), None);
    }

    #[test]
    fn client_cfg_contains_merged_bindings_conflicts_and_gestures() {
        let p = json!({ "settings": { "shortcuts": { "tab.close": "Ctrl+T" } } });
        let cfg = client_cfg(&p);
        let actions = cfg["actions"].as_array().unwrap();
        assert_eq!(actions.len(), ACTIONS.len());
        let close = actions.iter().find(|a| a["id"] == "tab.close").unwrap();
        assert_eq!(close["combo"], "Ctrl+T");
        assert_eq!(close["default"], "Ctrl+W");
        assert_eq!(close["custom"], true);
        assert_eq!(cfg["conflicts"][0]["combo"], "Ctrl+T");
        assert_eq!(cfg["gestures"]["left"], "nav.back");
        assert_eq!(cfg["gestureDefaults"]["left"], "nav.back");
        assert_eq!(cfg["blockedCombos"].as_array().unwrap().len(), BLOCKED_COMBOS.len());
        assert_eq!(cfg["browserReserved"].as_array().unwrap().len(), BROWSER_RESERVED.len());
        assert_eq!(cfg["gestureActions"].as_array().unwrap().len(), GESTURE_ACTIONS.len());
        assert_eq!(cfg["gestureDirs"].as_array().unwrap().len(), 4);
        // Content-Boot ist gültiges JS-Fragment mit JSON-Daten.
        let boot = content_boot(&p, "#60cdff");
        assert!(boot.contains("window.__profoxAccent = \"#60cdff\";"));
        assert!(boot.contains("window.__profoxShortcutCfg = {"));
    }

    #[test]
    fn chrome_and_content_wiring() {
        assert!(crate::CHROME_HTML.contains("__SHORTCUTS_JS__"));
        assert!(crate::CONTENT_JS.contains("ProfoxShortcuts.actionFor"));
        assert!(crate::CONTENT_JS.contains("__SHORTCUTS_JS__"));
        assert!(crate::CONTENT_JS.contains("__SHORTCUTS_BOOT__"));
        // Gesten-Overlay baut seine Knoten per DOM-API, nicht per innerHTML.
        let block = crate::CONTENT_JS
            .split("// Maus-Gesten (Rechtsklick-Ziehen)")
            .nth(1)
            .unwrap_or("");
        assert!(!block.is_empty(), "Gesten-Block fehlt in CONTENT_JS");
        let end = block.find("// Ende Maus-Gesten").unwrap_or(0);
        assert!(end > 0, "Gesten-Block nicht abgeschlossen");
        assert!(!block[..end].contains("innerHTML"));
    }

    #[test]
    fn loaded_and_resume_reapply_current_cfg() {
        // Verdrahtung: UserEvent::Loaded schiebt die aktuelle CFG in den Tab,
        // nach resume_tab ebenso (Init-Script bleibt eingefroren).
        let src = include_str!("main.rs");
        assert!(src.contains("browser.push_shortcuts_to_tab(id)"));
        assert!(src.contains("let _ = t.webview.evaluate_script(shortcuts_js);"));
        assert!(src.contains("fn push_shortcuts_to_tab"));
    }

    #[test]
    fn apply_js_reflects_changes_for_loaded_and_resume() {
        let mut p = json!({});
        let before = apply_js(&p);
        assert!(before.contains("window.__profoxApplyShortcuts"));
        assert!(before.contains("\"combo\":\"Ctrl+T\""));
        // Push nach einer Änderung: neues Binding steckt im JS, das nach Navigation/Resume erneut läuft.
        set_binding(&mut p, "tab.new", "Ctrl+Shift+N").unwrap();
        let after = apply_js(&p);
        assert!(after.contains("\"combo\":\"Ctrl+Shift+N\""));
        assert!(!after.contains("\"id\":\"tab.new\",\"label\":\"Neuer Tab\",\"group\":\"Tabs\",\"default\":\"Ctrl+T\",\"combo\":\"Ctrl+T\""));
        // Gleiche aktuelle CFG bleibt nach erneuter Ausführung (Loaded/Resume) erhalten.
        assert_eq!(apply_js(&p), after);
        assert!(after.contains("\"conflicts\""));
    }

    #[test]
    fn js_shortcuts_parity_via_node() {
        // Paritätstest JS <-> Fall-Tabelle; Node ist optional (nur Dev-Umgebung).
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("scripts")
            .join("test-shortcuts.mjs");
        match std::process::Command::new("node").arg(&script).output() {
            Ok(out) => {
                assert!(
                    out.status.success(),
                    "Node-Shortcut-Test fehlgeschlagen:\n{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            Err(_) => {}
        }
    }
}
