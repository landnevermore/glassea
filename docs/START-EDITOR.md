# Startseiten-Editor (Spec)

Ziel: die Startseite perfektionieren. Bearbeiten ohne die echte Seite anzufassen, auf einem
Skeleton-Nachbau, mit Grid, Resize, freier Anordnung und eigenen Widgets aus Katalog + Konfiguration.

## Modell

- `CFG.layout`: Liste von Items `{ id, type, cell: { x, y, w, h }, config }` (Grid-Einheiten).
- Widget-Registry in `ui/start.html`:
  `WIDGETS = { weather, popular, searches, news, bookmarks, clock, note, links, rss }`
  je Typ `render(item)`, `defaults()`, `configFields()`.
- Die Startseite rendert ausschließlich aus `CFG.layout`.
- Migration: bestehendes `sections` / `widgets` / `tiles` wird beim ersten Start in `layout` übersetzt.

## Grid & Symmetrie

- 12-Spalten-Grid, Zeilenhöhe 88px, Gap 16px, Container zentriert (max-width 1500px).
- Items rasten in ganze Zellen; Resize über Ecken/Handles in ganzen Zellen.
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
- Overlay: Skeleton-Nachbau als Drahtgitter auf dem Grid, jeder Block mit Titel und Größen-Badge.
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
2. Grid + Skeleton-Editor (Drag, Resize, Snap, Symmetrie, Kollisionen).
3. Palette, Konfigurationsdialog, eigene Widgets.
4. Undo/Redo, Layout-Presets, Tastatur-Bedienung, Reduced Motion.

## Akzeptanz

- Der Editor ändert nichts, bevor „Übernehmen“ gedrückt wurde.
- Jede Anordnung ist symmetrisch: Zeilen zentriert, Breiten links/rechts der Mitte ausgeglichen.
- Layout überlebt Neustart (`profox-data/start.json`).
- Bestehende Layouts werden migriert, nichts geht verloren.
