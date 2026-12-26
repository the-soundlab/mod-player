# MOD Player 2.7.0

[English below](#english)

Erste öffentliche Fassung des MOD Players: ein barrierefreier Windows-Player für Tracker-Musik (MOD, S3M, XM, IT und
rund 60 weitere Formate), gebaut für die Bedienung mit Tastatur und Bildschirmleser.

**Neu in 2.7.0**

- Titelliste sortieren (Kontextmenü): nach Name, Titel, Datum, Dauer, Größe oder Format, für einen Ordner oder die
  ganze Liste.
- Eigenes barrierefreies Setup auf Deutsch und Englisch, auch für eine portable Installation. Eine vorhandene
  Installation bis 2.6.1 wird übernommen, Einstellungen und Titelliste bleiben erhalten.
- Portabler Betrieb: Einstellungen, Titelliste und Lautheitswerte liegen dann im Programmordner.

**Dateien**

- `ModPlayer-Setup-2.7.0.exe`: Setup, ohne Administratorrechte.
- `ModPlayer-2.7.0-portabel.zip`: entpacken und `ModPlayer.exe` starten.
- `ModPlayer-2.7.0-LGPL-Quelltext.zip`: Quelltext der Bibliothek mpg123 (GNU LGPL). Es ist das unveränderte
  Quellpaket `libopenmpt-0.8.10+release.msvc.zip` von lib.openmpt.org. Zum Benutzen des Programms brauchst du es nicht.
- `SHA256SUMS.txt`: Prüfsummen.

**Gut zu wissen**

- Voraussetzung: Windows 10 oder 11, 64 Bit.
- Die Oberfläche des Players ist auf Deutsch, das Setup auf Deutsch und Englisch.
- Die Programme sind nicht digital signiert. Windows kann deshalb beim ersten Start warnen („Der Computer wurde durch
  Windows geschützt“). Über „Weitere Informationen“ und „Trotzdem ausführen“ geht es weiter.

Lizenz: Apache 2.0. Entwickelt von the-soundlab.

## English

First public release of MOD Player: an accessible Windows player for tracker music (MOD, S3M, XM, IT and about 60 other
formats), built for keyboard and screen reader use.

**New in 2.7.0**

- Sort the track list (context menu) by name, title, date, duration, size or format, for one folder or the whole list.
- Its own accessible setup in German and English, which can also create a portable installation. It takes over an
  existing installation up to 2.6.1 and keeps settings and track list.
- Portable use: settings, track list and loudness values are then stored in the program folder.

**Files**

- `ModPlayer-Setup-2.7.0.exe`: setup, no administrator rights needed.
- `ModPlayer-2.7.0-portabel.zip`: portable version, unpack it and start `ModPlayer.exe`.
- `ModPlayer-2.7.0-LGPL-Quelltext.zip`: source code of the library mpg123 (GNU LGPL). This is the unmodified source
  package `libopenmpt-0.8.10+release.msvc.zip` from lib.openmpt.org. You do not need it to use the program.
- `SHA256SUMS.txt`: checksums.

**Good to know**

- Requirement: Windows 10 or 11, 64-bit.
- The user interface of the player is in German; the setup is in German and English.
- The programs are not digitally signed, so Windows may show a warning on first start ("Windows protected your PC").
  Choose "More info" and then "Run anyway".

Licence: Apache 2.0. Developed by the-soundlab.
