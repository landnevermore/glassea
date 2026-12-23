# Browser-Profile (54 Browser)

Quelle: findmybrowser.com (Stand 12/2026) + offizielle Seiten. Jedes Profil: Engine, Stärken, Schwächen, was Glassea übernehmen sollte.
**Produktentscheidung 23.12.2026:** Glassea wird kein AI-Browser – KI-Empfehlungen in einzelnen Profilen (z. B. Dia, Comet, Whale) sind damit vom Tisch; die Beschreibungen bleiben als Marktüberblick stehen.
Status: 54/54 vollständig per Web-Recherche erfasst (SubQ Savant 1.4 Subagenten, findmybrowser.com + offizielle Seiten).

## Chromium/Blink

### Google Chrome
- Blink, proprietär, alle Plattformen. Marktführer (69,6 % Seitenaufrufe, 11/2026).
- Stärken: Nichts bricht (jede Seite wird gegen Chrome getestet), größter Extension-Store, exzellente Profile, Google-Workspace-Integration, Sync, DevTools.
- Schwächen: Datensammlung an Google-Konto gebunden, Manifest V3 beschneidet Adblocker, Speicherhunger.
- Für Glassea: PWA-Install, Tab-Gruppen, Profile/Identitäts-Container, Übersetzen, Tab-Schlafen.

### Microsoft Edge
- Blink, proprietär, Windows-Default.
- Stärken: vertikale Tabs, Tab-Schlafen, Copilot-Sidebar, guter PDF-Reader, Enterprise-Kontrollen, Chrome-Extensions.
- Schwächen: aufdringliche Microsoft-Nudges, Telemetrie, Feature-Bloat (Shopping, Spiele, Feeds).
- Für Glassea: vertikale Tabs, Split View, Reader-Modus, Collections, Sidebar-Panels, Screenshot-Tools.

### Opera
- Blink, proprietär, alle Plattformen.
- Stärken: Sidebar-Messenger (WhatsApp, Telegram), eingebautes „VPN" (Proxy), Workspaces, Tab-Inseln, Akku-Sparmodus, Aria-AI.
- Schwächen: chinesisches Konsortium (Vertrauensfrage), viele Promos/Crypto, Telemetrie an.
- Für Glassea: Sidebar-Web-Panels, Workspaces, Maus-Gesten, Notizen.

### Opera GX
- Blink, proprietär, Gaming-Spin-off von Opera, alle Plattformen.
- Stärken: GX Control (CPU/RAM/Netzwerk-Limits), Sidebar (Discord, Twitch, WhatsApp, Telegram), GX Corner (Gratis-Games, Deals, Release-Kalender), Workspaces, Pinboards, Video-Popout, Adblocker, VPN, Flow-Sync, Tab Sleeping, Battery Saver, Themes/Wallpaper.
- Schwächen: Datenschutz schwach (Tracking/Fingerprinting/Anonymität je 0/3), Promo-Ballast.
- Für Glassea: Ressourcen-Limiter, Sidebar-Panels, Theme-/Wallpaper-Anpassung.

### Vivaldi
- Blink, teilweise Open Source, Power-User-Browser.
- Stärken: unerreichtes Tab-Management (Stapel, Tiling, Sessions), Mail/Calendar/RSS eingebaut, Maus-Gesten, Quick Commands, eigene Shortcuts, eingebauter Adblocker, kein Datenverkauf.
- Schwächen: kann schwer/busy wirken, UI-Layer closed source.
- Für Glassea: **das Vorbild für Power-Features** – Quick Commands, Gesten, Panels, RSS, Session-Verwaltung.

### Brave
- Blink, Open Source, Privacy-Fokus.
- Stärken: Shields (Ad-/Trackerblocking ohne Extension), Fingerprint-Randomisierung, Tor-Fenster, Chrome-Extensions mit gutem Adblock trotz MV3, Cookie-Banner-Ablehnung.
- Schwächen: BAT/Crypto-Rewards und gesponserte Extras (abschaltbar), gelegentlich fragwürdige Defaults.
- Für Glassea: Blocking per Default und Fingerprint-Schutz als Differenzierung.

### Yandex Browser
- Blink, proprietär, alle Plattformen (seit 2012).
- Stärken: Smartbox-Omnibox mit Tastatur-Layout-Umschalter, Protect-Suite (Malware/Phishing, Passwort-/Kartenschutz), DNSCrypt-Pionier, Wi-Fi-Schutz in offenen Netzen, Turbo-Modus, eingebaute Übersetzung, Widget-Startseite, Alice-AI, Maus-Gesten, Chrome-Store- und Opera-Add-ons.
- Schwächen: russische Jurisdiktion/Datenhoheit, Adresszeilen-Eingaben und URLs gehen laut Studie an Yandex, starke Dienst-Bindung.
- Für Glassea: Layout-Umschalter in der Omnibox, Maus-Gesten, konfigurierbare Startseiten-Widgets.

