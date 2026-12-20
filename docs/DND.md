# Drag & Drop v2 – Plan

Ziel: DnD soll sich "wie von Apple" anfühlen – weich, physikalisch, direkt. Heute nutzen wir
HTML5-DnD (`dragstart`/`dragover`/`drop`): kein Touch, hässlicher Browser-Ghost, `dragleave`-Races,
keine Animation. Für v2 ersetzen wir die Engine, nicht die Semantik (Rand = einsetzen, Mitte = tauschen
bleibt laut `UI-CONVENTIONS.md`).

## Entscheidung

Eigene Engine (Pointer Events), keine Fremdbibliothek. `hcg-sortable` wäre technisch passend, hat aber
**keine Lizenz** und darf weder im öffentlichen Repo noch in der Release-exe weitergegeben werden.
MIT-Alternativen wie `formkit/drag-and-drop` wurden erwogen; die eigene Engine bleibt bei unserem
Order-Modell, der Tastatur-Bedienung und der Griff-Menü-Logik.

## Stand

Umgesetzt in `ui/start.html`: Pointer Events statt HTML5-DnD, Ghost-Overlay mit Lift-Scale,
gemeinsame Drop-Ziele per `elementFromPoint`, Einfüge-Linie/Tausch-Outline, Settle-Animation,
FLIP für nachrückende Geschwister, Escape-Abbruch, Auto-Scroll an den Rändern und
geschwindigkeitsabhängiger Tilt. Tastatur (`Alt+Pfeil`) und Griff-Menü unverändert.
Offen: Migration auf weitere Flächen außerhalb der Startseite (Tab-Leiste, Shelf, User Space).

## Was übernehmen wir aus den Inspirationen

| Repo | Was wir daraus nehmen |
|------|----------------------|
| [mblode/perfect-dnd](https://github.com/mblode/perfect-dnd) | Spring-Physik: Karte neigt sich mit der Cursor-Geschwindigkeit (gedämpft, max. Winkel), Settle-Spring auf den Slot (stiffness 200, damping 20, ~5% Overshoot), Euler-Spring auf `requestAnimationFrame` ohne Animations-Lib. |
| [rokobuljan/jsort](https://github.com/rokobuljan/jsort) | Vanilla-Architektur: Pointer Events statt HTML5-DnD, Ghost-Element, Grab-Handle, Swap-Modus, Auto-Scroll an den Rändern, `prefers-reduced-motion`. |
| [html-code-generator/hcg-sortable](https://github.com/html-code-generator/hcg-sortable) | FLIP-Animation für Geschwister + Placeholder-Gap, Grid-Achse, Threshold vor Drag-Start. |
| [kutlugsahin/smooth-dnd](https://github.com/kutlugsahin/smooth-dnd) | Drop-Placeholder und Hardware-beschleunigte CSS-Transitions für das Nachrücken. |
| [formkit/drag-and-drop](https://github.com/formkit/drag-and-drop) | Daten-first: das Layout-Array ist die Wahrheit, das DOM folgt. |
| [SortableJS/Sortable](https://github.com/SortableJS/Sortable) | Referenz für Edge-Cases (Filter, Handle, Delay, Multi-Drag), auch wenn die Engine anders ist. |

## Architektur

- **Pointer Events** (`pointerdown/move/up/cancel`), Touch und Stift inklusive.
- **Ghost-Overlay**: Kopie des gezogenen Elements in einem Shadow-DOM-Container, `position: fixed`,
  folgt dem Cursor mit Spring; Original bekommt einen Placeholder.
- **Placeholder + FLIP**: Geschwister animieren per `transform` in ihre neue Position (First-Last-Invert-Play).
- **Drop-Zonen**: jedes Ziel meldet Slot + Modus (`before` / `after` / `swap`) über dieselbe
  Rand/Mitte-Logik wie heute.
- **Datenmodell bleibt**: `CFG.sections/widgets/tiles` bzw. Tab-Reihenfolge, gespeichert wie jetzt.

## Bewegungsdesign

- **Grab**: `scale 1.0 -> 1.04`, Schatten hoch, 120 ms (`cubic-bezier(.2,0,0,1)`).
- **Follow**: Spring auf Position, leichtes Nachziehen (nicht 1:1 kleben).
- **Tilt**: Rotation nach Cursor-Geschwindigkeit, max. 8°, über ein 100-ms-Fenster gemittelt.
- **Settle**: auf Drop springt der Ghost in den Slot (stiffness 200, damping 20).
- **Reorder**: Geschwister rücken mit FLIP nach (180–220 ms), Placeholder atmet mit.
- **Drop-Feedback**: kurzer Scale-Puls (98% -> 100%) am abgelegten Element.
- **Reduced Motion**: kein Tilt, kein Spring, sofortige Platzierung.

## Interaktion

- Start erst nach 4 px Bewegung (verhindert versehentliche Drags auf Links/Buttons).
- Griffe (`⠿`) bleiben der bevorzugte Handle; ganze Karten nur, wo nichts anderes klickbar ist.
- `Escape` bricht ab und legt das Element zurück.
- Auto-Scroll nahe der Ränder (auch im Lesezeichen-Raster).
- Tastatur bleibt vollwertig: `Alt+Pfeil` verschiebt, `Shift+F10` öffnet das Griff-Menü.
- Mittelklick/Doppelklick-Verhalten der Tabs bleibt unverändert.

## Phasen

1. **Engine**: Pointer-DnD mit Ghost, Lift, Drop-Zonen; eine Fläche (Widgets) als Pilot.
2. **Motion**: FLIP, Placeholder, Spring-Settle, Tilt.
3. **Robustheit**: Auto-Scroll, Escape, Touch, Abbruch bei Fensterwechsel.
4. **Migration**: Tabs, Shelf, Kacheln, Sektionen, Lesezeichen-Reihen im User Space.
5. **Politur**: Reduced Motion, Fokus, Performance bei 100+ Elementen.

## Akzeptanz

- Ziehen fühlt sich direkt an: kein Browser-Ghost, kein Flackern, keine `dragleave`-Lücken.
- Mit Touch bedienbar.
- Reihenfolge bleibt exakt erhalten, abgelegt wird dort, wo die Vorschau war.
- `Alt+Pfeil` und das Griff-Menü funktionieren unverändert.
- Unter `prefers-reduced-motion` keine Spring-/Tilt-Animationen.
