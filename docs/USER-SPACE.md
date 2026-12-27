# User Space – Gesamtkonzept

Status: Grundbasis. Alles, was heute existiert, wird perfektioniert; neue Ideen werden nur
vermerkt (Backlog), nicht gebaut. Ziel ist ein modularer Unterbau, damit neue Features später
nur noch eingehängt werden müssen.

## Architektur

- **Shell:** Kopfleiste (Titel + Hinweis), Hauptbereich, Fußleiste – wie im Startseiten-Editor.
- **Rail links:** Navigation aus der `MODULES`-Registry.
- **Content:** alle Sektionen der Übersicht.
- **ViewPane:** Sub-Views öffnen sich darüber, statt neue Tabs zu öffnen; eine View ist
  immer `openView(titel, build)` mit einheitlichem Zurück-Button.
- **Fokus-Engine:** geometrische Pfeil-Navigation über `focusables` / `viewFocus`,
  `setFocus()` als einziger Weg, Fokus zu setzen.
- **IPC:** UI → Rust als String-Command `cc:<aktion> <arg>`; Rust → UI als ein JSON via
  `profox.showUserSpace(data)`.

## Modularitäts-Regeln

1. **Eine View = ein Registry-Eintrag.** Neue Views nur über `MODULES` hinzufügen
   (`{ id, label, icon, open, rail?, tile? }`), nie als Sonderfall im Shell-Code.
2. **Eine Komponente = eine Implementierung.** `vRow`, `vBtn`, `vIconBtn`, `vInput`,
   `tile`, `heading`, Empty-State. Keine dritte Variante desselben Rows.
3. **Eine Command-Quelle.** Jede Aktion ist ein `cc:*`-Command, der genau in
   `handle_chrome` behandelt wird – kein `evaluate_script`-Bypass, keine versteckten Kanäle.
4. **Eine Datenquelle pro View.** Jede View liest nur die Felder, die sie braucht; fehlende
   Felder ergänzt `show_user_space()` im Rust-Teil, nicht per DOM-Wildwuchs.
5. **Ein Design-Vokabular.** Islands 10px, Controls 8px / 28–32px, `--layer`-Zustände,
   Akzent nur aktiv, Montserrat, 12–13px Text.
6. **Ein Fokus-Pfad.** Jedes interaktive Element ist `button`/`input`/`a`, in
   `focusables` bzw. `viewFocus` registriert, mit `aria-label` wenn icon-only.
7. **Module abschaltbar.** Jede View hängt an `moduleOn(id)`; wer eine View deaktiviert,
   darf keine Reste im UI hinterlassen.
8. **Module bringen eigene Einstellungen mit.** Ein Eintrag kann `settings(ctx)` definieren;
   das Einstellungen-Menü hängt sie als eigene Sektion automatisch an (z. B. Downloads).

## Bestehende Views (alle perfektionieren)

| View | Aufgabe |
|------|---------|
| Übersicht | Tabs, Sektionen, Schnellaktionen |
| Tabs | Liste, aktivieren, schließen |
| Verlauf | Einträge öffnen, löschen |
| Downloads | aktive/fertige Downloads, Befehle |
| Apps | installierte Web-Apps öffnen/entfernen |
| Passwörter | PIN-Entsperrung, Karten, bearbeiten, kopieren, Breach-Check |
| Extensions | Liste, Ordner öffnen |
| Userscripts | Lokale Userscripts, User-CSS und App-Theme (an/aus, importieren, bearbeiten, löschen, Akzent-Override) |
| Module | Ein-/Ausblenden |
| Einstellungen | Startseite, Vollbild, Torrent-Proxy |
| Profil | Benutzer, Datenverzeichnis, Version, Update, Aussprache |
| Entwickler | Toasts, Panels, lokale Daten, Info |
| Lesezeichen | bereits reworked – unverändert lassen |

Hinweis (27.12.2026): Die Seitenleiste und die Widgets-View im User Space wurden auf Nutzerentscheidung komplett entfernt. Die Startseiten-Widgets (`ui/start.html`, `ui/widgets.js`) bleiben bestehen.

## Datenprotokoll

- Ein Payload pro Öffnen: `tabs, downloads, torrents, torrentProxy, users, bookmarks,
  history, apps, accent, user, dataDir, version, extensions, allCreds, backup,
  importBrowsers, view, barH, update`.
- Ergänzen, wenn eine View es braucht (z. B. `layout`, `presets`, `header` aus `start.json`)
  – immer rückwärtskompatibel optional.
