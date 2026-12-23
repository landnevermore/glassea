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
| Split View | Edge, Vivaldi, Zen, Opera | – |
| Workspaces / Spaces | Edge, Vivaldi, Opera, Zen | – |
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
| Reader-Modus | Firefox, Safari, Edge | – |
| Übersetzen | Chrome, Edge, Firefox (lokal), Safari | – |
| Screenshot / Page Capture | Firefox, Edge | – |
| PiP / Media-Keys | alle großen | – |
| Link-Vorschau (Peek/Glance) | Zen, Dia, Safari | – |
| Seiten-Quelltext / DevTools | alle großen | – |
| Bild-in-Bild für Videos | alle | – |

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
| Sync (E2E) / Konto | alle großen | – |
| Externer Passwort-Manager (Bitwarden …) | E / ERweiterung in allen | E |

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
| UserScripts / Custom CSS | E / Vivaldi / Zen (Boosts) | – |
| Themes / Theme-Store | alle | ✓ Hell/Dunkel (Tokens) |
| Toolbar-Anpassung | Vivaldi, Firefox, Edge | – |
| Command Palette | Chrome, Edge, Vivaldi, Zen | ✓ (User Space Ctrl+K) |
| Maus-Gesten | Vivaldi, Opera, Edge | – |
| Shortcut-Editor | Chrome, Edge, Vivaldi | – |
| about:config / Flags | Firefox, Chrome | – |
| Startseite anpassbar | alle, oft nur Themes | ✓✓ (WYSIWYG-Editor – Alleinstellung) |
| User Space Shell (TV-first) | – | ✓✓ (Alleinstellung) |

### Accessibility
| Feature | Wer hat's | Glassea |
|---|---|---|
| Screenreader-Unterstützung | alle | teilweise (Audit: A11y-Fixes vorhanden) |
| Tastaturnavigation | alle | teilweise (Audit: dnd.js Tastatur-Bug) |
| High Contrast / erzwungene Farben | alle | – |
| Reduced Motion | alle | ✓ (DnD respektiert es) |
| Zoom Text Only | Firefox | – |

## 4. Glassea-Gap-Liste (kurz)

**Wir haben, was kaum ein anderer hat:** User Space als eigene TV-große Shell, WYSIWYG-Startseite auf Raster, BitTorrent-Downloads, WebView2-Ansatz (kleine exe), Chrome-Store-Extensions.

**Was quasi jedem Browser fehlt bei uns:** Privater Modus, Find-in-Page, Zoom, Drucken/PDF, Adblock-Defaults, HTTPS-only, Clear-Data, Per-Site-Berechtigungen, Tab-Suche, Tab-Mute, Sitzungs-Restore, Passkeys, Autofill für Adressen, Sync, Reader, Übersetzen, Screenshot, PiP, vertikale Tabs, Split View, Workspaces, DevTools, Maus-Gesten, Shortcut-Editor.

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
1. Vertikale Tabs + Tab-Schlafen + Archive (Zen-Vorbild)
2. Split View + Sidebar-Panels
3. Workspaces/Profile (Isolation pro Space)
4. Reader-Modus + Übersetzen
5. UserScripts + Custom CSS/Themes (Vivaldi/Zen-Boosts-Vorbild)
6. Command Palette ausbauen (Quick Commands à la Vivaldi)
7. Maus-Gesten + Shortcut-Editor
8. PiP, Media-Keys, Screenshot
9. Externe Passwort-Manager-Integration (Bitwarden-Autofill)
10. Sync-Skeleton (eigenes Backend oder Datei-Sync) + Tab an Gerät senden

### Welle 3 – Große Wetten (Monate)
1. E2E-Sync über eigenes Konto
2. RSS/Feeds first-class (der Startseiten-RSS ist der Kern)
3. Tor-Modus / VPN-Option
4. Mobile Companion (nur wenn Sync steht)
5. Linux/macOS-Port (wry kann WKWebView – WebView2 ist Windows-only)
6. Eigene Extension-API für User Space Widgets

### Bewusst weglassen (bis jemand fragt)
Crypto-Wallet/BAT (Brave), Messenger-Sidebar (Opera), Mail-Client (Vivaldi), Gaming-Limiter (Opera GX), Boosts/Bookmarklets auf fremden Seiten.

**Produktentscheidung 23.12.2026 – kein AI-Browser:** Kein KI-Assistent, keine AI-Sidebar, keine Agenten, keine Cloud- oder lokalen Modelle. Gilt auch für die AI-first-Browser (Dia, Comet, Edge Copilot) – sie dienen nur als Marktüberblick.

## 6. Nächste konkrete Schritte

1. Welle 0: die 3 schnellsten MUSS-Fixes (Passwort-Load, `extremove ..`, `openExternal`/`open` Quoting) – je ~30 Min.
2. Welle 1 als erstes Feature: Privater Modus – er berührt Tab-Lebenszyklus, History, Downloads und Saves und zwingt die Architektur an die richtigen Stellen.
3. Danach Find-in-Page + Zoom (kleine, sichtbare Browser-Basics).
