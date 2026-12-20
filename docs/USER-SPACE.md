# User Space – Gesamtkonzept

Status: Grundbasis. Alles, was heute existiert, wird perfektioniert; neue Ideen werden nur
vermerkt (Backlog), nicht gebaut. Ziel ist ein modularer Unterbau, damit neue Features später
nur noch eingehängt werden müssen.

## Architektur

- **Shell:** Kopfleiste (Titel + Hinweis), Hauptbereich, Fußleiste – wie im Startseiten-Editor.
- **Rail links:** Navigation aus der `MODULES`-Registry.
- **Content:** alle Sektionen und Widgets der Übersicht.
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
   `tile`, `wLine`, `heading`, Empty-State. Keine dritte Variante desselben Rows.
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
| Übersicht | Tabs, Widgets, Sektionen, Schnellaktionen |
| Tabs | Liste, aktivieren, schließen |
| Verlauf | Einträge öffnen, löschen |
| Downloads | aktive/fertige Downloads, Befehle |
| Apps | installierte Web-Apps öffnen/entfernen |
| Passwörter | PIN-Entsperrung, Karten, bearbeiten, kopieren, Breach-Check |
| Extensions | Liste, Ordner öffnen |
| Widgets | Startseiten-Widget-Belegung, KI-Adresse |
| Module | Ein-/Ausblenden |
| Einstellungen | Startseite, Vollbild, Torrent-Proxy |
| Profil | Benutzer, Datenverzeichnis, Version, Update, Aussprache |
| Entwickler | Toasts, Panels, lokale Daten, Info |
| Lesezeichen | bereits reworked – unverändert lassen |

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
- **Shortcut-Editor:** Keybindings anpassen.
- **Appearance-Editor:** Akzent, Dichte, Font, Radius – verlinkt mit den Startseiten-Header-Einstellungen.
- **Sync & Profil-Export/Import:** Einstellungen, Layout und Passwörter (verschlüsselt) übertragen.
- **Command-Palette erweitern:** jede Aktion der App durchsuchbar.
- **Notification-Center:** Toasts nachlesbar machen.
- **AI-Assistent-View:** KI-Adresse aus den Widgets als eigene View.
- **Erweiterungs-Marketplace:** Extensions suchen/installieren.
- **Update-Kanal:** stable/beta umschaltbar.
- **Start-Layout-Presets-View:** Presets verwalten statt nur im Editor.

## Eigene Shell

Der User Space ist eine eigenständige Shell, nicht nur ein Panel über dem Browser.

- **Eigene Startseite (Home):** Begrüßung/Clock-Row, horizontale Widget-Rows (Carousel), Schnellaktionen
  (Neuer Tab, Alle Tabs schließen, Reload), zuletzt benutzte Tabs und ein Update-Chip.
- **Eigene Navigation:** Rail (Start, Tabs, Verlauf, Lesezeichen, Downloads, Passwörter, Apps, Module,
  Einstellungen) mit eigenem Fokus-Scope und View-Stack.
- **Eigener Zustand:** View-Historie, Fokus pro View, Suche, Scroll-Position – unabhängig vom Browser-Tab.
- **Eigene Fläche:** darf das Fenster unter der Leiste weitgehend füllen (TV-first); Schließen führt
  zurück in den zuletzt aktiven Browsing-Zustand.
- **Trennung:** Die Browser-Startseite (neuer Tab) bleibt die Web-Einstiegsseite; die User-Space-Home
  ist die Shell-Übersicht darüber – zwei verschiedene Dinge, aber dieselbe Widget-Registry.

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
  hinter `viewPane`, Passwort-Löschen ohne Bestätigung, Widgets/Module ordnen per Pfeil-Buttons
  statt Shared-DnD.
- Regel: erst die P1/P2 abarbeiten, dann Backlog-Features.

## Wellen zur Perfektionierung

1. Konsistenz-Pass aller Views (gleiche Komponenten, Design-Sprache) – läuft.
2. UX-Audit-Befunde (Fokus, Tastatur, ARIA, Empty-States) abarbeiten.
3. Rust-Datenprotokoll bereinigen (fehlende/überflüssige Felder, Commands decken sich mit der UI).
4. Performance: nur betroffene View re-rendern, große Listen virtualisieren.
5. Backlog-Features erst danach – einzeln, modular, mit Tests.
