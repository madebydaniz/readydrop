<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../branding/banner-dark.webp"><source media="(prefers-color-scheme: light)" srcset="../branding/banner-light.webp"><img src="../branding/banner-light.webp" width="1200" alt="ReadyDrop mit App-Symbol und einer schwebenden Ablage für Fotos und Dokumente"></picture></p>

<h1 align="center">Eine Ablage für Dateien aus vielen Ordnern</h1>

<p align="center">Sammle Dateien aus verschiedenen Apps auf einer schwebenden Ablage. Ordne sie, bearbeite Kopien direkt in ReadyDrop und ziehe das Ergebnis in eine andere App oder einen Ordner.</p>

<p align="center" dir="ltr"><a href="../../README.md">English</a> · <strong>Deutsch</strong> · <a href="README.fa.md">فارسی</a></p>

<p align="center"><strong>In Entwicklung</strong> · <kbd>Rust</kbd> <kbd>GPUI</kbd> <a href="../../LICENSE"><kbd>MIT</kbd></a></p>

<p align="center"><a href="#wozu-eine-ablage">Überblick</a> · <a href="#funktionen-im-überblick">Funktionen</a> · <a href="#bildschirmfotos">Bilder</a> · <a href="#abläufe-im-alltag">Abläufe</a> · <a href="#erste-schritte">Einstieg</a> · <a href="#dokumentation">Anleitungen</a> · <a href="#aus-dem-quellcode-bauen">Quellcode</a> · <a href="#mitwirken">Mitmachen</a></p>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/de/dark/hero.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/de/light/hero.webp"><img src="../screenshots/de/light/hero.webp" width="880" alt="Zwei Ablagen unter macOS, rechts zwei ausgewählte Fotos neben einer PDF- und einer Videodatei"></picture></p>

## Wozu eine Ablage?

Für eine E-Mail brauchst du ein unterschriebenes PDF aus den Downloads, zwei Fotos aus dem Projektordner und einen Screenshot aus der Zwischenablage. Lege jedes Fundstück gleich auf die Ablage. Wechsle zwischen Fenstern, prüfe die Auswahl und verkleinere nur die Fotos. Danach ziehst du alle Anhänge auf einmal in die Nachricht.

- **Ordnung halten.** Nutze für jede Aufgabe eine eigene Ablage. Docke sie am Rand an, wenn du Platz brauchst, und hefte sie für morgen an.
- **Ergebnis prüfen.** Kontrolliere Dateinamen, geschwärzte Stellen und Dateigrößen vor der Weitergabe.
- **Arbeitsschritte wiederholen.** Sichere den Ablauf für die nächsten Belege, Fotos oder Videos.

<details>
<summary>Zwei Fotos auf der Ablage komprimieren (englische Oberfläche)</summary>

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="../screenshots/en/dark/compress.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="../screenshots/en/light/compress.webp">
    <source media="(prefers-color-scheme: dark)" srcset="../animations/image-batch-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="../animations/image-batch-light.webp">
    <img src="../screenshots/en/light/compress.webp" width="520" alt="Zwei ausgewählte Fotos, Komprimierung, Größenvergleich und aktualisierte Ablage">
  </picture>
</p>

</details>

## Funktionen im Überblick

### Sammeln und ordnen

- [Schwebende Ablagen](../features/shelves.md) — Unter macOS kannst du beim Ziehen die Maus schütteln, eine festgelegte Sondertaste halten oder ein Tastenkürzel verwenden. Verschiebe Ablagen zwischen Bildschirmen, sortiere die Raster- oder Listenansicht und ziehe alle oder nur ausgewählte Objekte heraus. Vergib Namen und Farben, nutze verfügbare lokale Namensvorschläge, docke am Rand an oder öffne angeheftete und letzte Ablagen erneut.
- [Zwischenablage](../features/clipboard.md) — Füge Dateien, transparente Screenshots, Weblinks und mehrzeilige Notizen ein. Wähle die Zielablage oder fasse lesbare Textinhalte zusammen. Unter macOS kannst du auch Pfade kopieren, wenn die Ablage nur externe Dateien enthält. Ein abgelegter Link bleibt ein Link.
- [Dateiverwaltung](../features/file-management.md) — Öffne Dateien, zeige sie im Dateimanager an oder prüfe ihre Eigenschaften. Kopiere oder verschiebe sie, löse Namenskonflikte und prüfe die Vorschau beim Umbenennen mit Zähler, Datum oder Textersetzung. Wenn du nur einen Verweis entfernst, bleibt die Datei auf dem Datenträger.

