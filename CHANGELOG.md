# Changelog

All notable changes to this project are documented here.
Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versions follow [SemVer](https://semver.org/).

## [Unreleased]

## [0.7.0] - 2026-12-27

### Added
- Welle 2, Aufgabe 1: Tab-Schlafen (WebView2 `TrySuspend`/`Resume` nach 5 Minuten, nie aktive oder Ton-Tabs), Tab-Archiv (geschlossene Tabs persistiert in `profox-data/archive.json`, max. 100, nie aus privaten Fenstern, im Tab-Suche-Overlay wieder öffnen/löschen). Die zunächst mitgelieferten vertikalen Tabs wurden am 27.12.2026 auf Nutzerentscheidung komplett entfernt (keine vertikale Tab-Leiste, kein `view.verticaltabs`/Ctrl+Shift+E, kein `cc:setsetting vertikale_tabs`; vorhandene `settings.vertikale_tabs`-Werte in `profile.json` bleiben harmlos liegen und werden ignoriert).
- Welle 2, Aufgabe 2: Split View (`cc:split [tabid]`, Alt+Shift+S, Tab-Rechtsklick-Menü; zwei Panes pro Fenster, 50/50, Tab.pane, aktive Pane per Klick/ Tab-Auswahl). Layout in `layout_geom()` um Pane-Geometrie erweitert; App-Modus und Fullscreen berücksichtigt; Split-Zustand nicht persistiert. Öffentliche Download-Ansichten filtern private Downloads. Tests: `layout_geom_split`, `split_partner_picks_most_recent_other_tab`, `split_normalizes_on_close_and_ends_when_pane_empty`.
- Welle 2, Aufgabe 3: Workspaces/Profile („Isolation pro Space") – `profox-data/workspaces.json` (atomar, max. 10 MiB, max. 50 Workspaces, Standard-Workspace immer vorhanden) speichert `{ id, name, color, tabs: [{url,title,is_start}], active }` plus monotone `next_id`; Umschalter links in der Tab-Zeile (`#wsbtn`, Farbe als Punkt) + User-Space-View „Workspaces" (anlegen, umbenennen, öffnen/umschalten, löschen; Commands `cc:wsadd`, `cc:wsrename`, `cc:wsswitch`, `cc:wsdelete`). Wechsel sichert die Hauptfenster-Tabs im Quell-Workspace und öffnet die des Ziels (bzw. Startseite). Jeder Workspace nutzt ein eigenes WebView2-Profil (`profox-data\webview-ws-<id>`, Standard: `profox-data\webview`) → getrennte Cookies/Speicher/Logins; Leiste läuft in `profox-data\webview-ui`. `session.json` bleibt der Spiegel des zuletzt genutzten Workspace; private Fenster werden nie in `workspaces.json` gespeichert. Wechsel ist gesperrt, solange nicht-private Nebenfenster offen sind (keine Profilmischung). Tests: `workspace_store_ensures_default_and_normalizes`, `workspace_switch_saves_current_and_loads_target`, `workspace_add_rename_remove_rules`, `workspaces_json_marks_active_and_counts_tabs`, `session_save_waits_for_restore_and_preserves_saved_tabs`, `load_workspaces_handles_missing_corrupt_and_oversized`, `workspace_save_tabs_applies_limits_and_switch_guard`.
- Welle 2, Aufgabe 4: Reader-Modus + Übersetzen. Reader-Overlay pro Tab im Shadow DOM (Ctrl+Alt+R, Tab-Rechtsklick, Kommandopalette): heuristische Artikelerkennung (`article`/`main`/größter Textblock, Titel/Autor/Datum), sichere Wiedergabe nur über `textContent` und erlaubte Elemente, serifenbetonte Lesespalte (`min(720px, 68ch)`), A−/A+, Esc, Fokusfalle/Fokus-Rückgabe, Scroll-Sperre, Fokusringe und Forced-Colors. Nicht auf Start-/internen Seiten (Boot-Flag + Toast). Übersetzen v0 als konfigurierbare URL-Vorlage `settings.uebersetzer_url` über `cc:setsetting` (Default `https://translate.google.com/translate?sl=auto&tl=de&u={url}`, Platzhalter `{url}` und `{text}`, Validierung, max. 1024 Zeichen); „Seite übersetzen (an Dienst senden)“ im Tab-Rechtsklickmenü und in der Kommandopalette öffnet die Seite in einem neuen Tab; Reader-Button/Auswahl-Rechtsklick „Übersetzen“ sendet den Text per `translatetext` (Query bei `{text}`, sonst Zwischenablage, max. `TRANSLATE_TEXT_MAX = 2000`). Stale Content-IPC und NavigateNewTab aus geschlossenen Tabs werden verworfen (kein Privacy-Leak in den Verlauf); `translatetext` gibt nur http(s)-Seitenadressen weiter. Tests: `translator_default_uses_page_url`, `translator_text_query_and_clipboard_fallback`, `translator_rejects_unsafe_template_and_empty_target`, `translator_template_validation`, `translator_appends_query_before_fragment_and_cleans_separators`, `translator_truncates_text_on_char_boundary`, `content_js_has_reader_and_translate_wiring`.
- Welle 2, Aufgabe 5: Userscripts + Custom CSS/Themes (Vivaldi/Zen-Boosts-Vorbild) – User-Space-View „Userscripts“ mit drei Abschnitten. Userscripts: `profox-data\userscripts\<name>.js` + `userscripts.json` (`enabled`, `name`, `matches`, `run_at`), Tampermonkey-Kopf (`// ==UserScript==`, `@name`, `@match`, `@run-at document-start|document-end`), ohne `@match` keine Injektion. User-CSS: `profox-data\usercss\<name>.css` + `usercss.json`, Kopf `@match …` oder `/* @match … */`, Injektion nach `Loaded` als `<style id="profox-usercss">` per `textContent`. App-Theme: `profox-data\theme.css` + `theme.json` (`enabled`, `accent`), Injektion nach den eigenen Styles in Leiste und Startseite; Akzent-Override (leer = Windows-Akzent), „Neu laden“ injiziert neu. Import per Pfad, Editor-Textbereich (ohne Syntax-Highlighting), an/aus, löschen; max. 256 KiB je Datei, atomare JSON-Metadaten mit `.corrupt`-Sicherung, Meta-Limit 1 MiB vor dem Einlesen. `document-start`-Init-Scripts werden pro Tab registriert und bei Toggle/Löschen/Bearbeiten per `RemoveScriptToExecuteOnDocumentCreated` ersetzt; `document-end`-Userscripts und User-CSS laufen nur bei passender aktueller Webview-URL. Theme-CSS wird vor Injektion von `@import` und Nicht-`data:`-`url(...)` bereinigt. Tests: `parse_userscript_meta_reads_header_only_and_defaults`, `match_pattern_semantics_shared_cases`, `js_match_parity_via_node`, `parse_usercss_matches_forms`, `slug_id_reserved_names_and_case`, `page_urls_match_normalizes_fragment_case_and_root`, `userscript_store_roundtrip_toggle_edit_delete_and_corrupt`, `oversized_and_unreadable_files_are_shown_blocked_and_meta_preserved`, `case_insensitive_ids_and_meta_mapping`, `oversized_metadata_is_backed_up_before_reading`, `userscript_import_and_size_limit`, `doc_start_and_end_scripts_filter_and_inject`, `usercss_store_and_injection_filter`, `theme_store_corrupt_size_accent_and_inject`, `sanitize_theme_css_removes_external_imports_and_urls`.
- Welle 2, Aufgabe 6: Kommandopalette (Quick Commands à la Vivaldi). Zentrale Kommando-Registry `buildCommandRegistry(ctx)` in `ui/chrome.html` (`{ id, label, keywords, icon, group, run }`) mit allen bisherigen Einträgen plus Tabs/privates Fenster/Tab schließen/zuletzt geschlossen/Tab-Suche/Split, Reader, Übersetzen, Zoom, Drucken, Find, dynamischen Workspace-Einträgen, allen User-Space-Views (Lesezeichen, Verlauf, Downloads, Passwörter, Extensions, Userscripts, Profil, Apps, Autofill, Module, Workspaces, Einstellungen), Daten löschen, Update prüfen, Firefox-Import, Lesezeichen exportieren/importieren, Vollbild, Adressleiste fokussieren. Reine Fuzzy-/Sortierlogik in `ui/palette.js` (über `__PALETTE_JS__` eingebettet, per `scripts/test-palette.mjs` getestet): Subsequenz-Match über Label und deutsch/englische Keywords, Sortierung exakt > Präfix > Wortanfang > Subsequenz > Keyword, Highlighting der Match-Zeichen, max. 50 Treffer, Gruppierung nach `group`, Query-Limit 200 Zeichen. Bedienung mit explizitem `activeIndex`, Pfeilen, Enter, Escape, Tab zwischen Suche und Liste; zuletzt genutzte Befehle als Gruppe „Zuletzt verwendet“ (persistiert als `settings.palette_recent` in `profile.json` über `cc:setsetting`, serverseitig per Allowlist/max. 5/48 Zeichen je ID gehärtet; private Fenster nur In-Memory). Private Fenster öffnen mit Ctrl+K eine eigene Palette (`#__profox_palette`) ohne Workspaces/Profil-/Verlaufs-/Lesezeichen-/Einstellungs-/Import-Befehle, mit Dokument-weiter Escape-/Tab-Falle, eigener privater Flat-Optik und Fokusrückgabe per `focus_active_in`; `paletteopen`/`paletteclose` legen die Chrome-Webview des Nebenfensters modal über das Fenster. Tests: `palette_recent_sanitize_allowlist_limits_and_empty`, `js_palette_parity_via_node` (führt `scripts/test-palette.mjs` mit 32 Node-Tests aus).
- Welle 2, Aufgabe 7: Maus-Gesten + Shortcut-Editor. Zentrale Shortcut-/Gesten-Tabelle in `src/shortcuts.rs` (`ACTIONS` mit id/Label/Gruppe/Default, `GESTURE_ACTIONS`, `GESTURE_DEFAULTS`), reine Matcher-/Gestenlogik in `ui/shortcuts.js` (identisch in Leiste und Seiten). Nutzer-Overrides in `profile.json` unter `settings.shortcuts` bzw. `settings.gestures`, Default ohne Eintrag, Reset per Editor; ungültige Werte/IDs fallen auf Default zurück, Bearbeitungskombis (Ctrl+C/V/X/A/Y, Alt+F4, F12, Shift+Tab, Shift-only) werden abgelehnt, F5/F11/Ctrl+W sind als browserreserviert markiert. User-Space-View „Shortcuts" (Rail/Kachel/Palette): Liste nach Gruppe, „Ändern" nimmt den nächsten Tastendruck auf (Escape/Fenster-Blur bricht ab, AltGr/Meta ignoriert, Statuszeile mit aria-live), Konflikt-Warnung (erste Aktion gewinnt, verdrängte Einträge markiert), bestätigte Einzel-/Global-Resets nur bei Abweichung; Abschnitt „Maus-Gesten" mit 4 Selektoren. Rechtsklick-Ziehen in Seiten (nicht in der Leiste): SVG-Pfad-Overlay in Akzentfarbe mit Halo, ab 16 px Mindestbewegung, normaler Rechtsklick bleibt Kontextmenü; Standard: links Zurück, rechts Vorwärts, hoch Neuer Tab, runter Tab schließen; v1 nur Einzelrichtungen (Sequenzen bis 3 Segmente werden erkannt, aber ohne Aktion). Bindings werden als JSON an Leiste/Seiten ausgeliefert und nach Änderung, Navigation (`UserEvent::Loaded`) und Tab-Resume nachgezogen. Tests: `src/shortcuts.rs` (Merge, Konflikte, Validierung/Reset, Blocklist, Gesten-Richtung), `scripts/test-shortcuts.mjs` mit gemeinsamer Falltabelle `scripts/shortcuts-cases.json` (Event -> Combo -> Rust-`canonical_combo`-Roundtrip, AltGraph/Meta, Umlaute/Shift-Symbole, `gestureMinMove`).
- Welle 2, Aufgabe 8: PiP, Media-Keys, Screenshot. **Screenshot** über WebView2 `ICoreWebView2::CapturePreview` + `CapturePreviewCompletedHandler` (PNG, sichtbarer Viewport), Ziel `SHGetKnownFolderPath(FOLDERID_Downloads)`/`glassea-screenshot-YYYY-MM-DD-HHMMSS.png` (lokale Zeit, Kollisionssuffix, `.png.tmp` + Rename), Shortcut `view.screenshot` (Ctrl+Shift+S) über die zentrale Tabelle `src/shortcuts.rs`, Tab-Rechtsklick (gezielt der angeklickte Tab, wird aktiviert), Kommandopalette, Erfolgs-Toast mit auswählbarem Pfad, Schließen-Button, „Pfad kopieren“/„Ordner öffnen“ und 12 s Standzeit. Härtung: JS sendet den Seiten-Shortcut nur bei `navigator.userActivation.isActive`, Rust begrenzt auf 1/500 ms und 5/Minute pro Tab (stilles Verwerfen), `screenshot` ist als akzeptierte Content-IPC-Klasse dokumentiert, interne Passwort-Seiten gesperrt, stale Toasts geschlossener privater Tabs verworfen. **Bild-in-Bild** (`view.pip`/`cc:pip`): `document.pictureInPictureEnabled`-Check, größtes laufendes `<video>` per `requestPictureInPicture`, Toggle über `exitPictureInPicture`, `__profoxPipPending`-Guard, Start-/interne Tabs ausgeblendet und gesperrt. **Media-Keys**: DOM-`keydown`-Listener für `MediaPlayPause`/`MediaPlay`/`MediaPause`/`MediaStop`/`MediaTrackNext`/`MediaTrackPrevious`/`MediaSeek*` mit OSD/Toast je Taste und Fehlermeldung bei `play()`-Fehlern; ob Windows-Hardware-Media-Tasten bei WebView2 als DOM-Events ankommen, ist offen (sonst wäre `WM_APPCOMMAND` im tao-Fenster nötig, dokumentiert in `docs/SAFETY.md`). Tests: `src/screenshot.rs` (Dateiname/Zeitstempel, Kollision, Rate-Limit, Verdrahtung, Docs), `scripts/test-media.mjs` (Node, Media-Auswahl/OSD/PiP-Guard, in `cargo test` über `js_media_and_pip_behaviour_via_node`).
- Welle 2, Aufgabe 9: Bitwarden-Autofill v0 über die Bitwarden-CLI (`bw`, `src/bitwarden.rs`). Einstellungen `settings.bitwarden` (an/aus, Default aus) und `settings.bitwarden_path` (optional, leer = `bw` aus PATH) über `cc:setsetting`; User-Space-Einstellungen unter „Bitwarden“ inkl. „Sperren“. Im Login-Menü separater Abschnitt „Bitwarden“ (nur nicht-private Fenster): Status/Liste laufen asynchron im Thread und werden gecacht; bei `locked` öffnet „Bitwarden entsperren…“ den Master-Passwort-Dialog in der Leiste (`#__profox_bw`, Fokusfalle, aria-live „Wird geprüft…“), `bw unlock --raw` läuft im Thread, der Session-Key bleibt nur im Prozessspeicher (`Arc<Session>`, Zeroize), `bw list items --search <host>` bekommt `BW_SESSION` nur in der Kind-Umgebung; Einträge (Name, Benutzername) im Menü füllen per Klick Benutzername+Passwort über den gemeinsamen Fill-Mechanismus. Fehler als Toast, 10-s-Timeout pro CLI-Aufruf, Idle-Timeout 10 Minuten; `bw lock`, Schließen des besitzenden Fensters, Abschalten und Prozessende verwerfen Session+Einträge; keine Secrets in `profile.json` oder Logs. Content-IPC: `bwlogin`/`bwopen` nur mit Einmal-Freigabe aus einem tatsächlich geöffneten Login-Menü des Tabs und exakter Origin-Bindung (Schema/Host/Port, HTTP bekommt keine HTTPS-Credentials), `bwmaster`/`bwlock` nur aus der Chrome-Leiste, `loginform` pro Tab auf 400 ms gedrosselt. Tests: `status_parsing`, `settings_reading_and_path_validation`, `host_parsing_and_matching`, `item_parsing_and_filtering`, `session_parsing`, `mock_runner_commands`, `unlock_falls_back_to_passwordenv_when_stdin_is_ignored`, `unlock_and_list_keeps_session_on_list_error`, `missing_binary_is_reported`, `cmd_quote_quotes_spaces_and_metacharacters`, `read_limited_reports_max_output`, `resolve_program_prefers_exe_then_cmd_then_extensionless`, `timeout_kills_child_process`.
- Welle 2, Aufgabe 10: Sync-Skeleton als Datei-Sync (`src/sync.rs`, kein Server, kein Tab-Versand). Einstellung `settings.sync_dir` über `cc:setsetting` (leer = aus, Pfad muss als Ordner existieren), Datei `<sync_dir>\glassea-sync.json` mit versioniertem Bundle `{ version: 1, device, exported, bookmarks, workspaces, startcfg, settings }`; atomar über eindeutige Temp-Datei pro Schreibvorgang (PID + Zähler, `create_new` + Rename). Befehl `cc:sync` läuft im Thread (`UserEvent::SyncDone`) mit Busy-Zustand; User-Space-Einstellungen unter „Sync“ mit Pfad-Eingabe, „Jetzt synchronisieren“, Status/letztem Sync-Zeitpunkt (fällt auf `exported` der Remote-Datei zurück). Merge-Semantik: Lesezeichen-Vereinigung per normalisierter URL (`url_key`, nur `http(s)`, Titel/URL begrenzt), Workspaces nur bei fehlender ID ohne Tab-Listen (Namen über `unique_name`), `startcfg` nur wenn lokal leer (ohne `searches`, RSS nur `http(s)`), Whitelist-Settings nur wenn lokal ungesetzt und validiert normalisiert. Keine Secrets (Passwörter, PIN, Bitwarden, Credentials, Downloads, Verlauf, Session-Tabs, Startseiten-Suchverlauf). Remote max. 20 MiB, kaputte/übergroße Datei → `.json.corrupt`-Sicherung (parallel-fest per `create_new`); private Fenster haben keinen Sync-Zugriff. Tests in `src/sync.rs` (Merge, Whitelist/Secrets, Roundtrip, `.corrupt`, Größenlimit, parallele Saves, URL-Key, Thread-freie Klon-Semantik).
- Privater Modus (Ctrl+Shift+N): eigenes Fenster mit Wegwerf-Profil (eigener WebView2-Kontext im Temp-Ordner, beim Schließen gelöscht), ohne Extensions, Verlauf, Passwort-Autofill/-Speichern, ohne Persistenz von Startseiten-Einstellungen und Downloads. „Privat"-Kennzeichen in der Tab-Leiste; Links mit `target=_blank` bleiben im privaten Fenster, Tabs lassen sich nicht mit normalen Fenstern mischen.
- Welle 1 komplett: AdBlocker mit eigenen Filterlisten (Standard-Listen per Knopf, beliebige ABP-Listen per URL, Shields pro Seite, kosmetische Filter), HTTPS-only (Default an) mit http-Fallback, Clear-Data-Dialog, Per-Site-Berechtigungen (Kamera/Mikro/Standort), Adress-Autofill (DPAPI-verschlüsselt), Tab-QoL (Tab-Suche Ctrl+Shift+A, Mute-Anzeige, Sitzung wiederherstellen, „Zuletzt geschlossen" Ctrl+Shift+T), Lesezeichen-Import/Export (HTML/Chrome/Edge) mit Verlauf-Suche, High-Contrast-CSS.
- Find-in-Page (Ctrl+F) als Island-Popover in der Seite, Zoom in festen Stufen (Ctrl+=/-/0, Ctrl+Mausrad) mit Chip in der Leiste, Drucken/PDF (Ctrl+P).

### Removed
- Seitenleiste (rechtes Sidebar-Panel, `ui/sidebar.html`, `cc:sidebar`, Leisten-Button, Palette-/Menü-Einträge) und Widgets im User Space (Widgets-View, Übersichts-Karussell, Startseiten-Widget-Belegung in der Shell) am 27.12.2026 auf Nutzerentscheidung komplett entfernt. Die Startseiten-Widgets (`ui/start.html`, `ui/widgets.js`) bleiben. Tests: `layout_geom_split`, `layout_geom_horizontal_modes`; die Tests `layout_geom_split_and_sidebar` und `sidebar_state_json_encodes_view_safely` sind entfallen.

### Security
- Self-Updates werden nur noch installiert, wenn die Release-exe eine gültige Ed25519-Signatur (`glassea.exe.sig`) trägt. Der Public Key ist in `src/updater.rs` eingebettet, der private Schlüssel liegt nur als CI-Secret `GLASSEA_SIGNING_KEY` vor.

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
