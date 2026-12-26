mpg123-Quelltext zum MOD Player
===============================

openmpt-mpg123.dll (MP3-Samples in Modulen) ist die Bibliothek mpg123 1.33.7 unter der GNU
Lesser General Public License, Version 2.1, mit kleinen Anpassungen des OpenMPT-Projekts. Die
DLL stammt unverändert aus dem offiziellen Windows-Paket von libopenmpt 0.8.10. Das passende
Quellpaket derselben Version:

  libopenmpt-0.8.10+release.msvc.zip
  https://lib.openmpt.org/files/libopenmpt/src/libopenmpt-0.8.10+release.msvc.zip
  SHA-256: ffa62a4ac10e59d6abb59470306f54d6576ea10ac480c5b9d0e793b4d4616eb7

Darin: der Quelltext in include/mpg123 (Lizenz in COPYING, Anpassungen in OpenMPT.txt), die
Visual-Studio-Projekte in build/vs…/ext/mpg123.vcxproj.
  Projektseiten: https://lib.openmpt.org und https://www.mpg123.de

Bei jeder Veröffentlichung des MOD Players gehört dieses Archiv mit zu den Dateien zum
Herunterladen. Liegt es in diesem Ordner, kopiert tools\make_dist.ps1 es nach dist\; es steht
wegen seiner Größe nicht im Repository.

Die DLL austauschen: openmpt-mpg123.dll im Programmordner durch eine eigene Fassung mit
denselben Funktionen ersetzen. Der MOD Player prüft die Datei nicht.


mpg123 source code for MOD Player
=================================

openmpt-mpg123.dll (MP3 samples in modules) is the library mpg123 1.33.7 under the GNU Lesser
General Public License, version 2.1, with small adaptations by the OpenMPT project. The DLL is
taken unmodified from the official Windows package of libopenmpt 0.8.10. The matching source
package of the same version:

  libopenmpt-0.8.10+release.msvc.zip
  https://lib.openmpt.org/files/libopenmpt/src/libopenmpt-0.8.10+release.msvc.zip
  SHA-256: ffa62a4ac10e59d6abb59470306f54d6576ea10ac480c5b9d0e793b4d4616eb7

Inside: the source code in include/mpg123 (licence in COPYING, adaptations in OpenMPT.txt), the
Visual Studio projects in build/vs…/ext/mpg123.vcxproj.
  Project pages: https://lib.openmpt.org and https://www.mpg123.de

This archive belongs among the downloads of every MOD Player release. If it is in this folder,
tools\make_dist.ps1 copies it to dist\; because of its size it is not in the repository.

To replace the DLL: put your own version of openmpt-mpg123.dll with the same functions into the
program folder. MOD Player does not check the file.