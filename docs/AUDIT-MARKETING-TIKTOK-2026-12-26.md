# Glassea – Marketing-Audit: TikTok & Kurzvideo (26.12.2026)

**Stand:** v0.6.1 · Basis: `docs/MARKETING.md` (24.12.2026), `README.md`, `.github/workflows/release.yml`
**Frage:** Wie vermarkten wir den Browser, welche Videos kommen auf TikTok und wie?
**Methode:** Abgleich Marketing-Plan gegen Produkt-Realität (Windows-only, WebView2, Open Source, Nische), dann TikTok-Kanal auf Chancen, Voraussetzungen, Formate, Messbarkeit geprüft.

**Legende:** MUSS = ohne das ist der Kanal sinnlos oder schädlich · SOLL = lohnt sich ab Soft-Launch · NICE = später.

---

## Kurzfazit

TikTok ist für Glassea ein **Bekanntheits- und Community-Kanal, kein Installations-Kanal**. Der Zuschauer sitzt am Handy, das Produkt installiert sich nur an einem Windows-PC – der Funnel ist zu lang für Direkt-Conversion. Erfolgskriterium sind deshalb **Saves, Shares, Profilklicks und Markensuche** („Glassea download"), nicht Download-Zahlen aus einem Video.

Stärkstes TikTok-Material ist das, was man in 2 Sekunden **sieht**: User Space als TV-Shell, Startseiten-Editor, eingebauter AdBlocker, 7,8 MB exe. Schwächstes Material: Erklärvideos, „Warum kein AI"-Manifeste, Benchmark-Behauptungen, die man nicht sofort belegen kann.

---

## 1. Ist-Stand: was der Marketing-Plan schon abdeckt

Vorhanden und gut: Positionierung, Zielgruppen, Kanal-Phasen (Reddit/HN/Product Hunt), Metriken-Grundidee, Risiken.

Lücken (MUSS/SOLL):

1. **[MUSS] Kein Kurzvideo-Kanal**: TikTok/Shorts/Reels fehlen komplett.
2. **[MUSS] Keine Landing-Page**: Bio-Link hätte kein Ziel; GitHub-Releases direkt ist mobil eine Sackgasse.
3. **[MUSS] Keine Demo-Assets**: GIF/Video ist Voraussetzung für jedes Video.
4. **[MUSS] SmartScreen**: Das Release ist mit eigenem Schlüssel signiert (`glassea.exe.sig`, Updater-Prüfung), aber **ohne Authenticode-Zertifikat** warnt Windows bei jedem Download („Windows hat den PC geschützt"). Das ist der größte Conversion-Killer nach dem Klick.
5. **[SOLL] Keine Sprachentscheidung**: Deutsch ist Nische und Charakter, Englisch ist Reichweite. Muss entschieden werden, nicht beides halb.
6. **[SOLL] Metriken ohne Kanal-Dimension**: GitHub-Stars zählt nur, wenn man weiß, welcher Kanal sie gebracht hat.

---

## 2. Realismus-Check: TikTok für einen Desktop-Browser

| Faktor | Lage | Konsequenz |
|---|---|---|
| Zielgerät | Zuschauer mobil, Produkt Windows-Desktop | Direkt-Downloads fast null; CTA „Link in Bio, am PC öffnen" |
| Publikum | Tech-Tok ist neugierig, aber konsumiert, statt zu installieren | Views & Saves als Ziel, Downloads als Bonus |
| Produkt-Nische | Browser = Vertrauensprodukt (Passwörter!) | Kommentare à la „ist das Malware?" einkalkulieren, README/SAFETY verlinken |
| Stärke | Visuell spektakuläre UI (User Space, Startseiten-Editor) | Eye-Candy-Formate zuerst |
| Alternative | YouTube Shorts hat mehr Desktop-Publikum, Reddit konvertiert schneller | TikTok-Inhalte 1:1 crossposten, Reddit bleibt der Conversion-Kanal |

Realistische Erwartung: **unter 0,1 % der Views werden ein Download**. 100 000 Views ≈ zweistellige Downloads. TikTok lohnt sich also nur, wenn es billig produziert wird (1 Aufnahmetag → 4 Wochen Content).

---

## 3. Gate: Voraussetzungen vor dem ersten Post

- [ ] **Authenticode entscheiden** – SignPath.io (kostenlos für OSS-Projekte) oder Certum-Open-Source-Zertifikat (~100–150 €/Jahr). Ohne das ist jede Reichweite verbrannt.
- [ ] **Landing-Page** (statisch, mobil lesbar): Pitch, 2 Screenshots, Download-Button → GitHub Releases, Hinweis „nur Windows", evtl. „Du bist am Handy? Öffne diese Seite am PC."
- [ ] **Demo-Rohmaterial**: 1 Aufnahmetag – User Space, Startseiten-Editor, AdBlocker, Extension-Install, Torrent (nur mit legalem Inhalt, z. B. Ubuntu-ISO).
- [ ] **Release als Beta deklariert** (v0.7/1.0), CHANGELOG aktuell.
- [ ] **Profil-Setup**: Handle `@glassea`, Avatar `assets\brand\discord-avatar.png`, Name „Glassea – Browser für Windows" (Name ist durchsuchbar!), Bio mit Ein-Zeiler + „Download ↓".
- [ ] **3 Videos vorproduziert**, damit der Start nicht nach 2 Posts abbricht.

---

## 4. Welche Videos: die Slate (nach erwartetem Impact)

Format überall: 9:16, 15–40 s, Hook in den ersten 2 s = das Ergebnis zeigen, Text-Overlays statt Erklärung.

1. **„7,8 MB Browser" (stärkstes Asset)**
   - Hook: Task-Manager/Datei-Explorer zeigt `glassea.exe 7,8 MB` neben dem Chrome-Installationsordner.
   - Inhalt: „Kein Engine-Download – WebView2 ist auf Windows schon da." Kurz öffnen, 3 Tabs laden.
   - Länge 15–20 s · Ziel: Reichweite, Markenname.
   - Wichtig: nur belegbare Zahlen zeigen, keine RAM-Behauptungen ohne Messung.

2. **„Mein Browser sieht aus wie ein Fernseher" (User Space)**
   - Hook: Pfeiltasten-Navigation durch die Rail, Karussells fliegen vorbei.
   - Inhalt: Home, Einstellungen, Verlauf je 2 s.
   - Länge 20–30 s · Ziel: „Was ist das?!"-Kommentare.

3. **„Startseite umbauen wie ein Layout-Tool" (WYSIWYG-Editor)**
   - Hook: 2 Widgets werden gezogen, Raster snappt ein.
   - Inhalt: 40-fach-Timelapse, am Ende das fertige Layout.
   - Länge 15–25 s · Ziel: Saves („wie mache ich das").

4. **„AdBlocker eingebaut, keine Extension"**
   - Hook: Split-Screen mit Werbung links / clean rechts.
   - Inhalt: Shield-Zähler zeigt blockierte Requests.
   - Länge 15–20 s · Ziel: Nutzen sofort verständlich.

5. **„Torrent im Browser" (vorsichtig)**
   - Hook: Magnet-Link rein, Download-Pill erscheint, Datei fertig.
   - Inhalt: **nur legale Inhalte** (Linux-ISO). Piraterie-Demo = Policy-Strike.
   - Länge 20–30 s · Ziel: Alleinstellung.

6. **„Chrome-Extensions aus dem Store"**
   - Hook: Install-Button im Chrome Web Store, Extension erscheint in Glassea.
   - Länge 15–20 s · Ziel: „fehlen mir meine Extensions?"-Einwand killen.

7. **Dev-Story: „Browser in Rust gebaut – ohne eigene Engine"**
   - Hook: `cargo build` läuft durch, Code-Scroll durch `src\main.rs`.
   - Inhalt: Warum WebView2, Repo zeigen.
   - Länge 30–40 s · Ziel: Rust/HN-Publikum, GitHub-Stars.

8. **„Kein AI-Browser" (Stance, positiv formulieren)**
   - Hook: „Dein Browser soll dir nicht beim Denken zuschauen."
   - Inhalt: „Dein Browser, deine Entscheidung." Nicht als Provokation gegen andere, sondern als Prinzip.
   - Länge 15–20 s · Ziel: Profil-Positionierung, Pixelfehler-Risiko: kann negativ wirken → nur testen.

9. **Trailer „Glassea in 30 Sekunden"** – gepinnt, Übersicht aller Features.

10. **„Windows-Browser ohne Edge-Gefühl"** – Tabs, Downloads, Widgets, Toasts.

**Reihenfolge**: erst 1, 3, 4 (visuell + belegbar), dann 2, 5, 6, dann 7–10.
**Was NICHT**: Tanzen/Trends ohne Produktbezug, AI-Hype, Crypto, unbelegte Geschwindigkeitsclaims, „ich habe einen Browser gebaut"-Gesichtsvideos ohne Demo.

---

## 5. Wie produzieren

- **Aufnehmen**: OBS Studio (Fenster-Capture, 60 fps, Mausklick-Effekte an) – oder Windows Game Bar (Win+G). 1920×1080 aufnehmen, danach 9:16 schneiden und zoomen; UI-Text muss lesbar groß sein.
- **Schneiden**: CapCut (gratis) oder DaVinci Resolve. Auto-Untertitel und korrigieren – TikTok schaut stumm.
- **Export**: 1080×1920, H.264, ≤ 60 s.
- **Rhythmus pro Video**: Hook (0–2 s, Ergebnis zeigen) → Demo (2–20 s, schnelle Cuts alle 1–3 s) → Payoff + CTA (letzte 3 s, loop-freundlich enden).
- **Text-Overlays**: max. 6 Wörter pro Einblendung, kontrastreich, obere Drittel frei halten (TikTok-UI).
- **Musik**: Business-Account + Commercial Music Library, oder eigene/royalty-free Tracks.
- **Sprache**: Entscheidung treffen – Empfehlung: Deutsch im Video (Alleinstellung), englische Untertitel für Reichweite.
- **Batch**: 1 Aufnahmetag → 6–8 Rohclips → 4 Wochen Posts.

---

## 6. Posting-Rhythmus

- **Phase A (Woche 1–4)**: 3–5 Posts/Woche, Mischung 3 Demo : 1 Dev-Story : 1 Feature-Deep-Dive. Gleiche Uhrzeit testen (18–21 Uhr DE).
- **Serien ab Woche 3**: z. B. „Browser-Fakt der Woche" – Wiedererkennung statt Einzelvideos.
- **Auswerten nach 12–20 Posts**: 3-s-Hold-Rate (> 60 % = gut), Completion (> 25 %), Saves (> 1 % = Format funktioniert).
- **Zeitdeckel**: max. 5 h/Woche für Social. Sonst frisst es die Produktarbeit (offene Audit-MUSS-Fixes aus `docs\AUDIT-2026-12-23.md`).

---

## 7. Profil & CTA-Pfad

Video → Profil → Bio-Link (Landing-Page) → Download-Button → GitHub Release → SmartScreen → Installation.

Jede Stufe verliert Zuschauer. Deshalb: Landing-Page mobil lesbar halten, „nur Windows" ehrlich anzeigen, GitHub-Repo verlinken (Vertrauen), und in Videos nie „link in description" sagen – nur „Link in Bio".

---

## 8. Hashtags & Suche

TikTok ist inzwischen Suchmaschine: Keyword in Titel, On-Screen-Text und Hashtag wiederholen.

- 3–5 Hashtags, nicht 20: `#browser` `#rust` `#windows` `#opensource` `#techtok` (+ DE-Varianten `#technik` `#softwaretest`)
- Nische halt, damit die Videos Tech-Publikum erreichen statt irgendeines.

---

## 9. Metriken & Abbruchkriterien

- Pro Post: Views, 3-s-Hold, Completion, Saves, Shares, Profilklicks.
- Kanal: Link-Klicks (UTM auf Landing-Page), GitHub-Release-Download-Zähler, Markensuche.
- **Regel nach 20 Posts**: Median-3-s-Hold < 50 % oder Saves < 1 % → Format wechseln. Ein Format mit Saves > 2 % → Serie daraus machen.
- **Abbruch**: Wenn nach 20 Posts kein Format > 50 % Hold erreicht → TikTok auf „Crosspost-only" reduzieren, Budget zurück zu Reddit/HN.

---

## 10. Risiken

- **Plattform-Mismatch** (mobil vs. Desktop) – akzeptiert, deshalb Saves/Profilklicks als KPI.
- **SmartScreen-Warnung** – ohne Authenticode wird Reichweite nicht zu Installationen.
- **Vertrauensfragen** („Browser kann meine Passwörter lesen?") – Kommentar-Antworten vorbereiten, auf README/SAFETY verweisen, nie defensiv reagieren.
- **Torrent-Inhalt** – nur legale ISOs zeigen, sonst Policy-Strike.
- **Zeitfresser** – Zeitdeckel aus §6.
- **Voreiliger Launch** – offene MUSS-Befunde aus dem Code-Audit (23.12.) machen eine öffentliche Beta angreifbar; erst Welle 1, dann Videos.

---

## 11. Nächste Schritte (priorisiert)

1. Authenticode: SignPath-Antrag prüfen (kostenlos für OSS) – 1–2 h Aufwand, entscheidet über jede Conversion.
2. Landing-Page bauen (statisch, mobil, Download-Button → GitHub Releases).
3. Demo-Rohmaterial aufnehmen (1 Tag): User Space, Startseiten-Editor, AdBlocker, Extension, Torrent (legal).
4. 3 Videos schneiden (Slate Nr. 1, 3, 4), Account erst danach anlegen, Phase A starten.
