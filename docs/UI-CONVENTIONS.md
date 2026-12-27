# UI-Konventionen

## Drag & Drop (Standard)

Das DnD-System der Tab-Leiste ist der verbindliche Standard für **jede** sortierbare Fläche: Tabs, Widgets, Startseiten-Sektionen, Lesezeichen-Kacheln, Shelf.

Verhalten:
- **Zonen statt freier Position:** Einfüge-Linie an den Rändern = einsetzen vor/nach; Outline in der Mitte = tauschen (gleiches Ziel, anderer Slot).
- **Feedback:** 2px Akzent-Linie bzw. 2px Akzent-Outline, Drag-Quelle mit `opacity: .4`.
- **Berechnung:** `getBoundingClientRect()` des Ziels; Mitte = Tauschzone, Randdrittel = Einfügeposition.
- **Datenformat:** `dataTransfer` trägt `<typ>:<id>` (z. B. `widget:wx`, `tab:3`, `section:news`).
- **Persistenz:** Reihenfolge ist Datenzustand und wird sofort im Profil gespeichert (`startcfg` → `profox-data/start.json` für die Startseite, Browser-State für Tabs).
- **Tastatur-Alternative Pflicht:** jede DnD-Fläche braucht eine tastaturbedienbare Variante (Alt+Pfeil oder Buttons), siehe UI-Audit.
- **Reduced Motion:** Einfüge-/Tausch-Animationen fallen unter `prefers-reduced-motion` weg.

Regel: neue sortierbare UI übernimmt dieses Muster, statt eigenes DnD zu erfinden.
Geplante Engine-Ablösung (Pointer Events, Spring, FLIP): `docs/DND.md`.

## Split View

- **Split View:** Pro Fenster höchstens zwei Panes (Pane 0 links, Pane 1 rechts), je ein Tab.
  Tabs behalten den Tab-Begriff und tragen `pane: 0|1`. Die beide Panes teilen sich die
  Content-Fläche 50/50. Umschalten per `cc:split`, Alt+Shift+S oder Tab-Rechtsklick-Menü
  („In geteilter Ansicht öffnen"). Startet mit dem zuletzt aktiven anderen Tab oder einem
  neuen Tab in Pane 1.
- **Aktive Pane:** Ein Klick in eine der beiden Seiten (Content-JS meldet `paneclick`) oder
  ein Klick auf einen Tab in der Tab-Leiste macht deren Pane zur aktiven Pane.
  Die Tab-Leiste zeigt alle Tabs und markiert bei Split jeden Tab mit „1"
  (links) bzw. „2" (rechts); Adressleiste und Navigation gelten für den aktiven Tab der
  aktiven Pane. Schließen des letzten Tabs einer Pane beendet den Split. Der Split-Zustand
  wird nicht persistiert (private Fenster hinterlassen keine Spuren).

## Fokus

- `:focus-visible` mit Akzent-Ring (`outline: 2px solid var(--accent); outline-offset: 2px`), nie `outline: none` ohne Ersatz.
- Dialoge: Fokusfalle, `role="dialog"`, `aria-modal="true"`, Fokus nach Schließen zurück auf den Auslöser.

## Kontrast

- Fließtext ≥ 4,5:1, große Schrift ≥ 3:1.
- Bediengrenzen und Fokus-Indikatoren ≥ 3:1 (`--control-border` für Formularrahmen).

## Gradients

- Dezent einsetzen für Tiefe: ein leichter Verlauf (z. B. `color-mix(text 4 %)` oben → transparent) auf Flächen wie Panels und Glas-Elementen.
- Nicht übertreiben: keine bunten Verläufe als Flächenhintergrund, kein Verlaufstext, keine Verläufe auf zentralen Bedienelementen.
- Referenz: Handlebar-Glas und Shields-Panel.
