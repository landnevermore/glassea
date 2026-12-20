# Tabs zwischen Fenstern (Tear-off & Merge)

Ziel: Tab aus dem Fenster ziehen = eigenes Fenster; Tabs zwischen Fenstern schieben = wieder kombinieren.

## Warum das groß ist

Glassea ist aktuell **Ein-Fenster-Architektur**: ein `Browser` hält genau ein `Window`, eine Chrome-Webview
und `tabs`. Für mehrere Fenster muss das aufgeteilt werden.

## Zielarchitektur

- `WindowState` pro Fenster: `{ window, chrome, tabs: Vec<TabId>, active, uspace }`.
- Globale Tab-Verwaltung: `HashMap<TabId, Tab>` – die Webview gehört immer genau einem Fenster.
- Event-Loop routet Events über die Webview-ID zum richtigen Fenster.
- Alle Fenster laufen im **selben Prozess** (WebView2-Profil darf nur einmal verwendet werden).

## Phasen

1. **Multi-Window-Skeleton:** Fenster-Liste statt einzelnes `Browser`, IPC-Routing per ID,
   Tab-Leisten pro Fenster. Bestehendes Verhalten bleibt bei einem Fenster identisch.
2. **Tear-off:** beim DnD das Fenster-Rechteck prüfen; wird außerhalb losgelassen, erzeugt Rust ein
   neues Fenster und öffnet dieselbe URL dort (WebView2 kann nicht umgehängt werden – neue Webview,
   gleiches Profil), der Tab im Quellfenster schließt.
3. **Merge:** beim Ziehen über ein anderes Glassea-Fenster (`WindowFromPoint`) den Tab dorthin
   verschieben (gleiche URL-Logik) und das Quellfenster ggf. schließen, wenn leer.
4. **Politur:** Tab-Leisten-Reihenfolge pro Fenster, Fokus, Positionsübergabe an das neue Fenster.

## Randbedingungen

- Eine Webview lässt sich nicht zwischen Fenstern umhängen → Inhalt wird neu geladen (Cookies/Session
  bleiben über das gemeinsame Profil erhalten).
- Multi-Instance über mehrere Prozesse ist wegen des WebView2-Profil-Locks keine Option.
- Tear-off braucht die CLI-Argument-Unterstützung nicht zwingend, teilt sich aber den Fenster-Aufbau.
