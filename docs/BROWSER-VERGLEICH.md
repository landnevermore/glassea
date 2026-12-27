# Browser-Vergleich 2026 + Glassea-Roadmap

Stand: 23.12.2026 · Quellen: StatCounter (11/2026), eylenburg.github.io/browser_comparison, browserwall.org, findmybrowser.com, arc.net (Sonnenuntergang), zen-browser.app

## 1. Landschaft in Zahlen

- **3 Engines teilen sich alles:** Blink/Chromium ~75 %, WebKit ~20 %, Gecko ~3 %. Ladybird (LibWeb) ist die einzige neue Engine – Alpha seit 11/2026, nur macOS/Linux, Windows später.
- **Marktanteile (Seitenaufrufe, 11/2026, StatCounter):** Chrome 69,6 % · Safari 16,2 % · Edge 5,0 % · Firefox 2,5 % · Samsung Internet 2,0 % · Opera 1,8 % · Brave 0,4 % · Yandex 0,3 %.
- **Desktop allein:** Chrome 66,97 % · Edge 13,2 % · Safari 7,86 % · Firefox 5,73 % · Opera 2,64 % · Brave 1,01 %.
- **Bewegung 2026:** Arc wurde am 22.12.2026 abgeschaltet (Nachfolger: Dia). ChatGPT Atlas wurde 08/2026 eingestellt. Firefox hat Arc-Import, Journeys und Vertikal-Tabs gebracht. Zen 1.26b ist der meistbeachtete Firefox-Fork.
- **Einordnung unseres Ansatzes:** DuckDuckGo for Windows nutzt ebenfalls die System-Engine (WebView2) – wir sind damit in guter Gesellschaft: kleine exe, kein Engine-Ballast.

## 2. Nennenswerte Browser im Überblick (50+)

### Chromium/Blink (21 laut findmybrowser)

| Browser | Signatur-Features | Für Glassea interessant weil |
|---|---|---|
| Google Chrome | Omnibox, Sync, Translate, DevTools, Passwort-Manager, Tab-Gruppen, Memory Saver | Messlatte für Grundfunktionen |
| Microsoft Edge | Vertikale Tabs, Sleeping Tabs, Collections, Copilot-Sidebar, Split Screen, Workspaces, Drop, PDF-Editor, Read Aloud, Web Select | Meistgenutzte Features auf Windows |
| Opera | Sidebar-Messenger, VPN, eigener Adblocker, Workspaces, Tab-Inseln, Pinboards, Aria-AI | Feature-Paket-Denke |
| Opera GX | CPU/RAM/Bandbreiten-Limiter, Twitch/Discord-Integration, Sound-Regler | Zielgruppe Gamer |
| Vivaldi | Vertikale Tabs, 2-Ebenen-Tab-Stapel, Tiling, Mail/Calendar/Feed-Reader/Notes, Command Chains, Quick Commands, Maus-Gesten, Themes, Workspaces | Power-User-Maximalismus, 4 Mio. Nutzer |
| Brave | Shields (Adblock), Fingerprint-Randomisierung, Tor-Fenster, Wallet, Rewards, Leo-AI | Privacy-Defaults |
| Yandex | Translate, Sidebar-Dienste, Zen-Modus | Regionale Stärke |
| Naver Whale | Sidebar, Tools | Regional |
| Samsung Internet | Content Blocker, Dark Mode (mobil) | Mobil-Riese in Asien |
| UC Browser, Cốc Cốc, Puffin (Cloud-Rendering), Amazon Silk | Regional / Cloud | Nische |
| Comet (Perplexity), Dia (ex-Arc) | AI-first, Spaces→Profiles, Peek, Command Bar | AI-Browser-Welle |
| Helium | Minimalistisch, Privacy-Defaults | Schlichtheit |
| Thorium | Performance-Fork | Nische |
| Chromium / ungoogled-chromium / Ghostery Browser | Pur / entgoggelt | Referenz |
| **DuckDuckGo for Windows** | **System-Engine WebView2 wie wir** | Direkter Verwandter |

