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

## Fokus

- `:focus-visible` mit Akzent-Ring (`outline: 2px solid var(--accent); outline-offset: 2px`), nie `outline: none` ohne Ersatz.
- Dialoge: Fokusfalle, `role="dialog"`, `aria-modal="true"`, Fokus nach Schließen zurück auf den Auslöser.

## Kontrast

- Fließtext ≥ 4,5:1, große Schrift ≥ 3:1.
- Bediengrenzen und Fokus-Indikatoren ≥ 3:1 (`--control-border` für Formularrahmen).
