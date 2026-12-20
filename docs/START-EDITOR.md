# Startseiten-Editor (Spec)

Ziel: die Startseite perfektionieren. Bearbeiten ohne die echte Seite anzufassen, auf einem
WYSIWYG-Editor (1:1-Kopie der Startseite) mit Grid, Resize, freier Anordnung und eigenen Widgets aus Katalog + Konfiguration.

## Modell

- `CFG.layout`: Liste von Items `{ id, type, cell: { x, y, w, h }, config }` (Grid-Einheiten).
- Widget-Registry in `ui/start.html`:
  `WIDGETS = { weather, popular, searches, news, bookmarks, clock, note, links, rss }`
  je Typ `render(item)`, `defaults()`, `configFields()`.
- Die Startseite rendert ausschließlich aus `CFG.layout`.
- Migration: bestehendes `sections` / `widgets` / `tiles` wird beim ersten Start in `layout` übersetzt.

## Grid & Symmetrie

- 12-Spalten-Grid, Zeilenhöhe 88px (fix, `grid-auto-rows`), Gap 16px, Container zentriert (max-width 1500px).
- Items rasten in ganze Zellen; Resize über Ecken/Handles in ganzen Zellen.
- **Kein Anschneiden:** Widgets füllen exakt ihre Zellen (`height: 100%`, `min-height: 0`, kein festes
  118px-Minimum), `overflow: hidden` nur als Sicherheitsnetz. Mindestgrößen pro Typ richten sich
  nach dem Inhalt, das Größen-Dropdown bietet nur Größen ab der Mindestgröße an.
- **Größe ziehen:** Ecke unten rechts am Widget, rastet in Zellen ein, Mindestgröße pro Typ.
- **„Anordnen“-Button** packt alles neu: Reihenfolge bleibt, Zeilen zentriert, keine Lücken.
- **Größen-Ladder (bewusst beschränkt):** 2×1, 2×2, 4×1, 4×2, 4×4, 6×2, 6×4, 12×1, 12×2, 12×4
  – nur gerade Breiten, keine krummen Zwischengrößen. Weniger Optionen = weniger Möglichkeitsraum,
  eine Zeile zu zerreißen.
- Jede Größe bekommt eine eigene Darstellung (`data-sz` = xs/s/m/l/xl): kleine Größen zeigen nur den
  Kerninhalt, größere blenden Details und Listenzeilen dazu – kein gestrecktes Einheits-Layout.
- **Symmetrie-Regeln (verbindlich):**
  1. Jede Zeile wird horizontal zentriert – links und rechts immer gleich viel Freiraum.
  2. Mittellinie sichtbar im Editor; eine Zeile gilt als balanciert, wenn die Breiten links und
     rechts der Mitte übereinstimmen. Unbalancierte Zeilen werden dezent markiert.
  3. Resize wächst standardmäßig symmetrisch um die Item-Mitte; `Alt` hält eine Kante fest.
  4. Ungerade Zeilenbreiten sind verboten: Items belegen immer eine gerade Spaltenzahl,
     volle Breite (12) ist automatisch symmetrisch.
  5. Kollisionsauflösung: betroffene Items weichen nach unten aus, nie Überlappung.
- Snap-Vorschau und Einrasten beim Ziehen und Resizen.

## Editor-Modus

- Stift-Icon unten rechts (fix, immer erreichbar); die echte Startseite bleibt unberührt.
- Overlay: 1:1-WYSIWYG-Kopie der Startseite (echte Widgets/Optik) mit Bearbeitungsrahmen, Handles und Größen-Badge; die echte Seite bleibt unberührt.
- Aktionen: ziehen, resizen, duplizieren, löschen, hinzufügen (Palette), konfigurieren.
- Palette rechts: alle Katalog-Typen mit Default-Größe.
- „Neu erstellen“: Typ, Titel, Größe und Konfiguration (z. B. Notiztext, Link-Liste, RSS-URL).
- `Übernehmen` schreibt `CFG.layout` via `startcfg` nach `profox-data/start.json`;
  `Abbrechen` verwirft; Undo/Redo im Editor.
- Tastatur: Pfeile bewegen, `Shift`+Pfeile resizen, `Entf` löschen, `Strg+Z` / `Strg+Y` Undo/Redo.

## Eigene Widgets (Katalog + Konfiguration)

- Typen: `note`, `links`, `rss`, `clock`, `weather`, `bookmarks`, `news`, `popular`, `searches`.
- Kein freies HTML/JS – nur Titel, Größe und die Konfigurationsfelder des Typs.

## Phasen

1. Layout-Modell + Registry + Migration + Rendering der Startseite.
2. Grid + WYSIWYG-Editor (Drag, Resize, Snap, Symmetrie, Kollisionen).
3. Palette, Konfigurationsdialog, eigene Widgets.
4. Undo/Redo, Layout-Presets, Tastatur-Bedienung, Reduced Motion.