- Aktionen sind idempotente Commands; die UI re-rendert erst nach Antwort von Rust.

## Qualitätskriterien

- Keine klickbaren `div`s, jeder Icon-Button mit Label, Fokusring überall sichtbar.
- Escape schließt Ebene für Ebene; Fokus kehrt nach dem Schließen zum Auslöser zurück.
- Reduced Motion respektiert; keine `transition: all`.
- Kein Rebuild aller Views bei einer Aktion, wenn nur eine View betroffen ist.
- Kontrast ≥ 4,5:1 Text, ≥ 3:1 Controls (hell und dunkel).

## Backlog (vermerkt, nicht jetzt)

- **Workspaces / Session-Restore:** gespeicherte Tab-Sets öffnen.
- **Shortcut-Editor:** Keybindings anpassen. → umgesetzt (Welle 2, Aufgabe 7): zentrale Tabelle in
  `src/shortcuts.rs`, Editor-View „Shortcuts", siehe Abschnitt „Shortcuts & Maus-Gesten".
- **Appearance-Editor:** Akzent, Dichte, Font, Radius – verlinkt mit den Startseiten-Header-Einstellungen.
- **Sync & Profil-Export/Import:** → Datei-Sync umgesetzt (Welle 2, Aufgabe 10): Lesezeichen, Workspaces (ohne Tabs), Startseiten-Einstellungen (ohne Suchverlauf) und Whitelist-Einstellungen über `<sync_dir>\glassea-sync.json`; **keine Passwörter/PIN/Bitwarden/Credentials/Downloads/Verlauf/Session-Tabs**. E2E-/Konto-Sync und verschlüsselter Passwort-Export bleiben Backlog.
- **Command-Palette erweitern:** jede Aktion der App durchsuchbar. → umgesetzt (Welle 2, Aufgabe 6): zentrale Registry in `ui/chrome.html`, siehe Abschnitt „Kommandopalette“.
- **Notification-Center:** Toasts nachlesbar machen.
- **AI-Assistent-View:** KI-Adresse als eigene View.
- **Erweiterungs-Marketplace:** Extensions suchen/installieren.
- **Update-Kanal:** stable/beta umschaltbar.
- **Start-Layout-Presets-View:** Presets verwalten statt nur im Editor.

## Eigene Shell

Der User Space ist eine eigenständige Shell, nicht nur ein Panel über dem Browser.

- **Eigene Startseite (Home):** Begrüßung/Clock-Row, Schnellaktionen
  (Neuer Tab, Alle Tabs schließen, Reload), zuletzt benutzte Tabs und ein Update-Chip.
- **Eigene Navigation:** Rail (Start, Tabs, Verlauf, Lesezeichen, Downloads, Passwörter, Apps, Module,
  Einstellungen) mit eigenem Fokus-Scope und View-Stack.
- **Eigener Zustand:** View-Historie, Fokus pro View, Suche, Scroll-Position – unabhängig vom Browser-Tab.
- **Eigene Fläche:** darf das Fenster unter der Leiste weitgehend füllen (TV-first); Schließen führt
  zurück in den zuletzt aktiven Browsing-Zustand.
- **Trennung:** Die Browser-Startseite (neuer Tab) bleibt die Web-Einstiegsseite; die User-Space-Home
  ist die Shell-Übersicht darüber – zwei verschiedene Dinge.

### Profil (unten links)

- **Profil-Chip** in der unteren linken Ecke der Shell: Avatar + Name, Fokus-fähig wie alles andere.
- Klick/OK öffnet die Profil-View (bestehende View, aber vollständig):
  - **Name** frei setzbar (Textfeld, gespeichert).
  - **Profilbild** aus einer Bilddatei wählen (PNG/JPG/SVG) oder Emoji + Farbe als Alternative.
  - Vorschau des Avatars, „Entfernen“ und „Zurücksetzen“.
- **Persistenz:** `profox-data/profile.json` (`{ name, avatar }`), Avatar als Datei im Datenverzeichnis
  (kein Base64-Blob im JSON); im User-Space-Payload als `profile` enthalten.
- **Commands:** `cc:profilset <name>` und `cc:profileavatar` (Dateiauswahl über Rust-Dialog),
  Ergebnis kommt als neuer Payload zurück.
- Default: Windows-Benutzername, Avatar = Initial in Akzentfarbe.

### Import