### Naver Whale
- Blink, proprietär, Naver (Südkorea), alle Plattformen.
- Stärken: vorbildliches Split View/Tab-Tiling, Sidebar mit Mini-Apps, Papago-Übersetzung, Maus-Gesten, Notizen, Whale Store, Whale On (Videokonferenz bis 500), KI-Assistent.
- Schwächen: Datenschutz schwach (Telemetrie an Naver), Korea-zentriert, Closed Source, ressourcenhungrig.
- Für Glassea: Split View, Sidebar-Panels, eingebaute Übersetzung.

### Samsung Internet
- Blink, proprietär, Android und seit 2026 auch Windows 10/11.
- Stärken: bester Webseiten-Force-Dark-Mode der Klasse, Video Assistant (Vollbild, Popup-Player, Gesten), Secret Mode mit Biometrie, Smart Anti-Tracking, Content Blocker, Samsung-Cloud-Sync + Samsung Pass (Handy ↔ PC), Galaxy AI (Übersetzen, Zusammenfassen, Vorlesen; nur KR/US), sehr hohe Site-Kompatibilität.
- Schwächen: Samsung-Account-Nudges, an Samsung-Geräte ausgerichtet.
- Für Glassea: Force-Dark-Mode für Webseiten, konto-basierter Sync, Secret Mode mit Biometrie-Sperre + Anti-Tracking.

### Chromium
- Blink, Open Source, Referenz-Browser (Windows/macOS/Linux).
- Stärken: Chrome-Extension-kompatibel mit riesigem Ökosystem, volle Seitenkompatibilität, Top-Dev-Tooling, kein Google-Account nötig, ohne Branding.
- Schwächen: kein Auto-Update auf den meisten Plattformen, schwacher Tracking-/Fingerprint-Schutz per Default, ruft unkonfiguriert Google-Endpunkte an, teils ohne Media-Codecs.
- Für Glassea: Extension-Kompatibilität halten; Auto-Update und Privatsphäre-Defaults besser machen als Chromium.

### Ungoogled Chromium
- Blink, Open Source (BSD-3), Chromium ohne Google-Webdienste (Drop-in).
- Stärken: alle Google-Dienste deaktiviert (Host Detector, URL Tracker, GCM, Hotwording, Safe Browsing), Domain-Substitution + Laufzeit-Block interner Google-Requests, Binary-Pruning, null Telemetrie, volle Kompatibilität.
- Schwächen: manuelle Updates, Extensions/Sync/Safe Browsing brauchen Extra-Schritte.
- Für Glassea: Telemetrie-Endpunkte zur Laufzeit blocken (Fail-Safe), Privacy-Schalter als Opt-in mit guter Default-UX.

### Cromite
- Blink, Open Source (GPL-3), Bromite-Nachfolger, Android/Windows x64/Linux.
- Stärken: eingebauter Adblocker ohne Extension, Anti-Fingerprinting (WebGL, WebRTC, Gamepad, Battery aus; Canvas/Audio-Mitigationen), Cookie-Partitionierung/Storage Partitioning/Network Isolation, de-googelt (kein Sync, keine Metriken, Privacy Sandbox aus, interne Firewall gegen Google-Server), DoH secure mode + Certificate Transparency default, StrictOriginIsolation, JIT aus, Windows-Network-Sandbox/ACG.
- Schwächen: kleines Team (Security-Updates können hinterherlaufen), Anti-Fingerprinting laut README nicht umfassend.
- Für Glassea: GPC/DNT per Default senden, DoH secure mode, Telemetrie aus; Blocking unter WebView2 nur per Extension → testen und empfehlen.

### Dia (Arc-Nachfolger)
- Blink, proprietär, macOS/Windows (Windows seit 10/2026), Arc-Nachfolger (inzwischen Atlassian).
- Stärken: tab-bewusster KI-Chat, „Skills" als wiederverwendbare Workflows, Kontext aus Slack/Notion/Teams/GSuite, Morning Brief, Profiles, Splits mit gemerkten Layouts, Auto-Tab-Gruppierung mit Namen, Tracker-/Adblocker, E2E-Sync.
- Schwächen: Browsing-Kontext fließt durch Cloud-KI, junges Abo-Produkt, Tracking-Schutz 0/3.
- Für Glassea: tab-bewussten KI-Chat optional, Skills als Workflow-Bausteine, Auto-Tab-Gruppierung.

