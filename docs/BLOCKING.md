# AdBlocker (eigene Engine) – Spec

**Entscheidung 23.12.2026:** Glassea bekommt einen eigenen AdBlocker im Shell (Rust), kompatibel mit dem ABP-Filterlisten-Ökosystem – nicht nur einer, sondern beliebige Listen importierbar/aktualisierbar.

## Ziel
- Werbung, Tracker, Malware-Domains blocken, ohne Extension.
- Standard: kuratierte Liste an; Nutzer kann jede ABP-kompatible Liste per URL hinzufügen.
- Per-Site-Ausnahmen (Shields an/aus), Zähler pro Tab sichtbar im User Space.

## Nicht-Ziel (v1)
- Kein eigener Filterlisten-Editor in der UI.
- Keine Element-Zapper-UI (später).
- Kein Cloud-Sync der Listen.

## Technik
- **Engine:** `adblock` (adblock-rust, dieselbe Engine wie Brave) als Crate – ABP-Syntax, kosmetische Filter, Ausnahmen, Regex-Fallback. Fallback bei nicht ladbarem Crate: eigener Domain-Matcher (`||domain^` + Ausnahmen) als v0.
- **Listen-Download:** `ureq` (schon im Projekt).
- **Request-Integration:** WebView2 `WebResourceRequested` (Filter `*`) auf jeder Tab-WebView; Matching mit URL, Request-Typ und Third-Party-Info; blockieren per `SetBlocked(true)`.
- **Kosmetik:** CSS-Injection aus den kosmetischen Regeln der Engine pro Domain nach NavigationCompleted.
- **Speicherort:** `profox-data\filters\<liste>.txt` + `filters.json` (URL, aktiv, zuletzt aktualisiert, Regelzahl).
- **Shields:** `profox-data\shields.json` (Domain -> an/aus).

## Default-Listen (kuratiert, aktualisierbar)
1. EasyList (Werbung)
2. EasyPrivacy (Tracker)
3. uBlock Origin filters – Badware/Malware-Gefahr
4. Peter Lowe (Malware/Ads)
5. EasyList Germany
6. OISD small (optional)

Weitere Listen (AdGuard, Fanboy, Regionallisten, Steven Black) sind per URL importierbar – „alle Listen" = das gesamte ABP-Ökosystem ist kompatibel, nicht alle Listen sind vorinstalliert.

## UI
- Shield-Button in der Leiste mit Block-Zähler der aktiven Seite.
- User Space: Shields-Panel (Seite an/aus, Zähler, Liste der blockierten Requests auf Anfrage), Filterlisten-Manager (an/aus, hinzufügen per URL, aktualisieren, Regelzahl).

## Phasen
1. **v0 (Fundament, ~1 Tag):** `src/blocking.rs` mit Domain-Matcher, Bundled-Kompaktliste, WebResourceRequested-Hook, Zähler, per-Site-Toggle, Shield-Badge. Tests: Parser + Suffix-Match.
2. **v1 (~2-3 Tage):** adblock-rust statt Eigenmatcher, Listen-Download/-Update per ureq, Manager-UI, kosmetische Filter.
3. **v2:** Element-Zapper, Listen-Abo-Auto-Update im Hintergrund, Stats pro Domain, Malware-Warn-Interstitial.

## Risiken / offen
- Ob `adblock`-Crate und neue Dependencies hier offline baubar sind: erst `cargo add` testen; sonst v0-Eigenmatcher.
- Performance: Engine-Match pro Request ist bei Brave erprobt, Messung bei uns nötig (große Listen ~100k Regeln).
- WebView2-Request-Typen (Script/Bild/XHR) müssen im Handler korrekt weitergereicht werden.
- HTTPS-only und Cookie-Defaults sind separate Bausteine der Privacy-Defaults, nicht Teil dieser Spec.