### Firefox/Gecko (16)

| Browser | Signatur-Features | Für Glassea interessant weil |
|---|---|---|
| Firefox | Multi-Account Containers, about:config, Reader Mode, Sync, Übersetzen (lokal), PiP, Screenshot-Tool, PDF-Editor, Passkeys, Tab-Gruppen, Vertikal-Tabs | Offene Referenz |
| Tor Browser | Anti-Fingerprinting, Circuit-Anzeige, Safety Levels | Härtung |
| LibreWolf | Gehärtete Defaults, uBlock integriert | Privacy-Fork |
| Mullvad Browser | Tor-Fingerprint-Profil ohne Tor | Privacy-Profil |
| Zen Browser | Vertikale Sidebar, Spaces, Split View (4 Tabs), Glance, Little Zen, Command Bar, Boosts, Live Folders, Compact Mode, Archive | Bestes Beispiel für „ruhige" UI |
| Floorp | Workspaces, vertikale Tabs, Sidebar, Splits | Feature-Fork |
| Waterfox, Pale Moon (Goanna), Basilisk, K-Meleon, SeaMonkey (Suite mit Mail) | Tradition / Nische | Historisch |

### WebKit (9)

| Browser | Signatur-Features | Für Glassea interessant weil |
|---|---|---|
| Safari | Reader, Tab-Gruppen, Profiles, Web-Apps zum Dock, Translate, Peek-Vorschau, Energieeffizienz | Bestes Beispiel für Systemintegration |
| Orion (Kagi, macOS/iOS) | Chrome- UND Firefox-Extensions | Extension-Idee |
| GNOME Web (Epiphany) | Linux-nativ | Nische |
| DuckDuckGo for Mac | WebKit-Variante | Gegenprobe |
| PlayStation 5, Nintendo Switch, TV-Geräte (WPE) | Konsolen/TV | TV-First wie unser User Space |

### Eigene Engine (6) / System-Engine (2)

- **Ladybird** (LibWeb, Alpha 11/2026) – einzige wirklich neue Engine. **NetSurf, Lynx, Dillo, Servo-Shell, Konqueror** – klein/experimentell.
- **DuckDuckGo Windows** (WebView2) und **Via** (Android WebView) – System-Engine wie Glassea.

> Vollständig verglichene Details pro Browser gibt es auf eylenburg.github.io/browser_comparison und browserwall.org/wall (95 Desktop-Browser gepunktet). Hier sind die nennenswerten und für uns relevanten drin.

## 3. Feature-Matrix: was Browser können, was Glassea hat

`✓` = vorhanden · `–` = fehlt · `E` = nur über Extension möglich

### Tabs & Fenster
| Feature | Wer hat's | Glassea |
|---|---|---|
| Tab-Leiste horizontal + Gruppen | Chrome, Edge, Firefox, Vivaldi | ✓ (Gruppen farbig/collapsible, DnD) |
| Vertikale Tabs | Edge, Vivaldi, Firefox, Zen, Opera | – |
| Tab-Stapel / Tab-Inseln | Vivaldi, Opera | – |
| Tab-Schlafen / Memory Saver | Edge, Chrome, Firefox | – |
| Tab-Suche | alle großen | – |
| Split View | Edge, Vivaldi, Zen, Opera | ✓ (2 Panes, Alt+Shift+S / Tab-Rechtsklick, `cc:split`) |
| Workspaces / Spaces | Edge, Vivaldi, Opera, Zen | ✓ (Standard + bis zu 49 eigene; eigene Tabs/Sitzung/Farbe + eigenes WebView2-Profil: getrennte Cookies/Logins, `workspaces.json`, `webview-ws-<id>`) |
| Tear-off / Merge zwischen Fenstern | Firefox, Chrome | ✓ (Code vorhanden) |
| Sitzung wiederherstellen / zuletzt geschlossen | alle großen | – |
| Audio-Indikator / Tab stummschalten | alle großen | – |
| Tab an Gerät senden | Chrome, Edge, Firefox, Safari | – |
| Archive / Auto-Close | Zen, Vivaldi | – |