- Einstellungen → **Import-Button** öffnet die Sub-View „Import“ (kein Sammelsurium an Zeilen im Hauptmenü).
- In der View: **Quell-Browser** als große Karten (Firefox, Chrome, Edge, Brave, Opera, Vivaldi –
  erkannt über `chromium_roots()` / Firefox-Profil, nicht erkannte sind ausgegraut).
- **Was importieren:** Checkboxen für Lesezeichen, Verlauf, Passwörter.
- „Importieren“ sendet `cc:import <browser-id> <flags>`; Rust wählt die passenden Importer und meldet
  das Ergebnis per Toast + aktualisiertem Payload.
- Firefox ist vollständig; Chromium-Passwörter existieren, Chromium-Lesezeichen/-Verlauf folgen.
- Kein automatischer Import beim Start (Windows-Konformität).

## Userscripts, User-CSS & App-Theme (Welle 2)

- **Ablage:** `profox-data\userscripts\<name>.js` + `userscripts.json`, `profox-data\usercss\<name>.css` +
  `usercss.json`, `profox-data\theme.css` + `theme.json` (jeweils max. 256 KiB, JSON atomar, kaputt =
  `*.json.corrupt`).
- **Userscript-Kopf:** `// ==UserScript==`, `// @name`, `// @match` (mehrfach), `// @run-at document-start|document-end`
  (Default `document-end`). Ohne `@match` keine Injektion. `document-start` läuft als Init-Script in `build_tab`
  (URL-Match vor Ausführung), `document-end` nach `Loaded` per `evaluate_script`.
- **User-CSS-Kopf:** `@match <pattern>` oder `/* @match <pattern> */` in den ersten Zeilen (mehrfach).
  Wird nach `Loaded` als `<style id="profox-usercss">` per `textContent` injiziert.
- **App-Theme:** `theme.css` wird in die Leiste (`ui/chrome.html`) und die Startseite nach den eigenen Styles
  injiziert; `theme.json` enthält `enabled` und `accent` (leer = Windows-Akzent). „Neu laden“ liest die Datei
  neu und injiziert sie.
- **Commands:** `cc:userscriptsave`, `cc:userscripttoggle`, `cc:userscriptdelete`, `cc:userscriptimport`,
  `cc:usercsssave`, `cc:usercsstoggle`, `cc:usercssdelete`, `cc:usercssimport`, `cc:themesave`, `cc:themetoggle`,
  `cc:themereload`, `cc:themeaccent`.
- **Trust:** Userscripts haben vollen Seitenzugriff (nur vertrauenswürdige lokale Dateien); nie in der Chrome-/
  User-Space-Webview, also keine Änderung an Glassea-Einstellungen.

## Kommandopalette (Welle 2, Aufgabe 6)

- **Zentrale Registry:** `buildCommandRegistry(ctx)` in `ui/chrome.html` – jeder Eintrag ist
  `{ id, label, keywords, icon, group, run }`. Statische Aktionen (Tabs, Navigation, Darstellung,
  System) liegen dort zentral; Views, dynamische Workspace-Einträge und Modul-Sichtbarkeit
  kommen aus dem User-Space-Payload (`ctx.views`, `ctx.workspaces`, `moduleOn`). Leere Suche zeigt alles
  nach Gruppen, gefilterte Treffer bleiben bei max. 50.
- **Suche:** `ui/palette.js` (eingebettet über `__PALETTE_JS__`) bietet reine Funktionen für
  Subsequenz-Fuzzy-Matching über Label + deutsch/englische Keywords, Sortierung
  exakt > Präfix > Wortanfang > Subsequenz > Keyword, Gruppen in Erstauftreten-Reihenfolge,
  Highlight-Segmente und Kappen des Queries auf 200 Zeichen.
- **Bedienung:** expliziter `activeIndex` (bei neuer Query 0), Pfeil hoch/runter, Enter, Escape, Tab
  zwischen Suche und Liste; der aktive Treffer wird unabhängig vom DOM-Fokus über `aria-selected` und
  Hover-Hintergrund markiert. Browser-Befehle schließen die Palette/User Space vorher, damit der
  Fokus über `focus_active()`/`focus_active_in()` zurück auf die Seite geht; Views öffnen im User Space.
- **Zuletzt verwendet:** Gruppe „Zuletzt verwendet“ bei leerer Suche (max. 5). IDs werden über
  `cc:setsetting palette_recent` in `profile.json` gespeichert (Allowlist bekannter Kommando-IDs,
  Dedupe, 48 Zeichen je ID; leere Liste entfernt den Schlüssel) und zusätzlich in `localStorage`
  gespiegelt. Private Fenster schreiben weder `localStorage` noch Profil.
