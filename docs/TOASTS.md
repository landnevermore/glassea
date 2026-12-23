# Toast-System

Alle Meldungen an den Nutzer laufen über Toasts unten rechts im ganzen Fenster – nie über
`alert`, neue Sonderkästen oder stille Fehler. Diese Notiz ist die Abmachung: **neue
Meldungen immer hierüber**, bestehende Nutzungen erweitern statt neu erfinden.

Die Implementierung ist geteilt: `ui/toast.js` wird per Platzhalter `__TOAST_JS__` in
`ui/chrome.html` und in `CONTENT_JS` eingebettet. Gerendert wird in einem Shadow DOM
(Schutz vor Seiten-CSS), alle Styles inline (CSP-fest).

## Optik

- Unten rechts im Fenster (`#__profox_toast_host`, `position: fixed; right/bottom: 16px`) – immer
  dieselbe Position, egal welche Meldung kommt.
- **Genau ein Toast**: eine neue Meldung ersetzt die vorherige sofort; nur die Art (Icon/Farbe)
  wechselt. Kein Stapel, kein Fluten.
- Island-Optik wie Leiste/User Space: dunkle Karte `rgba(30,30,34,.92)` bzw. helle
  `rgba(249,249,249,.95)`, Glas-Blur, 1px Rand, Radius 10, weicher Schatten mit Innen-Highlight.
- Linke Akzentkante + Icon-Badge in der Art-Farbe: `info`/`download` blau, `success` grün,
  `error` rot, `key` gelb.
- Einblenden von unten (8px + Fade, 180 ms), Klick schließt sofort.
- Auto-Schließen: 5 s, Fehler 8 s, optional eigener `timeout`.

## Wo es erscheint

- User Space offen: in der Leisten-Webview (die deckt dann das Fenster).
- Sonst: in der aktiven Seite – dadurch immer unten rechts im Fenster, nicht in der Leiste.

## API

Gemeinsam (`ui/toast.js`):

```js
window.__profoxToast(kind, title, text, timeout?)  // kind: info | success | error | download | key
```

Leiste (`ui/chrome.html`):

```js
window.profox.toast(kind, title, text, timeout?)  // Alias auf __profoxToast
window.profox.credNotice(text)                    // Alt-Aufruf, mappt auf toast('key', 'Passwörter', text)
```

Shell (`src/main.rs`):

```rust
self.toast("info", "Titel", "Text");  // routet: User Space -> Leiste, sonst aktive Seite
```

Seite (Inhalt, `CONTENT_JS`):

```js
window.glassea.notify('Text');  // -> ipc "toast <text>" -> self.toast("info", "", text)
```

## Aktuell verdrahtet

- Download fertig / fehlgeschlagen (`UserEvent::DownloadDone` aus `downloads.rs`).
- Passwort-Aktionen: Import-Ergebnis, Entsperren abgebrochen, Hello/PIN nicht verfügbar.
- Firefox-Import-Notiz beim Start.
- App installiert / entfernt (`install_pwa`, `cc:appremove`).
- Seiten-Nachrichten über `window.glassea.notify`.

## Regeln

1. Kein neuer Meldungs-Kasten ohne Toast-Bezug – erst prüfen, ob `profox.toast` reicht.
2. `kind` passend wählen: `error` für Fehlschläge, `success` für abgeschlossene Aktionen,
   `key` für Passwörter, `download` für Dateien, sonst `info`.
3. Titel = Bereich („Downloads“, „Passwörter“), Text = konkrete Meldung.
4. Keine Secrets in Toast-Texten (Passwörter, Tokens).
5. Wer eine neue Meldung verdrahtet, ergänzt sie in „Aktuell verdrahtet“.
