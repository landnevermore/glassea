# PWA-Plan

**Status: zurückgestellt.** Erst weiterdenken, dann bauen – offene Fragen stehen unten.

Ziel: PWAs getrennt behandeln, an die Taskleiste heften, Favicon zuverlässig speichern und ein Devkit anbieten.

## Status heute

- `src/pwa.rs`: Store installierter Apps (`profox-data/pwa.json`), Manifest-Erkennung, App-Modus mit eigener Titelleiste.
- Installieren über „Als App installieren“ (User Space / Kontextmenü), Entfernen in der Apps-View.
- **Desktop-/Startmenü-Verknüpfungen:** In der Apps-View pro App „Desktop“ oder „Startmenü“ – die
  `.lnk` startet `glassea.exe --app <id>` mit gespeichertem Icon (`profox-data/apps/<id>/icon.ico`,
  aus Data-URL oder HTTP-Icon als PNG→ICO). Entfernen löscht Verknüpfungen und App-Daten mit.
- **Eigene Taskbar-Identität:** Beim `--app`-Start setzt der Prozess eine eigene
  AppUserModelID (`Glassea.App.<id>`), damit Windows die Web-App nicht mit dem Browser-Fenster
  in einer Taskbar-Gruppe zusammenfasst.
- Noch offen: AppUserModelID auch in der Verknüpfung selbst (für die perfekte Icon-/Namenszuordnung),
  Icon-Aktualisierung, Devkit.

## Getrennte Behandlung

- Jede PWA läuft in eigenem Fenster (App-Modus) mit eigener AppUserModelID
  (`Glassea.App.<id>`), damit Windows sie als eigene App in der Taskleiste gruppiert.
- Eigenes Datenverzeichnis pro App für Cache/Session-Zustand, gemeinsames Profil für Cookies
  nur, wenn die PWA es braucht (Standard: eigenes Fenster, gemeinsames Profil).

## Taskleiste anheften

- Windows erlaubt kein programmatisches Anheften mehr. Der korrekte Weg wie bei Edge/Chrome:
  1. Startmenü-Verknüpfung (`%APPDATA%\Microsoft\Windows\Start Menu\Programs\Glassea\<Name>.lnk`)
     mit Ziel `glassea.exe --app <id>`, Icon und AppUserModelID erzeugen.
  2. Nutzer anheften lassen (Rechtsklick → An Taskleiste anheften); die App kann die
     Verknüpfung öffnen und einen Hinweis zeigen.
- Button „An Taskleiste anheften“ in der Apps-View/Devkit erzeugt genau diese Verknüpfung.

## Favicon speichern

- Beim Installieren: Manifest-Icon bevorzugen, sonst das von WebView2 gemeldete Favicon
  (`FaviconChanged`, oft data-URI) in `profox-data/apps/<id>/icon.png` speichern.
- Beim Start der App: Icon aus dem Store in die Titelleiste und die Verknüpfung schreiben
  (.ico aus dem PNG erzeugen).
- Beim Entfernen: App-Ordner inkl. Icon löschen.

## PWA-Devkit

Eigene View im User Space („PWA-Devkit“):

- Liste aller Apps: Name, Start-URL, Icon-Vorschau, Speicherort, installiert am, Status.
- Aktionen: Öffnen, Entfernen, Anheften, Icon neu einlesen, Manifest neu holen.
- „Aktuelle Seite testen“: Manifest der aktiven Seite einlesen, Pflichtfelder prüfen
  (name, start_url, icons, display), Installierbarkeit anzeigen.
- Seite-zu-Browser-API `window.glassea` (existiert bereits für `notify`): erweitern um
  `getManifest()`, `canInstall()`, `install()`, `setTitlebar({...})` – dokumentiert, damit
  PWA-Entwickler direkt gegen den Browser testen können.

## Reihenfolge

1. Fragen unten klären.
2. Icon-Speicherung + Verknüpfung (Anheften).
3. Getrennte Fenster/AppUserModelID.
4. Devkit-View + `window.glassea`-Erweiterung.

## Offene Fragen (erst klären, dann bauen)

### Was braucht eine PWA wirklich?

- Eigenes Fenster/Profil oder Tab im Hauptfenster?
- Welche Web-APIs müssen funktionieren: Notifications, Badge, File-Handler, Protocol-Handler,
  Share, Clipboard, Offline/Service-Worker?
- Icon: Quelle (Manifest oder Favicon), Formate (PNG/ICO), wann wird es aktualisiert?
- Wie aktualisiert sich die PWA selbst – Service Worker + Cache, oder lädt Glassea neu?
- Taskleiste: nur Verknüpfung oder auch Sprunglisten (Jump Lists)?
- Berechtigungen pro App?
- Deinstallation: Daten löschen oder behalten?

### Was braucht das Update-System noch?

- Integrität: exe-Hash/Signatur aus dem Release prüfen (heute nur MZ-Check) – wichtig gegen
  manipulierte Downloads.
- Update-Kanäle (stable/beta) und Rollback auf die Vorversion?
- Changelog in der UI-Sprache, „Später“-Option, Rückmeldung bei manuellem Check?
- Delta-Updates (nur Diff laden) oder reichen ~8 MB exe-Download?
- Update im laufenden Betrieb vs. beim Beenden – beides anbieten?