- **Privates Fenster:** private Fenster haben keinen User Space, Ctrl+K und `#ccbtn`
  öffnen dort `#__profox_palette` mit derselben Registry, aber nur `privateSafe`-Befehlen (keine
  Workspaces, Verlauf, Lesezeichen, Downloads, Passwörter, Extensions, Userscripts, Profil,
  Einstellungen, Daten löschen, Update/Import/Export, User Space, zuletzt geschlossenen
  Tab). Die private Palette nutzt die private Flat-Optik (`--private-surface`, kein
  Schatten, violetter Rahmen-Mix), `--palette-accent` aus `readableAccent(--private)`, eine
  Dokument-weite Escape-/Tab-Falle und `paletteopen`/`paletteclose` für die volle Fensterfläche.
- **Tests:** `scripts/test-palette.mjs` (Node) prüft exakte/Präfix-/Wortanfang-/Subsequenz-/
  Keyword-Sortierung, Gruppen, Highlighting, 50er-Limit, Query-Kappen und Edge Cases; Rust-Test
  `js_palette_parity_via_node` führt ihn in `cargo test` aus, `palette_recent_sanitize_allowlist_limits_and_empty`
  prüft die Backend-Allowlist.

## Shortcuts & Maus-Gesten (Welle 2, Aufgabe 7)

- **Zentrale Tabelle:** `src/shortcuts.rs` (`ACTIONS` = id, Label, Gruppe, Default-Kombination; `GESTURE_ACTIONS`,
  `GESTURE_DEFAULTS`). Abgedeckt sind alle Tastaturaktionen der Leiste (`ui/chrome.html`) und der Seiten
  (`CONTENT_JS`): Tabs (T/W/Shift+T/Shift+A), Split (Alt+Shift+S), privates Fenster (Ctrl+Shift+N),
  Adresse/Finden/Drucken/Reader/Passwörter/Palette (Ctrl+L/F/P/Alt+R/Ctrl+Shift+P/K), Zoom (Ctrl+=/-/0),
  Vollbild (F11), Lesezeichen-Undo (Ctrl+Z), Neu laden (F5 und Ctrl+R),
  Screenshot (Ctrl+Shift+S).
- **Screenshot & Bild-in-Bild:** Ctrl+Shift+S (in der Seite nur bei aktiver Nutzerinteraktion),
  Tab-Rechtsklick oder Kommandopalette „Screenshot (Ctrl+Shift+S)" speichert den sichtbaren Viewport als
  PNG in den Downloads-Ordner (`glassea-screenshot-YYYY-MM-DD-HHMMSS.png`); Toast mit Pfad,
  „Pfad kopieren" und „Ordner öffnen". Bild-in-Bild schaltet das größte laufende Video per Tab-Menü oder
  Palette (`view.pip`) um; auf Start-/internen Seiten ist es ausgeblendet. Details: `docs/SAFETY.md`.
- **Overrides:** `profile.json` → `settings.shortcuts` (`id` → Kombination) und `settings.gestures`
  (`left|right|up|down` → Gesten-Aktion, `""` = keine Aktion). Default, wenn nicht gesetzt; „Zurücksetzen"
  entfernt den Override wieder. Ungültige Overrides/IDs fallen auf den Default zurück. Private Fenster
  übernehmen die Overrides (Init-Script/Push), haben aber keinen Editor und schreiben nichts.
- **Verteilung:** `shortcuts::client_cfg` liefert die gemergten Bindings als JSON (inkl. Konfliktliste) an
  Leiste (`window.__profoxShortcuts`) und Seiten (`window.__profoxShortcutCfg`); Änderungen werden per
  `window.__profoxApplyShortcuts(...)` an alle Webviews gepusht. Das Matchen übernimmt `ui/shortcuts.js`
  (`comboFromEvent`, `buildMap`, `actionFor`, `findConflicts`), identisch in Leiste und Seiten.
