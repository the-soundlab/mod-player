# MOD Player

English: [README.en.md](README.en.md)

Barrierefreier Windows-Player für Tracker-Musik (MOD, S3M, XM, IT, MPTM, MO3 und rund 60 weitere Formate).
Wiedergabe mit **libopenmpt 0.8.10**, derselben Engine wie OpenMPT und die meisten Browser-Player.
Ausgabe über WASAPI in der Abtastrate des Geräts (kein zusätzliches Resampling durch Windows).
Oberfläche auf Deutsch und Englisch: Sie richtet sich nach Windows und lässt sich im Menü Ansicht umstellen.

## Barrierefreiheit
Die Oberfläche besteht seit Version 2.0 aus nativen Windows-Steuerelementen (wxWidgets über wxDragon).
Bildschirmleser wie NVDA, JAWS und die Sprachausgabe erhalten so echte Schaltflächen, Schieberegler,
Eingabefelder und eine Liste mit Spalten.

- Jedes Bedienelement hat eine sichtbare Beschriftung mit Zugriffstaste (Alt+unterstrichener Buchstabe).
- Alle Funktionen stehen im Menü, mit Tastenkürzeln (Übersicht: F1).
- Zustandswechsel ohne Fokuswechsel werden angesagt (Pause, neuer Titel, Lautstärke, Wiederholen …),
  über UIA-Benachrichtigungen an den Bildschirmleser.
- Der Positionsregler meldet die Zeit in Worten („1 Minute 23 Sekunden von 4 Minuten 5 Sekunden“)
  und bleibt beim Abspielen still, solange er den Fokus hat.
- Die Statusleiste nennt Titel und Position (NVDA: NVDA+Ende).
- Farben kommen aus dem System: Hochkontrast und dunkles Design werden übernommen.
- Pattern- und Pegelanzeige sind reine Dekoration, nicht fokussierbar und abschaltbar (Menü Ansicht).

## Tastenkürzel
| Taste | Funktion |
|---|---|
| Strg+P, Leertaste in der Liste | Abspielen/Pause |
| Strg+S | Stopp |
| Strg+F / Strg+B | Nächster / vorheriger Titel |
| Strg+Umschalt+F / Strg+Umschalt+B | 10 Sekunden vor / zurück |
| Strg+G | Gehe zu Position |
| Strg+Umschalt+I | Was läuft gerade? |
| Strg+T / Strg+H | Wiederholung umschalten / Zufall |
| F9 / F8 / F7 | Lauter / leiser / stumm |
| Strg+U, Strg+N / Strg+Umschalt+N | Unterlied wählen, nächstes / voriges |
| Strg+M | Kanäle stummschalten oder einzeln hören |
| Strg+D / Strg+Umschalt+D | Favorit an oder aus / nur Favoriten |
| Strg+Umschalt+P | Als Nächstes spielen (Warteschlange) |
| Strg+L / Strg+E / Strg+I | Titelliste / Suchen / Info |
| Strg+J | Aktuellen Titel in der Liste zeigen |
| Strg+R | Pattern Zeile für Zeile lesen |
| Strg+Umschalt+S | Als Audio speichern (WAV, FLAC, MP3) |
| Eingabe / Entf in der Liste | Abspielen / Titel entfernen (auf einem Ordner: ersten Titel abspielen / alle Titel darin nach Rückfrage entfernen) |
| Pfeil rechts / links, Stern auf dem Ziffernblock | Ordner auf- / zuklappen, alle aufklappen |
| F5 | Titelliste aktualisieren (ausgeblendete Titel wieder zeigen, deren Dateien wieder da sind) |
| Strg+O / Strg+Umschalt+O | Dateien / Ordner hinzufügen |
| Medientasten | funktionieren auch im Hintergrund, ebenso die Tasten von Bluetooth-Kopfhörern |

## Klang
Menü **Klang** und Dialog **Klangeinstellungen** (Strg+K), alle Änderungen sind sofort hörbar:

- **Profil „Wie im Video“** (Standard): Lautstärkeausgleich auf −14 LUFS, Bässe +4 dB, Mitten −1 dB,
  Höhen +1 dB, keine Interpolation; Amiga-MODs mit 50 % Stereobreite, alle anderen Formate mit 100 %.
  Abgeleitet aus einem Messvergleich mit 14 YouTube-Videos der Titel und einem Hörvergleich.
- Für Amiga-MODs gibt es eigene Werte für Stereobreite und Interpolation (Menü Klang → MOD-Dateien),
  weil ihre Kanäle hart links und rechts liegen. Ist der Amiga-Klang an, ersetzt die Paula-Emulation
  die Interpolation.
- **Profil „Original“**: libopenmpt ohne jede Bearbeitung.
- Lautstärkeausgleich nach ITU-R BS.1770 (wie YouTube/Spotify) mit Limiter; gemessen wird im Hintergrund,
  Ergebnisse liegen in `%APPDATA%\ModPlayer\lautheit.json`.