### Dokumente und Medien vorbereiten

- [Fotos](../features/images.md) — Begrenze Breite, Höhe oder lange Seite, konvertiere transparente Bilder, stelle die JPEG-Qualität ein und vergleiche die Dateigrößen. Entferne gezielt GPS-, Datums-, Kamera- oder Urheberangaben.
- [PDFs](../features/pdf.md) — Ordne Bilder und PDFs, lege Ränder und Bildanpassung fest, füge Dokumente zusammen, komprimiere Datenströme verlustfrei oder mache Scans durchsuchbar.
- [PDF in Word umwandeln](../features/pdf.md#edit-a-pdf-in-word) — Erstelle pro PDF eine bearbeitbare DOCX-Datei. ReadyDrop erkennt Text in Scans lokal. Vergleiche das rekonstruierte Layout, die Lesereihenfolge und Zahlen mit dem Original.
- [Texterkennung](../features/ocr.md) — Lies eingebetteten PDF-Text aus oder erkenne Text in Bildern lokal. Kombiniere installierte Sprachen, verwalte Sprachpakete und kopiere den Text. Die persische Erkennung ist experimentell. Prüfe gemischte Schriften, Ziffern und Lesereihenfolge.
- [Markdown](../shared/markdown.md) — Wandle PDFs, Word-Dokumente oder Excel-Blätter in bearbeitbaren Text um. Wähle die PDF-Texterkennung und bei Excel die sichtbaren, auch ausgeblendeten oder einzelne Blätter.
- [Intelligente Schwärzung](../shared/smart-redaction.md) — Prüfe vorgeschlagene E-Mail-Adressen, Telefon- und Kartennummern, IBANs, IP-Adressen, Zugangsdaten und Passwörter. Suche nach Text oder regulären Ausdrücken, markiere Text oder zeichne Masken. Vergrößere die Vorschau, kläre Überschneidungen und Teiltreffer bei Zahlen, vergleiche beide Ansichten und bestätige jede Datei bzw. PDF-Seite.
- [Video](../features/video.md) — Konvertiere und komprimiere Videos, gib eine Zielgröße vor, ändere die Auflösung, schneide den Bildausschnitt zu oder entferne unterstützte Metadaten. Füge Text oder ein Logo als Wasserzeichen ein, ändere das Tempo, entferne Ton, erstelle GIFs oder wandle HDR in SDR um. Vergleiche Einzelbilder und Größen. Encoder und Hardwarebeschleunigung hängen von der Laufzeitumgebung ab.
- [Archive](../features/archives.md) — Prüfe den Inhalt, wähle die Kompression und schließe Dateien per Muster aus. Verwende AES-256 mit einem eingegebenen oder gespeicherten Passwort. Bei ZIP bleiben Namen sichtbar. Bei 7z kannst du sie mitverschlüsseln.

### Wiederholen und anpassen

- [Abläufe](../features/workflows.md) — Wähle die Eingaben pro Schritt, verwende frühere Ausgaben, behalte Zwischenergebnisse und sichere den Ablauf. Lege Vorgaben für die App, eine Ablage oder einen einzelnen Durchlauf fest. Verfolge den Fortschritt, brich ab oder wiederhole fehlgeschlagene Aufgaben, ohne fertige Ausgaben desselben Durchlaufs erneut zu erzeugen.
- [Videoautomatisierung](../features/automation.md) — Wende eine gesicherte Vorgabe auf neue Videos in einer Ablage oder einem überwachten Ordner an. Automatisch erzeugte Kopien landen neben den Originalen.
- [Einstellungen](../features/settings.md) — Übernimm das Systemdesign oder wähle Hell oder Dunkel. Passe je nach Plattform Gesten, Ausnahmen, Tastenkürzel, Doppelklick, Sortierung, Menü, Verlauf, Speicher und Updates an.
- [Schnellstartanleitung](../features/onboarding.md) — Wähle aus 34 Oberflächensprachen, darunter Sprachen mit Schreibrichtung von rechts nach links. Folge sieben kurzen Lektionen oder erkunde alle 36 Lektionen. Starte die animierte Anleitung erneut, gehe zurück oder überspringe optionale Sprachpakete und Berechtigungen. Reduzierte Bewegung wird auf unterstützten Systemen berücksichtigt.

## Bildschirmfotos

In **Raster** und **Liste** sind unter macOS dieselben zwei Fotos ausgewählt. Darunter zeigt die englische PDF-Prüfung zwei E-Mail-Adressen und einen von Hand markierten Bereich.

<p align="center">
  <picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/de/dark/overview.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/de/light/overview.webp"><img src="../screenshots/de/light/overview.webp" width="410" alt="Zwei markierte Bilder im Raster"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/de/dark/list.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/de/light/list.webp"><img src="../screenshots/de/light/list.webp" width="410" alt="Dieselbe Auswahl mit Dateigrößen in der Liste"></picture>
</p>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/manual.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/manual.webp"><img src="../screenshots/en/light/manual.webp" width="1180" alt="Englische Ansicht der PDF-Prüfung mit einem manuell markierten Bereich und zwei vorgeschlagenen E-Mail-Adressen"></picture></p>

<details>
<summary>Kompakte Ablage, Bildgröße und Schnellstart ansehen</summary>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/de/dark/compact.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/de/light/compact.webp"><img src="../screenshots/de/light/compact.webp" width="306" alt="Kompakte Ablage mit Foto"></picture></p>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/de/dark/resize.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/de/light/resize.webp"><img src="../screenshots/de/light/resize.webp" width="516" alt="Größenvorgaben für mehrere Bilder"></picture></p>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/de/dark/tour.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/de/light/tour.webp"><img src="../screenshots/de/light/tour.webp" width="724" alt="Erste Lektion der Schnellstartanleitung"></picture></p>

</details>

## Abläufe im Alltag

| Aufgabe | Vorgehen |
| --- | --- |
| Anhänge verschicken | Dateien aus mehreren Ordnern sammeln, Anzahl prüfen und in den Entwurf ziehen. |
| Webgalerie vorbereiten | Fotos wählen, lange Seite begrenzen und [komprimierte Kopien vergleichen](../features/images.md#compress-images). |
| Belege ablegen | Fotos nach Datum anordnen, ein PDF erstellen und mit der Option zum Einpassen die Ränder erhalten. |
| Scan durchsuchen | PDF durchsuchbar machen und eine bekannte Zahl auf einer gedrehten Seite prüfen. |
| Gedruckte Notiz kopieren | Foto einfügen, Text extrahieren und vor dem Kopieren prüfen. |
| Foto teilen | GPS- und Gerätedaten aus einer Kopie entfernen, dann die Metadaten kontrollieren. |
| Vertrag weitergeben | Jede Seite prüfen, fehlende Masken zeichnen und die exportierte PDF-Datei erneut öffnen. |
| Uploadgrenze einhalten | Höchstgröße in kB setzen, gegebenenfalls geringere Auflösung zulassen und das Video abspielen. |
| Übergabe schützen | Verschlüsseltes Archiv anlegen, Entpacken testen und Passwort getrennt senden. |
| Monatliche Aufgabe wiederholen | [Ablauf für fünf Seiten](../features/workflows.md#build-a-five-page-packet) sichern und die Eingaben bei jedem Durchlauf prüfen. |

## Unterstützte Formate

| Eingabe | Mögliche Ergebnisse |
| --- | --- |
| Unbewegte Bilder in JPEG, PNG, WebP | JPEG, PNG, WebP, PDF, TXT oder geschwärztes PNG |
| PDF | Kombiniertes, optimiertes oder durchsuchbares PDF, TXT, bearbeitbares DOCX, Markdown oder geschwärztes PDF aus reinen Bildseiten |
| DOCX, XLSX | Die Markdown-Konvertierung kann gespeicherte, eventuell veraltete Formelergebnisse verwenden. Smart Redaction verarbeitet [unterstützte](../shared/smart-redaction.md) Word-Dokumente und statische Arbeitsmappen. Die geschwärzte Excel-Kopie verliert ihre Formatierung. |
| UTF-8-Text in TXT, MD, Markdown | Geschwärzte Textkopie im jeweiligen Format |
| MP4, M4V, MOV, WebM, MKV | MP4 (H.264 oder HEVC), WebM (VP9 oder AV1) oder stummes GIF bei geeigneten Spuren |
| Lokale Dateien und Ordner | ZIP oder 7z |

Die [Formatübersicht je Aktion](../guides/supported-formats.md) erklärt Metadaten, Tonspuren, Verschlüsselung, Laufzeitvoraussetzungen und Ausnahmen.

## Datenschutz und Speicherung

Die Verarbeitung erfolgt lokal. Zusätzliche Sprachpakete und die Suche nach Updates benötigen eine Verbindung. Inhalte der Zwischenablage und Verlaufseinträge können im Profil erhalten bleiben. Gesicherte Archivpasswörter liegen im Anmeldedatenspeicher des Systems. Sichere Dateien separat. Umbenennen, Verschieben, Ersetzen, der Papierkorb und das Zurückschreiben können Originale verändern.

**Die Erkennung kann vertrauliche Angaben übersehen.** Prüfe jede exportierte Kopie vor der Weitergabe. Geschwärzte PDFs verlieren durchsuchbaren Text und Tags für Barrierefreiheit. Lies die Hinweise zu [Daten](../guides/privacy.md) und [Sicherung und Wiederherstellung](../shared/index.md).

## Verfügbarkeit für den Desktop

| Entwicklungsziel | Interner Vertriebsweg |
| --- | --- |
| [macOS 14+ · Apple Silicon](../macos/index.md) | DMG · Sparkle 2 |
| [Windows 10 ab Build 19041 · x64](../windows/index.md) | Inno Setup · WinSparkle |
| [Ubuntu 24.04 · amd64](../linux/index.md) | DEB · signiertes APT-Repository |

Über das Reglersymbol in der erweiterten Ablage kannst du sie anheften und wieder lösen. Angeheftete und letzte Ablagen öffnest du unter macOS über die Menüleiste, unter Windows und Linux über das Menü der kompakten Ablage. Die hier beschriebene native Menüleiste, die Aktivierung durch Schütteln oder eine Sondertaste und die globalen Tastenkürzel gibt es unter macOS.

Zwischenablage und Ziehen funktionieren je nach Desktop unterschiedlich. Wayland kann die Fensterposition einschränken. Automatisierte Builds belegen keine erfolgreiche Installation. Die [Abhängigkeitsprüfung](../development/dependencies.md) beschreibt die D-Bus-Korrektur für Linux und vier offene Wartungshinweise.

## Download und Installation

Es gibt noch kein öffentliches Installationsprogramm und keinen aktiven Update-Dienst. Die Plattformanleitungen beschreiben interne Builds. Für die Entwicklung kannst du den Quellcode selbst kompilieren. [Sichere vor einem Versionswechsel dein Profil](../development/profile.md).

## Erste Schritte

1. Wähle Sprache und Design. Starte die Kurzanleitung oder fahre mit der Einrichtung fort.
2. Wähle unter macOS **Neue Ablage** und füge zwei Beispielfotos hinzu.
3. Öffne **Alle Aktionen** und wähle unter der Überschrift **Bildaktionen** den Eintrag **Bildgröße ändern**. Aktiviere **Eine Kopie erstellen**, wähle **In neuer Ablage** und klicke auf **Anwenden**.
4. Ziehe die Kopien in einen Ordner. [Zur Anleitung](../guides/getting-started.md).

## Dokumentation

Die ausführlichen Anleitungen sind auf Englisch.

[Alle Anleitungen](../README.md) · [Tastenkürzel](../guides/keyboard-shortcuts.md) · [Häufige Fragen](../guides/faq.md) · [Fehlerbehebung](../guides/troubleshooting.md)

## Aus dem Quellcode bauen

Installiere zunächst die [Voraussetzungen für dein System](../development/build.md). Verwende ein eigenes Testkonto und Beispieldateien.

```sh
git clone --branch develop https://github.com/madebydaniz/readydrop.git
cd readydrop
node scripts/prepare-ocr.mjs
cargo run --locked
```

## Technik

Rust und GPUI bilden die native Oberfläche. ReadyDrop verarbeitet Dokumente mit PDFium und erkennt Text lokal mit Tesseract. Für Videos nutzt es FFmpeg und FFprobe. Siehe [Prüfungen und Architektur](../development/build.md#checks).

## Mitwirken

Im [Leitfaden](../../CONTRIBUTING.md) findest du Hinweise zur Reproduktion, zu Prüfungen und zum Review.

## ReadyDrop unterstützen

Probiere eine Anleitung mit Beispieldateien aus, melde einen reproduzierbaren Fehler oder schlage in den [Issues](https://github.com/madebydaniz/readydrop/issues) eine bessere Übersetzung vor. Entferne vorher private Daten.

## Lizenz und Dank

Für ReadyDrop gilt die [MIT-Lizenz](../../LICENSE). Vielen Dank an die Communitys von GPUI, Tesseract, PDFium, FFmpeg und Rust. Für Bibliotheken, Hilfsprogramme und Sprachmodelle gelten [eigene Lizenzhinweise](../development/build.md#notices).