- **Editor-View „Shortcuts":** Liste nach Gruppe, je Zeile Aktion, aktuelle Kombination, „Ändern"
  (nächster Tastendruck wird aufgenommen, Escape/Fenster-Blur bricht ab; Statuszeile mit `aria-live`,
  AltGr und Meta werden ignoriert), optional „Zurücksetzen" über `confirmBtn`; Warnung bei doppelten
  Kombinationen (erste Aktion gewinnt zur Laufzeit, verdrängte Einträge werden als „wird ignoriert"
  markiert) und bei der Aufnahme selbst. Einzelzeichen sind mit Rust identisch erlaubt (ASCII-Grafik
  inkl. Shift-Symbole wie `!`, deutsche Umlaute, `+` → `=`; `Ctrl+Shift+=` ist als eigene Alternative
  zum Vergrößern belegt). Bearbeitungskombinationen (Ctrl+C/V/X/A/Y, Alt+F4, F12, Shift+Tab, Shift-only)
  werden abgelehnt; F5/F11/Ctrl+W sind erlaubt, aber als browserreserviert gekennzeichnet. Globale
  Reset-Buttons erscheinen nur bei Abweichung. Abschnitt „Maus-Gesten" mit 4 Selektoren (Standard +
  „geändert"-Kennzeichnung, per Pfeilen/Enter/`showPicker()` bedienbar).
- **Maus-Gesten:** Rechtsklick-Ziehen in Seiten (nicht in der Leiste). Ab der Mindestbewegung
  (`gestureMinMove` aus dem Payload, Default 16 px) erscheint ein SVG-Pfad-Overlay in Akzentfarbe mit
  dunklem Halo (Kontrast auf hellen Seiten) und blendet nach dem Loslassen aus; mit
  `prefers-reduced-motion` sofort ohne Animation. Normaler Rechtsklick ohne Ziehen öffnet weiter das
  Seiten-Kontextmenü; Escape bricht die Geste ab und unterdrückt das Menü, Fenster-Blur und iframe-Verlassen
  brechen ebenfalls ab. Default: links = Zurück, rechts = Vorwärts, hoch = Neuer Tab, runter = Tab
  schließen. v1 erkennt Richtungssegmente (max. 3), aber nur einzelne Richtungen haben eine Aktion;
  Sequenzen wie runter-dann-hoch bleiben absichtlich ohne Aktion.
  Aktionen laufen über die bestehenden Content-IPC-Kommandos (`back`, `forward`, `reload`, `home`,
  `newtab`, `closetab`, `reopenclosed`, `findbar`, `tabsearch`, `fullscreen`, `cc:reader`), tab- und
  fensterbezogen auf den sendenden Tab. Ctrl+N und Ctrl+E sind bewusst nicht belegt (nur Strg+Shift+N).
- **Tests:** `src/shortcuts.rs` (Tabellen-Merge, Konflikte, Validierung/Reset, Gesten-Richtung,
  gemeinsame Fälle `scripts/shortcuts-cases.json`) und `scripts/test-shortcuts.mjs` (Node-Test der
  JS-Matcher-/Gestenlogik, in `cargo test` über `js_shortcuts_parity_via_node`).

## Bitwarden-Autofill (Welle 2, Aufgabe 9, v0)

- **Einstellungen → Bitwarden:** „Bitwarden-Autofill“ An/Aus (`settings.bitwarden`, Default aus) und „Pfad zur Bitwarden CLI“ (`settings.bitwarden_path`, leer = `bw` aus PATH). Beide über `cc:setsetting`; „Sperren“ sendet `bwlock` aus der Leiste und verwirft die In-Memory-Session.
- **Login-Menü:** Bei aktiviertem Autofill zeigt das Autofill-Menü über dem Passwortfeld einen Abschnitt „Bitwarden“ (nur in nicht-privaten Fenstern). Fehlt `bw`, steht dort „Nicht verfügbar: Bitwarden CLI nicht verfügbar: bw“; bei gesperrtem Vault erscheint „Bitwarden entsperren…“; entsperrt werden je Eintrag Name und Benutzername angezeigt. Ein Klick füllt Benutzername und Passwort nur in den Tab, der das Menü geöffnet hat (Einmal-Freigabe + exakte Origin inkl. Schema/Port).
- **Master-Passwort-Dialog:** `#__profox_bw` liegt modal über dem ganzen Fenster, mit Fokusfalle (Tab/Shift+Tab), Escape/„Abbrechen“, Enter nur im Input und „Wird geprüft…“ (aria-live) während `bw unlock --raw` läuft. Das Passwort wird weder gespeichert noch geloggt.
- **Session:** bleibt nur im Speicher des Prozesses (Idle-Timeout 10 Minuten); Schließen des besitzenden Fensters oder Abschalten verwirft sie. In `profile.json` stehen nur die beiden Einstellungen, keine Secrets.

