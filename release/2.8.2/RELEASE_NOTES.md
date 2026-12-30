# MOD Player 2.8.2

[English below](#english)

Der MOD Player ist ein barrierefreier Windows-Player für Tracker-Musik (MOD, S3M, XM, IT und rund 60 weitere Formate),
gebaut für die Bedienung mit Tastatur und Bildschirmleser.

**Neu in 2.8.2**

- Ansagen beim Durchsuchen großer Ordner kommen jetzt zuverlässig beim Bildschirmleser an: Beginn, Zwischenstand und am
  Ende die Zahl der neuen Titel.
- Ist gerade ein anderes Fenster vorn, wird die letzte Ansage nachgeholt, sobald du zurückkommst.
- Die Statusansage nennt während einer Suche auch den Zwischenstand.

**Schon seit 2.8.1 dabei**

- Sehr große Sammlungen (über 100.000 Module) lassen sich zügig laden: Ordner werden im Hintergrund durchsucht, das
  Fenster bleibt dabei bedienbar.
- Während einer langen Suche wird angesagt, wie viele Module gefunden sind. Escape bricht die Suche ab.
- Songtitel und Dauer merkt sich der Player. Nach einem Neustart liest er nur, was neu ist oder sich geändert hat.

**Schon seit 2.8.0 dabei**

- Oberfläche auf Deutsch und Englisch. Sie richtet sich nach Windows und lässt sich im Menü Ansicht umstellen.
- Als Audio speichern (Strg+Umschalt+S): Titel, Ordner, Favoriten oder die ganze Liste als WAV, FLAC oder MP3.
- Medientasten, Fernbedienungen und Kopfhörertasten wirken auch im Hintergrund (abschaltbar).
- Favoriten und die Warteschlange „Als Nächstes spielen“.
- Kanäle stumm oder solo, Unterlieder wählen oder nacheinander spielen.
- Pattern Zeile für Zeile in Worten lesen (Strg+R).
- Ausgabegerät wählbar; beim Start steht der letzte Titel an der letzten Stelle bereit.
- Auf Wunsch sucht das Menü Hilfe auf GitHub nach einer neuen Version.

**Dateien**

- `ModPlayer-Setup-2.8.2.exe`: Setup, ohne Administratorrechte.
- `ModPlayer-2.8.2-portabel.zip`: entpacken und `ModPlayer.exe` starten.
- `ModPlayer-2.8.2-LGPL-Quelltext.zip`: Quelltext der Bibliothek mpg123 (GNU LGPL). Es ist das unveränderte
  Quellpaket `libopenmpt-0.8.10+release.msvc.zip` von lib.openmpt.org. Zum Benutzen des Programms brauchst du es nicht.
- `ModPlayer-2.8.2-LAME-Quelltext.zip`: Quelltext der Bibliothek LAME (GNU LGPL, für das Speichern als MP3). Auch den
  brauchst du zum Benutzen nicht.
- `SHA256SUMS.txt`: Prüfsummen.

**Gut zu wissen**

- Voraussetzung: Windows 10 oder 11, 64 Bit.
- Die Programme sind nicht digital signiert. Windows kann deshalb beim ersten Start warnen („Der Computer wurde durch
  Windows geschützt“). Über „Weitere Informationen“ und „Trotzdem ausführen“ geht es weiter.

Lizenz: Apache 2.0. Entwickelt von the-soundlab.

## English

MOD Player is an accessible Windows player for tracker music (MOD, S3M, XM, IT and about 60 other formats), built for
keyboard and screen reader use.

**New in 2.8.2**

- Announcements while searching large folders now reliably reach the screen reader: start, progress and, at the end, the
  number of new tracks.
- If another window is in front, the last announcement is spoken as soon as you return.
- The status announcement also tells the progress of a running search.

**Already new in 2.8.1**

- Very large collections (more than 100,000 modules) load quickly: folders are searched in the background and the window
  stays responsive.
- During a long search, the number of modules found so far is announced. Escape cancels the search.
- The player remembers titles and durations. After a restart it only reads files that are new or have changed.

**Already new in 2.8.0**

- User interface in German and English. It follows Windows and can be changed in the View menu.
- Save as audio (Ctrl+Shift+S): tracks, folders, favourites or the whole list as WAV, FLAC or MP3.
- Media keys, remote controls and headphone buttons also work in the background (can be switched off).
- Favourites and a "play next" queue.
- Mute channels or play them solo, choose subsongs or play them one after another.
- Read patterns line by line in words (Ctrl+R).
- Choose the output device; at startup the last track is ready at its last position.
- On request, the Help menu checks GitHub for a new version.

**Files**

- `ModPlayer-Setup-2.8.2.exe`: setup, no administrator rights needed.
- `ModPlayer-2.8.2-portabel.zip`: portable version, unpack it and start `ModPlayer.exe`.
- `ModPlayer-2.8.2-LGPL-Quelltext.zip`: source code of the library mpg123 (GNU LGPL). This is the unmodified source
  package `libopenmpt-0.8.10+release.msvc.zip` from lib.openmpt.org. You do not need it to use the program.
- `ModPlayer-2.8.2-LAME-Quelltext.zip`: source code of the library LAME (GNU LGPL, used for saving as MP3). You do not need
  it to use the program either.
- `SHA256SUMS.txt`: checksums.

**Good to know**

- Requirement: Windows 10 or 11, 64-bit.
- The programs are not digitally signed, so Windows may show a warning on first start ("Windows protected your PC").
  Choose "More info" and then "Run anyway".

Licence: Apache 2.0. Developed by the-soundlab.