### Navigation & Seite
| Feature | Wer hat's | Glassea |
|---|---|---|
| Adressleiste mit Vorschlägen | alle | ✓ |
| Suchmaschinen-Verwaltung | alle | – (unbekannt) |
| Find-in-Page | alle | – |
| Zoom-Steuerung | alle | – |
| Drucken / PDF-Export | alle | – |
| Reader-Modus | Firefox, Safari, Edge | ✓ (Overlay in der Seite, Ctrl+Alt+R / Tab-Rechtsklick / Kommandopalette, Schriftgröße A−/A+, Esc) |
| Übersetzen | Chrome, Edge, Firefox (lokal), Safari | ✓ (Web-Dienst in neuem Tab über `uebersetzer_url`, Default Google Translate; Reader-/Auswahltext per `{text}` oder Zwischenablage) |
| Screenshot / Page Capture | Firefox, Edge | ✓ (WebView2 `CapturePreview` PNG, Ctrl+Shift+S/Tab-Rechtsklick/Palette, Downloads, 1/500 ms & 5/Min. pro Tab) |
| PiP / Media-Keys | alle großen | ✓ (Media-Keys als DOM-`keydown`-Listener v0 mit OSD; Hardware-Media-Tasten in WebView2 nicht live verifiziert, siehe `docs/SAFETY.md`) |
| Link-Vorschau (Peek/Glance) | Zen, Dia, Safari | – |
| Seiten-Quelltext / DevTools | alle großen | – |
| Bild-in-Bild für Videos | alle | ✓ (`view.pip`/Tab-Menü, `requestPictureInPicture`, Start-/intern gesperrt) |

### Privacy & Sicherheit
| Feature | Wer hat's | Glassea |
|---|---|---|
| Privater Modus / InPrivate | alle | – |
| Ad-/Tracker-Blocking | Brave, Edge, Opera, Firefox (Enhanced) | E (Extensions) |
| HTTPS-only | Edge, Firefox, Chrome | – |
| DNS-over-HTTPS-Einstellung | alle großen | – |
| Per-Site-Berechtigungen UI | alle | – |
| Cookies / Daten löschen (Clear Data) | alle | – |
| Container / Profile-Isolation | Firefox, Chrome (Profiles) | – (Profil-Name vorhanden) |
| Tor-Modus | Brave, Tor Browser | – |
| Passwort-Manager | alle (integriert oder extern) | ✓ (aber Audit: Start-Load fehlt → reparieren) |
| Passkeys | Chrome, Edge, Firefox, Safari, Zen | – |
| Autofill Adressen/Karten | Chrome, Edge, Firefox, Safari | – |
| Sync (E2E) / Konto | alle großen | - |
| Datei-Sync (JSON-Bundle, ohne Konto) | kein Standard (E2E-Sync bei allen Großen) | ✓ (Lesezeichen, Workspaces ohne Tabs, Startseiten-Einstellungen ohne Suchverlauf, Whitelist-Settings; keine Secrets; 20 MiB; `.corrupt`; 27.12.2026) |
| Externer Passwort-Manager (Bitwarden …) | E / Erweiterung in allen | ✓ (Bitwarden-CLI `bw`, Login-Menü-Abschnitt, Master-Passwort-Dialog, Session nur im Speicher, v0 ohne Extension-API) |