- Equalizer (Bässe 120 Hz, Mitten 2 kHz, Höhen 5 kHz), Stereobreite, Kopfhörer-Crossfeed (Bauer, 700 Hz),
  Hall (Freeverb) mit Raumgröße, Verstärkung, Tempo, Tonhöhe, Interpolation, Amiga-Klang.

Prüfwerkzeug: `ModPlayer.exe --render <modul> <ausgabe.wav> [video|original|aktuell] [sekunden]`
rendert mit Klangkette in eine WAV-Datei (32 Bit, 48 kHz).

## Weitere Funktionen
- Ausgabegerät wählbar (Menü Klang). Fehlt das gewählte Gerät, springt das Standardgerät von Windows ein, bis es
  wieder da ist
- Weitermachen beim Start: Der letzte Titel steht an der letzten Stelle angehalten bereit (abschaltbar)
- Unterlieder: Enthält ein Modul mehrere Stücke, sind sie einzeln wählbar, auf Wunsch laufen alle nacheinander
- Favoriten und Warteschlange „Als Nächstes spielen“; danach geht es in der Liste dort weiter, wo sie war
- Kanäle stumm oder solo, um herauszuhören, wie ein Stück gebaut ist
- Als Audio speichern: einzelne Titel, ganze Ordner, Favoriten oder die ganze Liste als WAV, FLAC oder MP3, mit den
  Klangeinstellungen des Players oder im Originalklang; läuft im Hintergrund
- Pattern lesen: jede Zeile in Worten mit Note, Instrument, Lautstärke und Effekt, für alle Kanäle oder einen
- Mediensteuerung von Windows: Medientasten, Fernbedienungen und Kopfhörertasten steuern den Player auch dann, wenn
  ein anderes Fenster aktiv ist (abschaltbar)
- Neue Versionen: Das Menü Hilfe fragt auf Wunsch GitHub nach der neuesten Version, einmalig oder bei jedem Start
  (anfangs aus). Heruntergeladen wird nichts, es öffnet sich nur auf Nachfrage die Download-Seite.
- Titelliste mit Suche, Drag & Drop von Dateien und Ordnern; Songtitel und Dauer werden im Hintergrund gelesen
- Auch sehr große Sammlungen (über 100.000 Module): Ordner werden im Hintergrund durchsucht, die Statuszeile sagt
  zwischendurch an, wie viele Module gefunden sind, und Escape bricht die Suche ab. Gelesene Songtitel und Dauern
  merkt sich der Player in `titel.txt` neben den Einstellungen; neu gelesen wird nur, was neu ist oder sich
  geändert hat. Beim ersten Mal kann das Lesen von einer Festplatte Stunden dauern, abspielen und suchen geht sofort
- Die Titelliste ist ein Baum (`src/playtree.rs`, dieselbe Datei wie in MIDI Studio): Ordner und ZIP-Archive
  sind Knoten mit der Zahl ihrer Titel („Klassik, 12 Titel“), darunter die Titel mit Songtitel, Dauer, Format
  und Status. Bildschirmleser nennen Ebene, auf- oder zugeklappt und „x von y“. Jeder hinzugefügte Ordner und
  jedes ZIP-Archiv ist ein eigener Knoten ganz oben, auch wenn es nur einer ist; einzeln hinzugefügte Dateien
  stehen direkt oben. Knoten heißen nur wie ihr Ordner, nie wie der ganze Pfad; zwei gleichnamige auf derselben
  Ebene bekommen den Ordner darüber in Klammern („Mods (Musik)“, „Mods (Desktop)“). Ein Unterordner mit nur
  einem weiteren Ordner darin wird mit diesem zusammengefasst und heißt wie der innere. Ansicht, „Volle
  Ordnerpfade im Baum anzeigen“ zeigt stattdessen die ganzen Pfade (wird gespeichert, wirkt sofort). Bei einer
  Liste aus einer älteren Version wird der Ordner erraten, in dem alle Titel liegen. Die Wiedergabe folgt der
  Reihenfolge im Baum; während einer Suche ist alles aufgeklappt, danach wieder wie vorher.
- ZIP-Archive: Strg+O (Dateityp „Tracker-Module und ZIP-Archive“), Ziehen ins Fenster oder ein Ordner mit
  ZIP-Dateien nimmt alle Module im Archiv in die Liste auf, auch aus Unterordnern. Sie spielen direkt aus dem
  Archiv, ohne Entpacken. In der Liste stehen sie unter dem Archiv wie unter einem Ordner, in M3U8 heißen sie
  „Archiv.zip\Ordner\Titel.mod“; „Im Explorer zeigen“ zeigt das Archiv.
- Titel, deren Datei gerade fehlt (USB-Stick nicht eingesteckt, Liste von einem anderen Computer), werden
  ohne Fehlermeldung ausgeblendet und bleiben gespeichert; F5 prüft erneut
- Titelliste importieren und exportieren (Menü Datei, M3U8; liest auch M3U anderer Player). Der Export
  enthält alle Titel, auch die ausgeblendeten; eine ins Fenster gezogene Liste wird ebenso importiert
