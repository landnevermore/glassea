<p align="center"><img src="assets/brand/repo-logo.png" width="128" alt="Glassea"></p>
<h1 align="center">Glassea</h1>
<p align="center">Schlanker Browser für Windows auf Basis der WebView2-Runtime – Rust-Shell statt mitgelieferter Engine.</p>

## Was drin ist

- Eigene Tab-Leiste, Adressleiste und Startseite (WYSIWYG-Editor auf 12-Spalten-Raster)
- TV-großer User Space als eigene Shell: Home-Karussells, Rail-Navigation, Einstellungen, Verlauf, Lesezeichen, Passwörter, Downloads, Apps, Extensions
- Chrome-/Edge-Extensions aus dem Chrome Web Store
- Download-Pill mit Quickview in der Leiste
- Gemeinsame Drag-&-Drop-Engine für Tabs, Widgets und Startseite
- Selbst-Update über GitHub Releases

## Entwicklung

```powershell
cargo build
cargo run
```

Voraussetzung: Windows mit WebView2-Runtime (bei aktuellem Edge bereits vorhanden) und Rust.

## Dokumentation

Planung, Entscheidungen und Spezifikationen liegen in [`docs/`](docs/), Änderungen in [`CHANGELOG.md`](CHANGELOG.md).

## Logo

Das Globus-Logo liegt in `assets/brand/` (`glassea-logo.svg` als Master, `repo-logo.png` für GitHub, `discord-avatar.png` als Discord-Avatar). Das frühere Wellen-Logo ist unter `assets/brand/glassea-logo-old.svg` archiviert.
