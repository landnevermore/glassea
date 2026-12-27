# Marketing-Plan Glassea

Stand 24.12.2026 · Repo: https://github.com/landnevermore/glassea

## Positionierung

**Ein Satz:** Glassea ist der schlanke Windows-Browser, bei dem dein eigener Space die Startseite ist – User Space mit TV-Shell, WYSIWYG-Startseite, BitTorrent, Chrome-Extensions und eigener AdBlocker, gebaut in Rust auf WebView2.

**Warum anders als die anderen:**
- Kein Engine-Ballast (WebView2 ist auf Windows vorhanden) → winzige exe
- Kein AI-Browser (bewusst) – „dein Browser, deine Entscheidung"
- User Space als eigene TV-große Shell (kein anderer hat das)
- Startseite als echter Editor, nicht nur Theme
- BitTorrent eingebaut (Alleinestellung)
- Eigenes AdBlocking statt Extension-Zwang

**Was NICHT:** kein AI-Hype, keine Crypto/Rewards, keine „Gaming"-Anbiederung. Ehrlichkeit über Grenzen (WebView2 = Windows).

## Zielgruppen (in Reihenfolge)

1. **Windows-Power-User** (Reddit r/browsers, r/Windows11): wollen Anpassbarkeit ohne Chromium-Fork-Ballast.
2. **Rust-/Open-Source-Publikum** (r/rust, HN): interessiert am „Rust-Shell auf WebView2"-Ansatz.
3. **Privacy-sensible Nutzer**: eigene Blocker, kein AI, kein Telemetrie-Hype – aber ehrlich: WebView2-Kern ist Chromium.
4. **Torrent-Nutzer**: sind Downloads in jedem Browser möglich, aber hier integriert.
5. **Deutschsprachige Nutzer**: UI ist Deutsch – das ist ein Nischenvorteil.

## Kanäle

### Phase 0 – Vorbereitung (jetzt, ohne Launch)
- README polieren: Screenshot/GIF, Ein-Satz-Pitch, Feature-Tabelle, „Warum kein AI", Installationsanleitung.
- GitHub-Repo: Topics setzen (`browser`, `rust`, `webview2`, `windows`, `adblocker`), Releases sauber pflegen (CHANGELOG hängt automatisch am Release), Issue-Templates.
- Demo-Assets: 60-Sekunden-GIF (User Space öffnen, Startseite editieren, Download, AdBlocker-Shield), 3 Screenshots.
- Landing-Page (statisch, später): Pitch, Screenshots, Download-Button → GitHub Releases.
- AlternativeTo-Eintrag, findmybrowser.com-Eintrag (die Seite, die wir für den Vergleich genutzt haben) anfragen.

### Phase 1 – Soft-Launch (nach Welle 1: Privatmodus, Find/Zoom, AdBlocker v0)
- Release v0.7/1.0 als „Beta" kennzeichnen.
- r/browsers + r/Windows11 Post (deutsch/englisch), kurze Demo-GIF.
- Hacker News „Show HN: Glassea – a Rust browser shell on WebView2" (nur wenn Build öffentlich nachvollziehbar ist).
- Discord/Issues öffnen, Beta-Feedback-Schleife.

### Phase 2 – Öffentlicher Launch (nach Welle 2)
- Product Hunt, Browser-Newsletter (Rust Weekly, This Week in Rust), YouTube-Kurzvideos (Linus Tech Tips ist unrealistisch, aber kleine Tech-Kanäle anfragen).
- Vergleichsseiten: „Glassea vs Chrome/Edge/Brave" selbst schreiben (Blog oder docs).
- Blogpost: „Warum wir WebView2 statt eigener Engine nutzen" (technische Story zieht HN/Reddit).

## Assets-Checkliste

- [ ] README mit Pitch + Screenshot + GIF
- [ ] 60-s Demo-GIF / -Video
- [ ] Landing-Page (statisch)
- [ ] Press-Kit (Logo SVG/PNG, Farben, Ein-Zeiler)
- [ ] Vergleichstabelle Glassea vs Chrome/Edge/Brave/Arc-Nachfolger
- [ ] „Kein AI"-Statement (als Positionierung, nicht als Provokation)
- [ ] Roadmap öffentlich (docs/BROWSER-VERGLEICH.md, zusammengefasst)

## Metriken

- GitHub: Stars, Releases-Downloads, Issues
- Convert: Landing-Page → Download-Klicks
- Retention: Wiederkommen nach 7 Tagen (später anonyme Statistik – oder bewusst gar keine, das ist eine Entscheidung)

## Risiken

- Browser-Markt ist brutal (Chrome 70 %, Edge Default). Realistisch: Nische gewinnen, nicht den Massenmarkt.
- WebView2 = Windows-only schränkt Reichweite ein – ehrlich kommunizieren.
- Ohne Tests im Repo ist ein öffentlicher Launch riskant: erst Stabilität (Welle 1), dann Marketing.

## Nächste Schritte

1. README + Demo-GIF vorbereiten (nach AdBlocker v0, dann zeigt die Demo etwas Besonderes).
2. Landing-Page als statische Seite.
3. Soft-Launch-Runde auf Reddit/HN nach Welle 1.