## Akzeptanz

- Der Editor ändert nichts, bevor „Übernehmen“ gedrückt wurde.
- Jede Anordnung ist symmetrisch: Zeilen zentriert, Breiten links/rechts der Mitte ausgeglichen.
- Layout überlebt Neustart (`profox-data/start.json`).
- Bestehende Layouts werden migriert, nichts geht verloren.

## Design-Sprache: Startseite = Main-Leiste

Verbindlich: Die Startseite sieht aus wie die Buttons der Main-Leiste – das ist das Hauptdesign.
Die Leisten-Optik ist in `ui/chrome.html` definiert und wandert als gemeinsame Komponenten in `ui/theme.css`.

- **Islands statt Karten:** `background: var(--layer); border: 1px solid var(--stroke); border-radius: 10px;
  backdrop-filter: blur(22px) saturate(1.35); box-shadow: 0 2px 10px rgba(0,0,0,.18), inset 0 1px 0 rgba(255,255,255,.05)`.
- **Radien:** 8px für Buttons/Controls, 10px für Islands. Keine 18–24px-Karten mehr.
- **Größen:** Controls 28–32px hoch, Icons 14–16px, Basisschrift 12–13px (wie `#url` und Tabs).
- **Zustände:** transparent → `--layer` (Hover) → `--layer-press` (Aktiv); Akzent nur für aktiven Zustand, Favoriten und Fokus.
- **Gruppierung:** zusammengehörige Controls in einem Island (`#actions`, `#winbtns`, `#navpill`-Muster), nicht jedes Element einzeln.
- **Selektoren:** aktives Element mit Akzent-Linie oben (wie `.tab.active::after`).
- Konkret: Hero-Suche im `#bar`-Makeup (radius 10px statt 999px), Kacheln/Widgets als Islands,
  Sektions-Titel wie die Tab-Leiste, Buttons wie `.btn` / `.nav`.

## Roadmap zur perfekten Startseite

1. **Design-Angleichung:** Islands, Radien, Größen, Zustände aus der Main-Leiste übernehmen
   (gemeinsame Klassen in `theme.css`), Startseite komplett umstellen.
2. **Layout-Modell + Editor:** Registry, Migration, Grid, WYSIWYG-Editor, Resize, Symmetrie (Issue #1).
3. **Widget-Katalog:** Notizen, Links, RSS, Uhr, Wetter, Lesezeichen, Nachrichten, Meistbesucht, Zuletzt gesucht
   – alle über Katalog + Konfiguration, kein freies HTML/JS.
4. **Suche & Vorschläge:** Verlauf, Lesezeichen und Such-Kürzel (`!g`, `!w`) in einer Vorschlagsliste,
   KI-Adresse wie im User Space.
5. **Presets & Profile:** mehrere Layouts speichern/wechseln, Layout pro Profil, Zurücksetzen.
6. **Politur:** Performance (lange Listen), Kontrast, Fokus, Reduced Motion, leere Zustände.

Reihenfolge: 1 vor 2, weil der Editor die Design-Komponenten direkt mitbenutzt.

## Kopfzeile anpassbar

- `CFG.header = { greet, showGreet, showClock, showDate, font }`, gespeichert wie der restliche Startseiten-State.
- `greet`: eigener Begrüßungstext (leer = automatisch nach Tageszeit).
- `showGreet` / `showClock` / `showDate`: einzeln ein-/ausblendbar.
- `font`: Montserrat (gebündelt), Segoe UI Variable (System), Consolas (Mono), Georgia (Serif) – alles offline verfügbar, kein Download.
- Konfiguration im Editor über eine „Kopfzeile“-Gruppe in der Palette; Änderungen gelten nach „Übernehmen“.

## Widget-Katalog (Brainstorm, priorisiert)
Erste Ausbaustufe (Katalog + Konfiguration):
- `note` Notizzettel · `links` eigene Link-Liste · `rss` Feed · `clock` Uhr/Datum · `weather` Wetter
- `bookmarks` Lesezeichen · `downloads` aktiv/zuletzt · `news` Quellen · `popular` / `searches` (bestehend)

Danach: Kalender, To-do, Timer/Pomodoro, Rechner, QR-Code, Passwort-Generator, System (CPU/RAM),
Update-Status, Tabs, Verlauf, Apps, Zwischenablage, Wallpaper, Musik-Player.

UI dazu: Palette mit Suche/Kategorien, Konfigurationsdialog pro Widget, Größen 1×1 / 2×1 / 2×2 / 4×2,
Layout-Presets (Minimal / Arbeit / Voll), Zurücksetzen, Undo/Redo und Live-Vorschau im Editor.