## Sync (Welle 2, Aufgabe 10)

- **Datei-Sync, kein Server:** In den Einstellungen unter „Sync“ den Pfad zum Sync-Ordner eintragen (Label „Sync-Ordner“, kein Datei-Dialog) und „Speichern“ klicken; der Ordner muss existieren. Darunter „Jetzt synchronisieren“ startet den Lauf im Hintergrund („Synchronisiere…“, Button währenddessen gesperrt), die Statuszeile zeigt Ergebnis/Fehler und den letzten Sync-Zeitpunkt (fällt beim Öffnen auf `exported` der Remote-Datei zurück). Die Einstellungs-View bleibt dabei offen.
- **Datei:** `<sync_dir>\glassea-sync.json` (atomar über eindeutige Temp-Datei pro Schreibvorgang, max. 20 MiB). Bundle: `{ version: 1, device, exported, bookmarks, workspaces, startcfg, settings }`.
- **Was synchronisiert wird:** Lesezeichen (Vereinigung per normalisierter URL), Workspaces (nur neu fehlende IDs, ohne Tab-Listen), Startseiten-Konfiguration (ohne `searches`, RSS nur `http(s)`) und Whitelist-Settings (`search`, `uebersetzer_url`, `vertikale_tabs`, `https_only`, `altpeek`, `sitzung_wiederherstellen`, `palette_recent`, `shortcuts`, `gestures`).
- **Was nie synchronisiert wird:** Passwörter, PIN, Bitwarden-Session/-Einstellungen, Credentials, Downloads, Verlauf, Session-Tabs, Suchverlauf. Private Fenster haben keinen Sync-Zugriff.
- **Fehler:** Kaputte oder zu große Remote-Datei wird als `glassea-sync.json.corrupt` (bzw. `.corrupt.1`, …) gesichert und der Sync bricht mit Fehlermeldung ab. Fehler erscheinen als Toast und in der Statuszeile in Danger-Farbe.

## TV-First Skala (verbindlich)

Der User Space ist ein TV-UI: große Karten, große Panels, große Buttons. Kein kompakter Desktop-Stil.

- **Panel:** wächst mit – fast bildschirmfüllend unter der Leiste (mind. ~92vw × ~88vh), Rand 24px (Overscan).
- **Typo:** Basis 16px, View-Titel 28–34px, Karten-Titel 20–24px, Meta 14–16px, nie unter 13px.
- **Ziele:** interaktive Elemente ≥ 56px hoch, Cards ≥ 240px breit (`grid minmax(260px, 1fr)`),
  Rail-Einträge 56px, Rail 220px breit.
- **Abstände:** 16–24px, Panels und Dialoge großzügig (min. 900px).
- **Fokus:** 3–4px Ring + leichte Skalierung (1.02), ohne Layout-Shift; immer genau ein Fokus sichtbar.
- **Dichte:** bewusst weniger – max. ~5–6 Karten pro Reihe, Listenzeilen 56px statt 32px.
- **Kein Compact-Fallback:** die TV-Skala ist der Standard, auch im Desktop-Fenster.

## Audit-Stand (20.12.2026)

- UX-Audit aller Views außer Lesezeichen: **5× P1, 28× P2, 45× P3**
  (`C:\Users\swirs\AppData\Local\Temp\opencode\fanout\uspace\ux-audit.md`).
- P1-Kern: Palette folgt dem OS-Schema statt der Leisten-Theme-Klasse (Light-Kontrast ~3,3:1),
  Akzent-Default auf hellen Flächen unsichtbar (~1,5:1), Tab-Trap erreicht unsichtbare Controls
  hinter `viewPane`, Passwort-Löschen ohne Bestätigung, Module ordnen per Pfeil-Buttons
  statt Shared-DnD.
- Regel: erst die P1/P2 abarbeiten, dann Backlog-Features.

## Wellen zur Perfektionierung

1. Konsistenz-Pass aller Views (gleiche Komponenten, Design-Sprache) – läuft.
2. UX-Audit-Befunde (Fokus, Tastatur, ARIA, Empty-States) abarbeiten.
3. Rust-Datenprotokoll bereinigen (fehlende/überflüssige Felder, Commands decken sich mit der UI).
4. Performance: nur betroffene View re-rendern, große Listen virtualisieren.
5. Backlog-Features erst danach – einzeln, modular, mit Tests.
