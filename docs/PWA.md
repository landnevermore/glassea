# PWA-Plan

Ziel: PWAs getrennt behandeln, an die Taskleiste heften, Favicon zuverlässig speichern und ein Devkit anbieten.

## Status heute

- `src/pwa.rs`: Store installierter Apps (`profox-data/pwa.json`), Manifest-Erkennung, App-Modus mit eigener Titelleiste.
- Installieren über „Als App installieren“ (User Space / Kontextmenü), Entfernen in der Apps-View.
- Kein Taskleisten-Pinning, kein gespeichertes Icon außer dem Manifest-Wert, kein Devkit.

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

1. Icon-Speicherung + Verknüpfung (Anheften).
2. Getrennte Fenster/AppUserModelID.
3. Devkit-View + `window.glassea`-Erweiterung.