- Kanalpegel, Live-Pattern-Ansicht wie im Tracker, Songnachricht bzw. Samplenamen im Infofeld
- Klangoptionen: Interpolation, Stereobreite, Amiga-Klang (Paula-Emulation A500/A1200)
- Einzelinstanz: Doppelklick auf weitere Dateien spielt sie im offenen Fenster

## Bauen
Voraussetzungen: Rust (MSVC-Toolchain), Visual Studio mit C++-Workload (liefert auch CMake und Ninja).
wxWidgets wird beim ersten Bauen aus dem Quelltext übersetzt (dauert einige Minuten).

```powershell
.\build.ps1                      # lädt die VS-Entwicklungsumgebung und ruft cargo build --release auf
.\tools\make_dist.ps1            # Programm und Setup bauen, Installer und portables ZIP in dist\
python -E -P tools\third_party_licenses.py   # Lizenzliste nach Änderungen an den Abhängigkeiten
```

Der Installer (`dist\ModPlayer-Setup-x.y.z.exe`, Quelltext in `setup\`, aufgebaut wie das Setup von
MIDI Studio) ist ein barrierefreier Assistent auf Deutsch oder Englisch: normal installieren (ohne
Adminrechte nach `%LOCALAPPDATA%\Programs\MOD Player`, mit Startmenü, Desktop-Verknüpfung, auf Wunsch als
Standard-Player für Tracker-Module und Eintrag unter Apps) oder portabel in einen Ordner. Eine Installation
durch das frühere Inno-Setup (bis 2.6.1) wird übernommen: gleicher Ordner, gleiche Optionen, der alte
Apps-Eintrag verschwindet. Einstellungen, Titelliste und Lautheitswerte (`%APPDATA%\ModPlayer`) bleiben
erhalten. Still: `ModPlayer-Setup-x.y.z.exe --silent [--mode install|portable] [--dir D] [--lang de|en]
[--desktop 0|1] [--start-menu 0|1] [--assoc 0|1]`, Deinstallation `Uninstall.exe --silent [--remove-settings]`.

Portabel ist der MOD Player, wenn neben `ModPlayer.exe` eine Datei `portable.txt` liegt: Dann speichert er
Einstellungen, Titelliste und Lautheitswerte in seinem eigenen Ordner.

Die drei DLLs der Visual-C++-Runtime, die neben dem Programm ausgeliefert werden, liegen nicht im Repository:
`make_dist.ps1` holt sie mit `tools\get_vcruntime.ps1` aus der Visual-Studio-Installation nach `vendor\vcruntime`.

Selbsttest ohne Oberfläche:
`ModPlayer.exe --selftest <moduldatei> <bericht.txt>`

## Aufbau
- `src/ui.rs`: Oberfläche (wxDragon), Menüs, Tastatur, Ansagen
- `src/player.rs`: Titelliste und Wiedergabelogik, unabhängig von der Oberfläche
- `src/dsp.rs`: Klangkette (Equalizer, Crossfeed, Hall, Verstärkung, Limiter)
- `src/loudness.rs`: Lautheitsmessung (LUFS) im Hintergrund
- `src/export.rs`: Rendern und Speichern als WAV, FLAC und MP3
- `src/patterntext.rs`: Pattern in Worten
- `src/media.rs`: Mediensteuerung von Windows (Medien- und Kopfhörertasten)
- `src/ui/`: Dialoge für Export, Pattern, Kanäle, Unterlieder und Ausgabegerät
- `src/i18n.rs`, `src/i18n/t_ui.rs`: Übersetzung der Oberfläche
- `src/a11y.rs`: Ansagen über UIA-Benachrichtigungen
- `src/openmpt.rs`: Anbindung an die C-API von libopenmpt
- `src/audio.rs`: Ausgabe-Thread (cpal/WASAPI), erkennt Gerätewechsel
- `src/ipc.rs`: Einzelinstanz über lokale Loopback-Verbindung
- `vendor/`: libopenmpt-DLLs und Import-Library, Lizenztexte, Quelltext von LAME und Hinweise zu dem von mpg123
- `setup/`: Installer und Deinstallation (wxDragon, wie das Setup von MIDI Studio)
- `tools/make_dist.ps1`: baut Installer und portables ZIP; `tools/third_party_licenses.py`: Lizenzliste
- `tools/make_icon.py`: erzeugt das Icon

## Lizenz
Copyright 2026 the-soundlab. Der MOD Player steht unter der [Apache-Lizenz 2.0](LICENSE). Wer ihn weitergibt, auch
verändert, muss den Inhalt der Datei [NOTICE](NOTICE) mitliefern und damit the-soundlab als Urheber nennen.

Die Lizenzen der verwendeten Bibliotheken (darunter libopenmpt) stehen in
[installer/THIRD-PARTY-LICENSES.txt](installer/THIRD-PARTY-LICENSES.txt). Das Speichern als MP3 verwendet LAME
(GNU LGPL), der Quelltext dazu liegt in [vendor/lgpl-source](vendor/lgpl-source). `openmpt-mpg123.dll` steht unter der LGPL;
bei einer Veröffentlichung gehört das zugehörige Quellpaket mit zu den Dateien zum Herunterladen, siehe
[vendor/lgpl-source](vendor/lgpl-source).