### Comet (Perplexity)
- Blink, proprietär, KI-Browser von Perplexity (Windows/macOS/iOS/Android, Konto nötig).
- Stärken: Perplexity-Assistent über mehrere Tabs, Agent klickt mehrstufige Aufgaben selbst durch, Inhalte aus offenen Quellen/PDFs, Chrome-Extensions, Enterprise-Admin/Audit/SOC 2/HIPAA.
- Schwächen: kein Tracking-/Adblock-Schutz, Agent hat tiefen Zugriff → Prompt-Injection-Risiko, Konto-Zwang.
- Für Glassea: tabübergreifenden Kontext, sichtbare Freigaben pro Schritt, „lesen" vs. „handeln" trennen.

### Thorium
- Blink, Open Source (BSD-3), Windows/macOS/Linux/Android/Raspberry Pi, Performance-Fork.
- Stärken: SIMD-Builds bis AVX-512 + ThinLTO + PGO (laut Projekt 8-38 % schneller), vollständige Medien-Codecs (HEVC/H.265, MPEG-2, AC-3, Widevine wo lizenzierbar), Manifest-V2 + vorinstalliertes uBlock Origin, erhöhte DNR-Limits, FTP wiederhergestellt, scrollbare Tabs/Tab-Suche/Ctrl+Tab-MRU, GPC an, Privacy Sandbox und Field-Trials aus.
- Schwächen: kann Chromium-Sicherheitspatches hinterherhinken, Wartungsstand unsicher (Entwickler laut findmybrowser 2026 zurückgezogen), schwacher Anti-Tracking-/Fingerprint-Schutz.
- Für Glassea: vollständige Codec-Abdeckung statt WebView2-Standard, MV2 + DNR-Limits für Extensions, Privacy-Defaults (GPC an, Privacy Sandbox aus).

### Falkon
- Blink (QtWebEngine), Open Source (GPL-3), KDE, Linux + Windows 7+.
- Stärken: Adblocker an Bord und aktiv, Passwort-Manager, Speed-Dial, History/Lesezeichen/Feeds an einem Ort, Ganzseiten-Screenshot, KDE-Theming, eigener Extension-Store, sehr wenig RAM.
- Schwächen: minimaler Extension-Support (kein Chrome-Store), QtWebEngine hinkt Chromium-Releases hinterher.
- Für Glassea: Adblocker + Passwort-Manager standardmäßig aktiv, Ganzseiten-Screenshot built-in, OS-Theming respektieren.

### Min
- Blink/Electron, Open Source (Apache-2.0), Windows/macOS/Linux, minimalistisch.
- Stärken: lokale Volltextsuche über alle besuchten Seiten, automatischer Werbe-/Tracker-Blocker, automatischer Reader View, Tasks (Tab-Gruppen per Shortcut, kollabieren automatisch), tag-basierte Lesezeichen mit ähnlichen Seiten, DuckDuckGo-Antworten, Userscripts als Erweiterungsmechanismus, dunkles Theme.
- Schwächen: Electron-Ballast, fast keine Erweiterungen (nur Userscripts).
- Für Glassea: Tasks mit Auto-Collapse, Focus Mode, lokale Volltextsuche.

### Otter Browser
- Blink (QtWebEngine), Open Source (GPL-3+, C++/Qt), Opera-12-Oberfläche auf moderner Engine.
- Stärken: Maus-Gesten, Sidebar mit Notizen/RSS-Reader/Cookie-Verwaltung, ABP-kompatibler Content-Blocker, Session-Management, Userscripts, Per-Site-Einstellungen, konfigurierbare Menüs/Toolbars/Shortcuts.
- Schwächen: kleines Projekt mit langsamem Release-Tempo, keine Extensions, Qt6-Port in Arbeit.
- Für Glassea: Sidebar-Werkzeuge statt versteckter Einstellungen, Per-Site-Einstellungen, Gesten.

### qutebrowser
- Blink (QtWebEngine), GPL, Windows/macOS/Linux, Python + Qt, keyboard-first (Vim/dwb/Vimperator).
- Stärken: modales Browsen mit Vim-Keybindings, Hint-Mode (Links per Buchstaben), Konfiguration komplett in Python, eingebautes Adblocking (ABP-Syntax optional), Userscripts statt WebExtensions, extrem anpassbar, schlank.
- Schwächen: echte Lernkurve, kein Extension-Ökosystem, schwache Privacy-Werte.
- Für Glassea: optionaler Tastenmodus mit Hint-Mode, Kommando-Palette (`:befehl` mit Completion), Userscript-Support ergänzend zum Chrome-Store.