### Daten & Organisation
| Feature | Wer hat's | Glassea |
|---|---|---|
| Lesezeichen + Ordner + Shelf | alle | ✓ |
| Verlauf + Suche | alle | ✓ (View) |
| Downloads-UI | alle | ✓ (Quickview, Pause, Filter) |
| Import Firefox/Chrome/Edge/HTML | alle | ✓ Firefox (Chrome/Edge/HTML fehlt) |
| Export Lesezeichen/HTML | alle | – |
| Web-Apps / PWA | Chrome, Edge, Safari | ✓ |
| Sammlungen / Reading List | Edge, Firefox, Safari | – |
| Notizen | Vivaldi, Opera | ✓ (Widget) |

### Media & Extras
| Feature | Wer hat's | Glassea |
|---|---|---|
| PDF-Viewer | alle (WebView2 bringt einen mit – prüfen) | unbekannt |
| RSS-Reader | Vivaldi, Opera, Zen (Live Folders) | ✓ (Widget) |
| BitTorrent | – (keiner!) | ✓ (Alleinstellung) |
| AI-Sidebar | Edge, Opera, Brave, Dia, Comet | teilweise (AI-URL-Modul) |
| Cast | Chrome, Edge | – |
| Video-Download | E | – |
| VPN | Opera, Brave (Firewall) | – |

