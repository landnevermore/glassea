# Safety / Security – Stand 23.12.2026

Diese Datei fasst zusammen, was Glassea an Sicherheitsmechanismen hat, was am 23.12.2026 behoben wurde und was offen ist. Details: `docs\AUDIT-2026-12-23.md` (76 Befunde), `docs\BLOCKING.md` (AdBlocker-Spec).

## Entscheidungen
- **Kein AI-Browser** (23.12.2026): keine KI-Assistenz, keine AI-Sidebar, keine Agenten, keine Cloud- oder lokalen Modelle. Das KI-Modul im User Space wurde entfernt.
- **Eigener AdBlocker geplant** (ABP-kompatible Listen, Spec `BLOCKING.md`) statt Extension-Zwang.
- **Kein cmd.exe für Fremd-Strings:** Dateien/URLs werden über `ShellExecuteW` geöffnet, nie über die Kommandozeile.
- **Content-IPC ist nicht vertrauenswürdig:** `window.ipc` ist in jeder Seite. Privilegierte Kommandos nur von eingebauten Seiten (Startseite via `is_start`, Store-Install nur von der Chrome-Web-Store-Domain).
- **Passwort-Store:** DPAPI-verschlüsselt, Datei-ACL nur für den Nutzer, optionaler PIN (5-Minuten-Unlock). Der Store wird beim Start geladen; ist er nicht lesbar, ist Speichern gesperrt (sonst würde ein neuer Save alle alten Passwörter überschreiben).

## Behoben am 23.12.2026 (Welle 0 aus dem Audit)
1. Passwort-Store beim Start laden + Speicher-Sperre bei Ladefehler; `save_store` meldet Fehler (`Result`) statt sie zu verschlucken.
2. `cc:extremove` canonicalize-Check – nur direkter Unterordner von `profox-data\extensions` löschbar (kein `..`/Trailing-Space-Trick).
3. `startcfg` nur von der eingebauten Startseite; `extinstall` nur von `chromewebstore.google.com` / `chrome.google.com/webstore`.
4. `ShellExecuteW` statt `cmd /C start` für Download-Dateien und `openExternal` (keine Metazeichen-Injection mehr).
5. Extension-Manifest-Pfade (Icon, `managed_schema`) dürfen den Extension-Ordner nicht verlassen; Icon-Read auf 1 MiB begrenzt.
6. CRX-Header-Längen: `bytes.get(offset..)` statt Panik bei überdimensionierten Längen (Store-Install und Start-Extraktion).
7. Tab-Gruppen-Chips: DOM via `createElement`/`textContent` statt `innerHTML` (XSS im privilegierten Chrome-Webview).
8. `javascript:`/`data:`-Links aus Fremddaten (Widget-Links, Feed-Karten, Such-Vorschläge, Startseiten-Tiles) werden nicht mehr verlinkt.
9. JSON-Stores atomar (Temp + Rename): bookmarks, pwa, downloads, history, profile, start.json; kaputtes JSON wird als `.json.corrupt` behalten statt still überschrieben.
10. `storeGet`/`storeSet`-Rekursion behoben (Einstellungen wurden nie gespeichert).
11. Tastatur-Reorder der Tabs: `apply(order, id)` statt `apply()` (keine TypeError).

## Offen (bewusst, braucht Entscheidung)
- **Update-Signierung:** Self-Update prüft nur `MZ` + Größe. Nötig: Release-Signatur (z. B. minisign/ed25519) mit eingebettetem Public Key und CI-Signierung – braucht Key-Management durch den Nutzer.
- **Privacy-Defaults:** HTTPS-only, GPC/DNT, DoH, Third-Party-Cookie-Einschränkung, finale SmartScreen-Entscheidung.
- **AdBlocker:** Spec liegt in `BLOCKING.md`, Umsetzung offen.
- 61 weitere Befunde aus dem Audit (40 SOLL, 20 NICE, 1 MUSS-Nachbar) – vollständig in `AUDIT-2026-12-23.md`.

## Wo was liegt
- Repo: `D:\Coding\PROFOX\docs\AUDIT-2026-12-23.md`, `D:\Coding\PROFOX\docs\SAFETY.md`, `D:\Coding\PROFOX\docs\BLOCKING.md`
- Vault (Obsidian): `F:\ObsidianVault\Projects\PROFOX\` – Index `PROFOX.md` verlinkt alle Notizen.

## Weiterarbeiten
1. Nächster Sicherheits-Schritt: Update-Signierung entscheiden (Key erzeugen, Release-CI signieren, `updater.rs` verifiziert).
2. Danach Privacy-Defaults + `BLOCKING.md` umsetzen.
3. Vor jedem Feature: `cargo check --all-targets` grün halten; das Repo hat keine Tests – neue riskante Logik bekommt mindestens einen Test.