### Polypane
- Blink/Electron, proprietär (Abo, 14 Tage Test), Dev-Browser.
- Stärken: mehrere synchronisierte Breakpoint-Panes (Mobile bis 5K; Scrollen, Klick, Hover, Fokus, Tastatur gespiegelt), Geräte-Emulation, Dark/Light/High-Contrast/Reduced-Motion gleichzeitig sichtbar, Accessibility-Prüfung (Kontrast, Fokusreihenfolge, ARIA), Meta-/Social-Preview-Panel, Live Reload, Overflow-/Performance-Checks, AI-Agent-Anbindung (WebMCP).
- Schwächen: Abo-Modell, kein Alltagsbrowser (Tracking-Schutz/Anonymität 0/3).
- Für Glassea: Dev-Modus mit synchronisierten WebView2-Instanzen, eingebaute Accessibility-/Meta-Panels, Live Reload.

### Responsively
- Blink/Electron, Open Source, Dev-Browser (Windows/macOS/Linux).
- Stärken: mehrere Geräte-Ansichten parallel mit gespiegelten Interaktionen, Geräte-Bibliothek + eigene Profile, speicherbare „Preview Suites", Canvas-/Present-Modus, eingebauter MCP-Server für KI-Agenten, Element-Inspector, Alle-Ansichten-Screenshots, Farbsehschwäche-Simulation.
- Schwächen: weniger poliert als Polypane, Entwicklungsaktivität schwankt.
- Für Glassea: MCP-Server als eingebaute Agent-Schnittstelle, gespeicherte Preview-Suites pro User Space, Screenshot aller Ansichten.

## Firefox/Gecko

### Firefox
- Gecko, Open Source, einzige große unabhängige Engine.
- Stärken: volle uBlock-Origin-Power, Multi-Account-Containers, native vertikale Tabs + Tab-Gruppen + lokale Übersetzung, VPN (50 GB/Monat in unterstützten Ländern), Extensions auch mobil.
- Schwächen: Ad-Tech-Experimente von Mozilla nerven Puristen, manche Seiten testen nur Chrome.
- Für Glassea: Container/Profile, Reader, Screenshot, lokale Übersetzung, Cookie-Banner-Ablehnung.

### Zen Browser
- Gecko, Open Source, Arc-inspiriert.
- Stärken: wunderschöne minimalistische UI mit vertikalen Tabs, Workspaces, Split View, Mods/Themes, Firefox-Sync/Extensions.
- Schwächen: jung, schnelllebig, kompakte UI versteckt Dinge.
- Für Glassea: **Design-Ziel für User Space/TV-Shell** – ruhige, vertikale Navigation.

### Tor Browser
- Gecko (ESR) + Tor, Open Source.
- Stärken: Anonymität, einheitlicher Fingerprint, Zensur-Umgehung, First-Party-Isolation überall.
- Schwächen: bewusst langsam, viele Seiten blocken Exit-Nodes, Logins zerstören den Zweck.
- Für Glassea: Vorbild für einen späteren Privat/Tor-Modus.

### Mullvad Browser
- Gecko, Open Source, Tor-Härtung ohne Tor.
- Stärken: Tor-gleicher Fingerprint-Schutz auf Speed, Zero Telemetry, uBlock inklusive, kein Konto nötig.
- Schwächen: ohne VPN ist die IP sichtbar, kein Mobile, kein Sync.
- Für Glassea: Fingerprint-Schutz als Option, Telemetrie-Default aus.

### LibreWolf
- Gecko, Open Source, gehärteter Firefox.
- Stärken: Telemetrie raus, Fingerprint-Schutz an, uBlock vorinstalliert.
- Schwächen: strikte Defaults brechen Seiten (Timezone, Canvas), kein Windows-Updater.
- Für Glassea: Datenschutz-Defaults, aber mit Ausnahmen-UI statt gebrochener Seiten.

### Waterfox
- Gecko, Open Source, unabhängiger Firefox-Fork (Windows/macOS/Linux/Android), Datenschutz-Defaults ohne LibreWolf-Härte.
- Stärken: eingebauter Ad-/Trackerblocker mit Filterlisten + Ausnahmen, keine Telemetrie, DNS über Oblivious HTTP, privater Tab im selben Fenster (eigener Container, löscht beim Schließen), Tree-Tabs, Status-Bar mit voller URL, Firefox-Extensions + Import, UI-Designs (Nova/Proton/Photon).
- Schwächen: kleines Team (Updates hinken), kein Fingerprint-Schutz, Finanzierung über Such-Partner.
- Für Glassea: Blocking per Default mit Ausnahmen, Tree-/vertikale Tabs, privater Tab im selben Fenster.