### Power & Anpassung
| Feature | Wer hat's | Glassea |
|---|---|---|
| Chrome-Web-Store-Extensions | Chrome, Edge, Brave, Opera, Vivaldi, Dia | ✓ |
| Firefox-Add-Ons | Firefox, Zen | – (anderer Kern) |
| UserScripts / Custom CSS | E / Vivaldi / Zen (Boosts) | ✓ (Userscripts, User-CSS, App-Theme; v0 lokale Dateien) |
| Themes / Theme-Store | alle | ✓ Hell/Dunkel (Tokens) + Custom Theme (`profox-data\theme.css`) + Akzent-Override |
| Toolbar-Anpassung | Vivaldi, Firefox, Edge | – |
| Command Palette | Chrome, Edge, Vivaldi, Zen | ✓ (User Space Ctrl+K; Quick Commands mit Fuzzy-Suche, Gruppen, Highlighting, zuletzt verwendet; private Palette im privaten Fenster ohne Profil-Befehle) |
| Maus-Gesten | Vivaldi, Opera, Edge | ✓ (Rechtsklick-Ziehen in Seiten: links Zurück, rechts Vorwärts, hoch Neuer Tab, runter Tab schließen; SVG-Pfad-Overlay, konfigurierbar im Shortcut-Editor; v1 nur Einzelrichtungen) |
| Shortcut-Editor | Chrome, Edge, Vivaldi | ✓ (User-Space-View „Shortcuts": zentrale Tabelle, Aufnahme mit Konflikt-Warnung, bestätigte Resets, Gesten-Mapping; Overrides in `profile.json` → `settings.shortcuts`/`settings.gestures`) |
| about:config / Flags | Firefox, Chrome | – |
| Startseite anpassbar | alle, oft nur Themes | ✓✓ (WYSIWYG-Editor – Alleinstellung) |
| User Space Shell (TV-first) | – | ✓✓ (Alleinstellung) |

### Accessibility
| Feature | Wer hat's | Glassea |
|---|---|---|
| Screenreader-Unterstützung | alle | teilweise (Audit: A11y-Fixes vorhanden) |
| Tastaturnavigation | alle | teilweise (Audit: dnd.js Tastatur-Bug) |
| High Contrast / erzwungene Farben | alle | – |
| Reduced Motion | alle | ✓ (DnD + Gesten-Overlay respektieren es) |
| Zoom Text Only | Firefox | – |

## 4. Glassea-Gap-Liste (kurz)

**Wir haben, was kaum ein anderer hat:** User Space als eigene TV-große Shell, WYSIWYG-Startseite auf Raster, BitTorrent-Downloads, WebView2-Ansatz (kleine exe), Chrome-Store-Extensions.

**Was quasi jedem Browser fehlt bei uns:** Privater Modus, Find-in-Page, Zoom, Drucken/PDF, Adblock-Defaults, HTTPS-only, Clear-Data, Per-Site-Berechtigungen, Tab-Suche, Tab-Mute, Sitzungs-Restore, Passkeys, Autofill für Adressen, Sync, Reader, Übersetzen, vertikale Tabs, Split View, Workspaces, DevTools.

## 5. Roadmap in Wellen

### Welle 0 – Stabilisieren (jetzt, vor jedem Feature)
Alle 16 MUSS-Befunde aus `docs\AUDIT-2026-12-23.md`: Passwort-Store beim Start laden, `cc:extremove ..` sperren, Content-IPC privilegierter Kommandos, cmd-Injection, signed Updates, storeGet/storeSet, Manifest-Traversal, CRX-Panik, atomare Saves, innerHTML-XSS, javascript:-Links, Tastatur-Reorder, start.json-Schutz.
**Warum zuerst:** Jedes neue Feature baut auf diesen Pfaden auf; solange Passwörter verschwinden und jede Seite Extensions installieren kann, ist jede Feature-Welle verschwendet.

### Welle 1 – Browser-Grundausstattung (Parity, ~4-6 Wochen)
1. Privater Modus (InPrivate-Fenster, keine History/Saves)
2. Find-in-Page, Zoom, Drucken/PDF-Export
3. Ad-/Trackerblocking + HTTPS-only als Default; Clear-Data-Dialog; Per-Site-Berechtigungen
4. Passwörter zuverlässig: Start-Load, passkeys, Autofill Adressen/Karten
5. Tab-QoL: Tab-Suche, Mute-Indikator, Sitzung wiederherstellen, zuletzt geschlossen
6. Lesezeichen-Import/Export (HTML, Chrome, Edge) + Verlauf-Suche
7. Rechtschreibprüfung, erzwungene Farben (High Contrast)

### Welle 2 – Differenzierung (~6-10 Wochen)
1. Tab-Schlafen + Archive (Zen-Vorbild) ✓ umgesetzt 26.12.2026 (`archive.json`, `TAB_SLEEP_SECS = 300`; vertikale Tabs wurden am 27.12.2026 auf Nutzerentscheidung wieder komplett entfernt)
2. Split View ✓ umgesetzt 26.12.2026 (2 Panes 50/50 per `cc:split`/Alt+Shift+S/Tab-Rechtsklick); Sidebar-Panels und User-Space-Widgets wurden am 27.12.2026 auf Nutzerentscheidung wieder komplett entfernt (Startseiten-Widgets bleiben)
3. Workspaces/Profile (Isolation pro Space) ✓ umgesetzt 26.12.2026 (`profox-data/workspaces.json`, Umschalter links in der Tab-Zeile + User-Space-View „Workspaces", eigene Tabs/Sitzung/Farbe, eigenes WebView2-Profil pro Workspace: `webview-ws-<id>`, Standard `webview`, Leiste `webview-ui`; private Fenster unberührt; Wechsel bei offenen nicht-privaten Nebenfenstern gesperrt)
4. Reader-Modus + Übersetzen ✓ umgesetzt 26.12.2026 (Reader-Overlay im Shadow DOM per Ctrl+Alt+R/Tab-Rechtsklick/Kommandopalette, heuristische Extraktion; Übersetzen als konfigurierbare URL-Vorlage `uebersetzer_url`, Default `https://translate.google.com/translate?sl=auto&tl=de&u={url}`, Platzhalter `{url}`/`{text}`)
5. UserScripts + Custom CSS/Themes (Vivaldi/Zen-Boosts-Vorbild) ✓ umgesetzt 26.12.2026 (`profox-data\userscripts`, `profox-data\usercss`, `profox-data\theme.css`, User-Space-View „Userscripts“; lokale Dateien, max. 256 KiB, `.corrupt`-Sicherung)
6. Command Palette ausbauen (Quick Commands à la Vivaldi) ✓ umgesetzt 26.12.2026 (zentrale Registry in `ui/chrome.html`, reine Fuzzy-/Sortierlogik in `ui/palette.js`, Node-Tests `scripts/test-palette.mjs`; private Palette `#__profox_palette` mit privater Flat-Optik, `palette_recent` per Allowlist gehärtet)
7. Maus-Gesten + Shortcut-Editor ✓ umgesetzt 26.12.2026 (`src/shortcuts.rs`, `ui/shortcuts.js`, User-Space-View „Shortcuts"; `profile.json` → `settings.shortcuts`/`settings.gestures`; Rechtsklick-Ziehen mit SVG-Pfad-Overlay, v1 nur Einzelrichtungen)
8. PiP, Media-Keys, Screenshot ✓ umgesetzt 26.12.2026 (Screenshot per WebView2 `CapturePreview`, Downloads-Toast mit Pfad/Kopieren/Ordner öffnen, Tab-Menü/Palette/Shortcut Ctrl+Shift+S, Rate-Limit 1/500 ms und 5/Min. pro Tab; Bild-in-Bild per `requestPictureInPicture`; Media-Key-Listener v0 mit OSD, `WM_APPCOMMAND`-Weiterleitung offen)
9. Externe Passwort-Manager-Integration (Bitwarden-Autofill) ✓ v0 umgesetzt 26.12.2026 (`src/bitwarden.rs`, Bitwarden-CLI `bw`: Status/Entsperren/Liste, Session-Key nur im Speicher mit Zeroize, `settings.bitwarden`/`settings.bitwarden_path`, Master-Passwort-Dialog in der Leiste, Einträge im Login-Menü, Timeout 10 s; kein `bw` → „nicht verfügbar“)
10. Sync-Skeleton (eigenes Backend oder Datei-Sync) → umgesetzt 27.12.2026 als Datei-Sync (kein Server, kein Tab-Versand): `settings.sync_dir`, `<sync_dir>\glassea-sync.json` (Bundle `version: 1` mit Lesezeichen, Workspaces ohne Tabs, Startseiten-Einstellungen ohne Suchverlauf, Whitelist-Settings), Merge per URL-Dedupe/fehlender Workspace-ID/ungesetzter lokaler Werte, max. 20 MiB, `.corrupt`-Sicherung, nur Hauptfenster (private Fenster ohne Sync-Zugriff); siehe `src/sync.rs` und `docs/SAFETY.md`

### Welle 3 – Große Wetten (Monate)
1. E2E-Sync über eigenes Konto
2. RSS/Feeds first-class (der Startseiten-RSS ist der Kern)
3. Tor-Modus / VPN-Option
4. Mobile Companion (nur wenn Sync steht)
5. Linux/macOS-Port (wry kann WKWebView – WebView2 ist Windows-only)
6. Eigene Extension-API für Startseiten-Widgets

### Bewusst weglassen (bis jemand fragt)
Crypto-Wallet/BAT (Brave), Messenger-Sidebar (Opera), Mail-Client (Vivaldi), Gaming-Limiter (Opera GX), Boosts/Bookmarklets auf fremden Seiten.

**Produktentscheidung 23.12.2026 – kein AI-Browser:** Kein KI-Assistent, keine AI-Sidebar, keine Agenten, keine Cloud- oder lokalen Modelle. Gilt auch für die AI-first-Browser (Dia, Comet, Edge Copilot) – sie dienen nur als Marktüberblick.

## 6. Nächste konkrete Schritte

1. Welle 0: die 3 schnellsten MUSS-Fixes (Passwort-Load, `extremove ..`, `openExternal`/`open` Quoting) – je ~30 Min.
2. Welle 1 als erstes Feature: Privater Modus – er berührt Tab-Lebenszyklus, History, Downloads und Saves und zwingt die Architektur an die richtigen Stellen.
3. Danach Find-in-Page + Zoom (kleine, sichtbare Browser-Basics).
