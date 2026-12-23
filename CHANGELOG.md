# Changelog

All notable changes to this project are documented here.
Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versions follow [SemVer](https://semver.org/).

## [Unreleased]

## [0.6.1] - 2026-12-23

### Fixed
- Die Windows-Suche öffnete die PWA-Verknüpfung statt des Browsers: eine mitgegebene URL gewinnt jetzt über `--app`.

## [0.6.0] - 2026-12-23

### Security
- Der Passwort-Store wird beim Start geladen; ist er nicht lesbar, ist Speichern gesperrt (sonst hätte der nächste Save alle alten Passwörter überschrieben). `save_store` meldet Fehler statt sie zu verschlucken.
- `cc:extremove` akzeptiert nur noch direkte Unterordner des Extensions-Ordners (canonicalized) – `..` kann das Profil nicht mehr löschen.
- Content-IPC: `startcfg` nur von der eingebauten Startseite, `extinstall` nur von der Chrome-Web-Store-Domain.
- Kein cmd.exe mehr für Download-Dateinamen und `openExternal`: `ShellExecuteW` statt Kommandozeilen-Injection.
- Extension-Manifest-Pfade (Icon, `managed_schema`) dürfen den Extension-Ordner nicht verlassen; Icon-Read auf 1 MiB begrenzt.
- CRX-Header-Längen werden geprüft statt zu paniken (kein Slice außerhalb der Datei).
- Tab-Gruppen-Chips bauen ihr DOM mit `createElement`/`textContent` statt `innerHTML` (XSS im privilegierten Chrome-Webview).
- Links aus Fremddaten (Widget-Links, Feed-Karten, Such-Vorschläge, Startseiten-Tiles) werden nur bei http(s) verlinkt.

### Fixed
- `storeGet`/`storeSet` riefen sich selbst auf – Einstellungen im User Space werden jetzt wirklich gespeichert.
- Tastatur-Reorder (Alt+Pfeile) auf Tabs wirft keine TypeError mehr.
- JSON-Stores (bookmarks, pwa, downloads, history, profile, start.json) schreiben atomar; kaputte Dateien werden als `.corrupt` behalten statt still überschrieben.

### Removed
- KI-Modul im User Space (KI-Adresse, KI-Widget) – Produktentscheidung: Glassea ist kein AI-Browser.

## [0.5.0] - 2026-12-23

### Added
- Download quickview in the toolbar: while a download runs the User Space pill grows a download icon with a progress ring; the popout lists the downloads with icon actions (pause, cancel), a per-entry "open when done" toggle (click the entry) and a full-width "Alle Downloads" button.
- The download icon stays after a finished download until the popout was opened once.
- Downloads in the User Space as one list with filename, progress bar and speed, grouped by date, with a search field and a time filter.
- Extensions: Chrome Web Store integration (the store's install button is taken over, or paste an ID/link), localized extension names from `_locales`, and cards with the extension's own icon, description, version and manifest version.
- Extensions can be removed from the User Space, and a restart button activates newly installed ones.
- Quick access menu on the User Space pill (right click) opening every main view directly.
- Draggable tab strip: tabs keep their fixed width, so neighbours no longer jump when a title arrives.

### Changed
- The bookmark shelf hot zone now comes from the real bottom edge of the page.
- The Extensions view was reworked in the standard User Space design (grouped sections, full-width actions).

### Fixed
- The CRX download endpoint returned no content; it now uses `acceptformat=crx3`.
- Extensions are registered once per profile instead of on every tab webview, which made AdBlock reopen its promo tabs in a loop.
- Extensions are only re-registered when a new one appears; incomplete extraction is discarded instead of leaving a broken folder.
- The first tab rendered an empty bookmark list.
- The bar background and light/dark state are applied together, so light-to-dark switches no longer stick.
- The tab shadow is no longer clipped by the toolbar.
- The window/taskbar icon and the start-page logo use the new globe mark (archived old logo under `assets/brand/`).

## [0.4.1] - 2026-12-20

### Fixed
- URLs and search terms passed by the Windows shell/search are now opened instead of being ignored.
- The update changelog is collapsed by default and rendered as formatted markdown.

## [0.4.0] - 2026-12-20

### Added
- TV-first User Space shell: home screen with carousel rows, rail navigation, profile chip (name + avatar), active-page marker and a settings view with search, jump chips and module-owned sections.
- Shared widget registry (`ui/widgets.js`) used by both the start page and the User Space.
- Layout templates and personal presets in the start page editor, plus a customizable header (greeting, clock, date, font).
- Canonical widget size ladder with real per-size content variants.
- Manual Firefox import and Glassea registration as a default browser.
- Montserrat SemiBold.

### Changed
- The pointer-based drag & drop engine is shared by tab strip and start page, with spring follow, FLIP, Escape cancel, edge auto-scroll and reduced-motion support.

### Fixed
- A TDZ error in the shared DnD registry that broke tab rendering and the User Space.
- A `localStorage` exception that aborted User Space reordering.
- Stale browser-bar color (re-probed on DOM, scroll, resize and visibility changes, alpha preserved).
- Removed widgets and sections reappearing after a restart; clipped tile hover.
- Coalesced tab pushes and window resizes, debounced suggestion lookups, moved torrent session start off the UI thread and dropped per-tab HTML copies.

## [0.3.0] - 2026-12-20

### Added
- Start page editor: WYSIWYG overlay on a 12-column grid with symmetric resize, palette, per-widget configuration, undo/redo and the layout gallery; the layout persists in `profox-data/start.json`.
- Widget registry and layout model with a one-time migration from the old section/widget/tile order.
- Montserrat (Regular, Medium, SemiBold) bundled as the global browser font.

### Changed
- Drag & drop is now pointer-based with a spring-following ghost, FLIP reordering, Escape cancel, edge auto-scroll and reduced-motion support; the tab strip uses the same shared engine.

## [0.2.0] - 2026-12-20

### Added
- Free arrangement of the start page: sections, widgets and tiles reorderable by drag & drop or Alt+Arrow, persisted in `profox-data/start.json`.
- Grip menu on sections and widgets (move, remove) and a layout gallery (header gear) to restore hidden items.
- Bookmark favicons on start-page tiles, with the letter avatar as fallback.
- Self-update via GitHub Releases: background check and download, User Space banner, install on exit or on demand.
- The update banner shows the release notes, and after a restart the installed changelog is announced.
- `docs/UI-CONVENTIONS.md` documenting the standard drag & drop interaction.
- `scripts/make-icons.ps1` regenerating PNG/ICO/RGBA from the logo SVG.

### Changed
- New brand: wave-only glassy silhouette logo; the start-page favicon is tinted with the Windows accent color.
- One drag & drop system everywhere (edge = insert, middle = swap): tabs, widgets, sections, tiles.

### Fixed
- UI audit P1/P2: keyboard access to tabs, screen-reader announcements for toasts, ARIA roles and labels, dialog focus traps, context-menu keyboard navigation, Escape handling, paste fallback.
- Contrast: control borders (`--control-border`), light-theme faint text, focus rings.
- Layout overflow issues and the wrong ArrowUp entry in the login popover.
- The new-tab button stays next to the last tab.

## [0.1.0] - 2026-12-19

First tagged release of Glassea.

### Added
- Browser shell on WebView2 with tab bar, tab groups (colored, collapsible, drag & drop) and per-page context menus.
- Bookmarks shelf with folders, drag & drop, breadcrumbs and start page.
- Credential manager with password cards, filter bar, autofill for SPA login forms and HIBP breach check.
- Download handling, Firefox profile import and extension listing.
- PWA support and BitTorrent downloads (librqbit).
- Shared toast notification system (`ui/toast.js`) and unified design tokens (`ui/theme.css`).

[Unreleased]: https://github.com/landnevermore/glassea/compare/v0.6.0...main
[0.6.0]: https://github.com/landnevermore/glassea/compare/v0.5.0...v0.6.0
[0.4.1]: https://github.com/landnevermore/glassea/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/landnevermore/glassea/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/landnevermore/glassea/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/landnevermore/glassea/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/landnevermore/glassea/releases/tag/v0.1.0