### Floorp
- Gecko, Open Source, japanischer Firefox-Fork, maximal anpassbar.
- Stärken: Workspaces (optional mit Firefox-Containern), Split View bis 4 Seiten, Web-Panels in der Sidebar, Tree-Style- und vertikale Tabs nativ, granulare UI-Anpassung, Mausgesten, Web-Apps als eigene Fenster, keine Telemetrie per Default.
- Schwächen: Optionsflut überfordert, kleines Team → Updates hinken Firefox hinterher.
- Für Glassea: Workspaces mit Container-Isolation, Split View mit frei einstellbaren Panelbreiten, Web-Panels in der Sidebar statt nur Startseiten-Widgets.

### Midori
- Gecko (Floorp-Basis, früher WebKit), Open Source, schlank.
- Stärken: eingebauter AdBlock pro Seite, Midori Sync, 5 Performance-Profile (inkl. Memory-Saving), MidoriVPN, vertikale Tabs/Workspaces, Midori Center, WebApps auf Android, MPL 2.0.
- Schwächen: mehrfache Besitzer-/Engine-Wechsel, kleines Team, eingeschränkte Extension-Kompatibilität.
- Für Glassea: AdBlock als Default, Performance-/Memory-Profile, vertikale Tabs in der Sidebar.

### SeaMonkey
- Gecko (legacy), Open Source, Internet-Suite (Browser + Mail/News + Feed-Reader + IRC + Composer).
- Stärken: All-in-One, klassisch-dichte UI, Junk-Filter/Tags/S-MIME/LDAP im Mailer, WYSIWYG-HTML-Editor, DOM Inspector, ressourcenschonend.
- Schwächen: alte Gecko-Basis (viele moderne Seiten brechen), langsamer Release-Zyklus, wenige Entwickler, Windows-Builds unsigniert.
- Für Glassea: Startseiten-Editor nach Composer-Vorbild (WYSIWYG/Tags/Code/Vorschau) ausbauen, klassisch-dichtes Theme als Option.

### Pale Moon
- Goanna (eigene Firefox-Fork-Engine), Open Source, klassische XUL-Oberfläche.
- Stärken: volles Theming + XUL/Legacy-Extensions (kein WebExtensions), Zero Telemetrie, Single-Process (ressourcenschonend), FTP/RSS/XSLT/NPAPI, portable Version, Profile-Backup.
- Schwächen: Chrome-zentrierte Seiten brechen teilweise, kleines Sicherheitsteam für eine ganze Engine.
- Für Glassea: tiefe UI-Anpassbarkeit als Option, datensparsame Defaults – aber Warnung: alte Engine ist ein Sicherheitsrisiko, kein Vorbild.

### Basilisk
- Goanna/UXP, Open Source, unabhängiger Mozilla-Fork (Australis-UI).
- Stärken: klassisches Interface, sehr anpassbar, XUL-/Overlay-Extensions ohne Signaturzwang, keine Pflicht-Accounts/Cloud, moderne Standards (JS, HTML, CSS, WASM) langsam nachgezogen.
- Schwächen: eingeschränkte Modern-Web-Kompatibilität, winziges Team, keine Tracking-Protection.
- Für Glassea: lokale Nutzerkontrolle als Prinzip, UI-Stabilität, Anpassbarkeit weiter ausbauen – nicht XUL/NPAPI.

### K-Meleon
- Goanna, Open Source, Windows-nativ (Win32-UI), seit 2000.
- Stärken: extrem wenig RAM durch native Windows-UI, Makro-Sprache + textbasierte Konfiguration für Toolbars/Menüs/Shortcuts, läuft auf alten Windows-Versionen, portabel, übersetzbar.
- Schwächen: veraltete Oberfläche, Grenzen bei modernen Seiten, kaum Entwicklung (letzte stabile 76.4.7 von 2023).
- Für Glassea: Datei-basierte UI-Anpassung (Toolbars, Shortcuts) statt nur Einstellungs-GUI, Makro-/Skript-Hooks, Leichtgewicht als Kernversprechen.

### GNU IceCat
- Gecko (Firefox-ESR-Basis), GNU-Härtung, nur Linux (Guix) + POSIX-Quell-Tarballs.
- Stärken: kompromisslos freie Software, LibreJS (blockt nicht-freies JS), JShelter (per-Domain-Fingerprint-Schutz), eigene Addon-Empfehlungen (Mozzarella).
- Schwächen: Releases hinken weit hinter Firefox (Sicherheitsrisiko), LibreJS bricht große Teile des modernen Webs.
- Für Glassea: Per-Domain-Kontrolle über JS-Beschränkungen statt pauschalem Blocken – ohne den Web-Bruch.

### IronFox
- Gecko, Open Source, gehärteter Firefox für Android (Mull-Nachfolger).
- Stärken: arkenfox-artige Härtung, keine Telemetrie, Tracking-Libs entfernt, Deblobbing (microG/UnifiedPush statt GMS), Fingerprint-Schutz, uBlock Origin über volle Extension-Unterstützung, Updates aus aktuellen Firefox-Releases.
- Schwächen: Android-only, strikte Defaults können Seiten brechen, Community-Projekt.
- Für Glassea: Privacy-Defaults hart statt opt-in, keine Tracking-Libs, dokumentierte Patchliste.

### Firefox Focus / Iceraven
- Firefox Focus: mobiler Datenschutz-Browser (Android GeckoView / iOS WebKit), löscht Verlauf, Cookies, Passwörter auf Knopfdruck und beim Schließen, blockiert Tracker per Disconnect-Listen, Schild zeigt blockierte Tracker pro Seite, bis zu 4 Shortcuts, Opt-in-Telemetrie (deutsch „Firefox Klar" ohne).
- Iceraven: Community-Fork von Firefox Android mit about:config-Zugriff, deutlich mehr Add-ons (mit Warnungen), Tab-Suspendierung, Telemetrie weitgehend raus – Alpha-Qualität.
- Für Glassea: Burn-Button + Auto-Erase, Tracker-Schild pro Seite, Experten-Config-Bereich, Tab-Suspendierung.

## WebKit/KHTML

### Safari
- WebKit, proprietär, Apple-only.
- Stärken: beste Energieeffizienz auf Apple-Hardware, Intelligent Tracking Prevention, Profiles/Tab-Gruppen/iCloud Private Relay, fühlt sich nativ an.
- Schwächen: nur Apple, kleiner Extension-Katalog, langsam bei Standards.
- Für Glassea: Reader, Profile, Tab-Gruppen; Effizienz-Disziplin.

### Orion (Kagi)
- WebKit, proprietär, macOS/iOS/iPadOS (Windows/Linux-Arbeit 2026 eingestellt).
- Stärken: Safari-, Chrome- UND Firefox-Erweiterungen (sogar auf iOS), Zero Telemetry, eingebautes Ad-/Tracker-Blocking, Reader Mode, schnell und akkueffizient, nutzerfinanziert (Abo oder Lifetime).
- Schwächen: Apple-only, Erweiterungskompatibilität nicht perfekt.
- Für Glassea: Chrome-Store-Kompatibilität als Kernversprechen ausbauen, Privacy-Defaults, eigene Dienste nativ integrieren.

### SigmaOS
- WebKit + SwiftUI, proprietär, nur macOS.
- Stärken: Workspaces = getrennte Tab-Listen pro Projekt mit eigenen Profilen/Cookies, Tabs als To-do-Liste (Done/Lock), Ein-Tasten-Shortcuts + Command-Palette, Split Screen, Focus Mode, Airis-KI (bezahlte Limits), Chrome-Store-Extensions (die meisten), Import inkl. Arc.
- Schwächen: nur macOS, steile Lernkurve, seit v1.19.0 (Feb 2025) keine öffentlichen Updates mehr, Extensions/SSO teils fehlerhaft.
- Für Glassea: Tabs-als-To-do und Ein-Tasten-Shortcuts pro User Space, vertikale Tab-Liste, Split Screen + Focus Mode.

### GNOME Web (Epiphany)
- WebKitGTK, Open Source, offizieller GNOME-Browser (Linux), 51.3 (11/2026).
- Stärken: sehr leichte, aufgeräumte UI, tiefe GNOME-Integration, exzellente PWA-Installation, privates Surfen, Passwort-Manager, Tracker-Blocker, Cookie-Kontrolle, Custom CSS, Mausgesten.
- Schwächen: praktisch kein Extension-Ökosystem, WebKitGTK-Kompatibilität gelegentlich holprig.
- Für Glassea: PWA-Install direkt aus dem Startseiten-Editor, minimalistischer UI-Ansatz, integrierter Tracker-Blocker im User Space.

### Konqueror
- Blink (Qt WebEngine), Open Source, KDEs Browser + Dateimanager + Universal-Viewer in einem (KHTML ist der Urahn von WebKit).
- Stärken: tiefe KDE-Integration, Dateimanager mit Dolphin-Funktionen, FTP/SFTP-Client, eingebettete Vorschau via KParts (PDF/Okular, Bilder/Gwenview), KIO, Tabs, Split View, Suchkeywords.
- Schwächen: ruhige Entwicklung (Falkon gilt als modernere KDE-Alternative), schwache Privacy-/Extension-/Kompatibilitätswerte.
- Für Glassea: Split-View-Ansichten, eingebettete Dokument-/Medien-Vorschau statt externer Apps, Adressleiste die URLs, lokale Pfade und Suchkeywords einheitlich behandelt.

### Nyxt
- WebKitGTK/Blink, Open Source, Linux/macOS, in Common Lisp zur Laufzeit programmierbar.
- Stärken: Fuzzy-Suche über Tabs/History/Befehle/Bookmarks, Link-Hinting per Tastatur, Jump Headings, Multi-Tab-Suche, Tab-Gruppen-Operationen, Command-Palette statt Menüs, Emacs-/vi-Keybindings.
- Schwächen: steile Lernkurve ohne Lisp, Nischenprojekt, gelegentlich instabil, kein Windows-Build.
- Für Glassea: zentrale Fuzzy-Command-Palette, Link-Hinting als Tastatur-Navigation, Tab-Gruppen-Operationen im User Space.

### Luakit
- WebKitGTK + GTK, Open Source (GPLv3), Linux/BSD, in Lua erweiterbar (Windows nur via WSL).
- Stärken: vollständig in Lua konfigurier-/skriptbar, Vim-artige Bedienung inkl. Follow-Modus mit Link-Hints, modulare Chrome (Adblock mit Filterlisten, vertikale Tabs, Themes, Bookmarks, History, Downloads, Session), ~9000 Zeilen, sehr ressourcenschonend.
- Schwächen: DIY nötig, kleine Community, kein Extension-Ökosystem, kein eingebauter Tracking-Schutz, Sicherheit hängt an der WebKitGTK-Version der Distribution.
- Für Glassea: Tastatur-first mit Command- und Follow-Modus (Link-Hints), skriptbare Konfiguration im User Space, minimale UI mit optionalen Chrome-Modulen.

### surf
- WebKit2/GTK+, MIT/X, Linux, ~2000 Zeilen C.
- Stärken: zeigt nur Seiten an und folgt Links – keine Tabs/Toolbar (Kombination mit tabbed/dmenu), XEmbed (in andere Apps einbettbar), Steuerung von außen per XProperties, Ctrl-g URL-Eingabe, Patch-Ökosystem, extrem schlank.
- Schwächen: kaum Komfort, Konfiguration nur durch C-Code editieren + Recompile, letztes Release 2.1 (2021).
- Für Glassea: URL/State über eine schlichte externe Schnittstelle setzbar machen, Einbettbarkeit als Komponente anbieten, Keyboard-first mit Ctrl-g-artiger Schnelleingabe.

### Onion Browser
- WebKit (iOS erzwingt WKWebView), Open Source, Tor auf dem iPhone (vom Tor Project empfohlen).
- Stärken: Traffic über drei Tor-Hops, umgeht Zensur, keine Historie („Toss your history"), Tracking abschaltbar, Sicherheitsstufen pro Website inkl. Strict, .onion-Zugriff, prüfbare Codebasis.
- Schwächen: kaum Fingerprinting-Härtung wegen WKWebView, langsam, manche Seiten brechen, Systemtraffic läuft nicht über Tor.
- Für Glassea: Sicherheitsstufen pro Seite statt globalem Schalter, Option „Session beim Schließen verwerfen", ehrlicher Engine-Hinweis im UI.

## Eigene Engine

### Ladybird
- LibWeb (eigene Engine, C++, eigene JS-Engine mit JIT, neue WASM-Engine), Open Source, 501(c)(3)-Nonprofit, Alpha seit 11/2026 (macOS/Linux; Windows/Beta 2027).
- Stärken: echte Engine-Diversität ohne Werbe- oder Suchdeal-Interessen, tiled Compositor, Multi-Thread-Layout, Hardware-Video-Decoding, Private Browsing/Profile/Session Restore/WebRTC/Passkeys, sehr schnelle Entwicklung.
- Schwächen: Alpha (kaputte Seiten/Crashes erwartbar), Privacy-Score 0/3 bei findmybrowser, kein Windows-Build.
- Für Glassea: „keine Monetarisierung/Default-Search-Deals" als Vertrauensargument; keine eigene Engine bauen – Ladybird zeigt das Jahrzehnte-Risiko; WebView2 kann Profile/Private/Session/Passkeys schon.

### NetSurf
- Eigene Engine (C, GPLv2), seit 2002 (RISC OS), modular (Hubbub-HTML-Parser, LibCSS, LibDOM).
- Stärken: extrem klein und schnell, läuft auf Retro-/Embedded-Hardware, viele Frontends (RISC OS, GTK, AmigaOS, Haiku, Atari, Framebuffer), gute CSS-Unterstützung, minimales JS (Duktape).
- Schwächen: minimales JS bricht das moderne Web, kein kompletter nativer Windows-Port.
- Für Glassea: „Keep it small" als UI-Prinzip, Startseiten-Editor als eigenständig testbares Modul, klare Trennung Kern/Frontends.

### Lynx
- Eigene Text-Engine, GPLv2, ältester noch gepflegter Browser (seit 1992), stabil 2.9.3 (05/2026).
- Stärken: HTTP/HTTPS/FTP/Gopher/NNTP, Tabellen als Textlayout, Alt-Text statt Bildern, Cookie-Whitelist/Blacklist, ~140 CLI-Optionen + lynx.cfg, läuft über SSH und auf Retro-Hardware, screenreader-/braille-freundlich.
- Schwächen: kein JavaScript (moderne Seiten bleiben leer), keine Bilder ohne externe Viewer.
- Für Glassea: Link-Nummerierung als reiner Tastatur-Modus, Text-/Reader-Modus, Cookie-Whitelist pro Seite.

### ELinks
- Eigene Text-Engine, GPL, Terminal-Browser (Fork von Links, heute rkd77/elinks).
- Stärken: Tabbed Browsing im TUI, Tabellen/Frames, viele Protokolle (HTTP(S), FTP, Finger, SMB, lokale Dateien, IPv6), persistente Cookies, Hintergrund-Downloads mit Resume, Skripting (Lua/Guile/Perl), Keybinding-Manager, hierarchische XBEL-Bookmarks, extrem sparsam.
- Schwächen: kein echtes JS (experimentell), CSS nur experimentell, langsame Entwicklung.
- Für Glassea: Keybinding-Manager als erstklassiges UI-Feature, menschenlesbare Konfigurationsdateien, XBEL-Import/Export.

### Dillo
- Eigene Engine (C++, FLTK), GPLv3, 2024 nach Jahrzehnt-Pause wiederbelebt (3.2.0), Linux/BSD/macOS/Windows (Cygwin)/Atari.
- Stärken: Echtzeit-Rendering ohne JS (begrenztes CSS), sehr wenig RAM, schnell auch bei großen Seiten, HTTP(S)/FTP/lokal, Plugin-Architektur für Protokolle (Gemini, Gopher, IPFS, Man, Spartan), „Bug Meter" für Standards-Konformität, wenige Abhängigkeiten.
- Schwächen: moderne JS-Seiten laden nicht, dünne Privacy-/Extension-Ausstattung.
- Für Glassea: Plugin-Architektur für Protokolle, Bug-Meter als dezentes Page-Diagnose-Widget, „radikal leicht" als Prinzip.

### w3m
- Eigene Text-Engine, Terminal-Browser + Pager, Open Source.
- Stärken: echte Tabellen-Darstellung, Frames, Farben, Inline-Bilder in fähigen Terminals, Formulare, Maus, Cookies, SSL (optional beim Build), Proxy, Lesezeichen, konfigurierbare Keybindings, Emacs-Integration (emacs-w3m), extrem leichtgewichtig, läuft über SSH.
- Schwächen: kein JavaScript, zwei Render-Durchläufe (Anzeige erst nach vollständigem Laden), kein eigener Cache, Tastenkürzel erfordern Einarbeitung.
- Für Glassea: Tastatur-first als vollwertiger Modus, minimaler Text-/Reader-Modus mit Tabellen-Darstellung, HTML→Text-Export.

## System-Engine

### DuckDuckGo Browser
- System-WebView (WebKit bei Apple, Blink bei Windows), Open Source.
- Stärken: Fire-Button (alles löschen), Cookie-Popups automatisch ablehnen, Duck Player (YouTube ohne Ads/Tracking), E-Mail-Aliase, extrem einfach.
- Schwächen: kaum Extensions, bewusst wenige Power-Features.
- Für Glassea: **direkter Verwandter (WebView2!)** – Fire-Button und Cookie-Banner-Ablehnung sind billige, sichtbare Gewinne.

### Via Browser
- System-WebView (Android), proprietär, ~10-20 MB, Closed Source.
- Stärken: extrem schlank und schnell, ABP-kompatible Filterlisten + eigene Regeln, Userscript-Manager, Startseiten-Editor mit eigenem HTML/CSS, Toolbox (User-Agent-Wechsel, Desktop-Modus, Ressourcen-Sniffer, Netzwerk-Log, Übersetzung, QR), Pro-Website-Einstellungen (Blocker/JS/UA), Gesten, WebDAV-Sync für Lesezeichen.
- Schwächen: Closed Source, keine echte Cloud-/Geräte-Sync, schwache Tracking-/Fingerprint-Abwehr.
- Für Glassea: Startseiten-Editor um freies HTML/CSS erweitern, ABP-Filterlisten/-Abos statt starrer Regeln, Pro-Seite-Einstellungen.

## Vollständig

Alle 54 Browser der Marktliste sind erfasst. Quellen pro Browser: findmybrowser.com/browser/<slug> plus offizielle Seite; einzelne Profilangaben stammen aus Subagenten-Recherche und sind dort als bestätigt markiert.
