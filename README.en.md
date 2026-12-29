# MOD Player

[Deutsche Fassung](README.md)

Accessible Windows player for tracker music (MOD, S3M, XM, IT, MPTM, MO3 and about 60 other formats).
Developed by the-soundlab. Playback uses **libopenmpt 0.8.10**, the same engine as OpenMPT. Audio goes out through
WASAPI at the sample rate of the device, so Windows does not resample it again.

The user interface is available in German and English. It follows the Windows display language; the View menu has a
switch for it.

## Accessibility

- Native Windows controls (wxWidgets through wxDragon): real buttons, sliders, edit fields and a real tree view for
  screen readers such as NVDA and JAWS.
- Every control has a visible label with an access key. All functions are in the menu, with shortcuts (F1 lists them).
- Changes of state (pause, new track, volume, repeat …) are reported to the screen reader through UI Automation
  notifications.
- The position slider reports the time in words and stays silent during playback while it has the focus.
- The status bar shows title and position (NVDA: NVDA+End).
- Colours come from the system, including high contrast and dark mode.
- The pattern view and the level meters are decoration only: they cannot take the focus and can be switched off.

## Keyboard shortcuts

| Key | Function |
|---|---|
| Ctrl+P, Space in the list | Play/pause |
| Ctrl+S | Stop |
| Ctrl+F / Ctrl+B | Next / previous track |
| Ctrl+Shift+F / Ctrl+Shift+B | 10 seconds forward / back |
| Ctrl+G | Go to position |
| Ctrl+Shift+I | What is playing? |
| Ctrl+T / Ctrl+H | Change repeat mode / shuffle |
| F9 / F8 / F7 | Louder / quieter / mute |
| Ctrl+U, Ctrl+N / Ctrl+Shift+N | Choose a subsong, next / previous |
| Ctrl+M | Mute channels or hear them alone |
| Ctrl+D / Ctrl+Shift+D | Favourite on or off / favourites only |
| Ctrl+Shift+P | Play next (queue) |
| Ctrl+L / Ctrl+E / Ctrl+I | Track list / search / info |
| Ctrl+J | Show the current track in the list |
| Ctrl+R | Read the pattern row by row |
| Ctrl+Shift+S | Save as audio (WAV, FLAC, MP3) |
| Enter / Del in the list | Play / remove (on a folder: play its first track / remove all its tracks after a question) |
| Right / left arrow, numpad asterisk | Expand / collapse a folder, expand all |
| F5 | Refresh the track list |
| Ctrl+O / Ctrl+Shift+O | Add files / a folder |
| Media keys | also work in the background, and so do the buttons of Bluetooth headphones |

## Features

- **Track list** as a tree with folders and ZIP archives, search and sorting. Modules play straight from ZIP archives.
  Files and folders can be dropped onto the window. Tracks whose file is currently missing are hidden, not deleted.
  Import and export as M3U8.
- **Very large collections** (more than 100,000 modules): folders are searched in the background, the status bar
  announces how many modules were found so far, and Escape cancels the search. Titles and durations are remembered in
  `titel.txt` next to the settings, so only new or changed files are read again. The first time, reading from a hard
  disk can take hours; playing and searching work right away.
- **Sound** (Ctrl+K), every change is audible at once: loudness normalization to −14 LUFS (ITU-R BS.1770) with a
  limiter, equalizer, stereo width, headphone crossfeed, reverb, gain, tempo, pitch, interpolation and Amiga sound
  (Paula emulation of the A500 and A1200). Amiga MODs have their own values for stereo width and interpolation. The
  profile "Original" plays libopenmpt without any processing.
- **Output device** can be chosen (Sound menu). If it is missing, the Windows default device steps in until it is back.
- **Resume**: at the start the last track is ready at the last position, paused (can be switched off).
- **Subsongs**: if a module contains several pieces, each can be chosen, or all are played in turn.
- **Favourites** and a queue ("Play Next"); after the queue the list continues where it was.
- **Channels** can be muted or heard alone, to find out how a piece is built.
- **Save as audio**: single tracks, whole folders, the favourites or the whole list as WAV, FLAC or MP3, with the sound
  settings of the player or in the original sound; runs in the background.
- **Read pattern**: every row in words with note, instrument, volume and effect, for all channels or one.
- **Windows media controls**: media keys, remote controls and headphone buttons control the player even while another
  window is active (can be switched off).
- New versions: on request, the Help menu asks GitHub for the latest version, once or at every start (off by
  default). Nothing is downloaded; the download page only opens if you agree.
- Channel levels, live pattern view, song message or sample names.
- Single instance: opening another file plays it in the window that is already open.

## Installation

Requirement: Windows 10 or 11, 64-bit.

- **Setup** (`ModPlayer-Setup-x.y.z.exe`): installs without administrator rights into
  `%LOCALAPPDATA%\Programs\MOD Player`, optionally with a desktop shortcut and as the default player for tracker
  modules. Remove it via the Windows settings, Apps. The setup also offers a portable installation. It takes over an
  installation made by the earlier setup (up to 2.6.1) and keeps settings and track list.
- **Portable ZIP** (`ModPlayer-x.y.z-portabel.zip`): unpack it and start `ModPlayer.exe`. All settings stay in that
  folder.

## Building it yourself

Requirements: Rust (MSVC toolchain) and Visual Studio with the workload "Desktop development with C++" (it includes
CMake and Ninja). wxWidgets is compiled from source during the first build, which takes a few minutes.

```powershell
.\build.ps1                  # loads the developer environment and runs cargo build --release
.\tools\make_dist.ps1        # build the program and the setup, package everything into dist\
```

The build output goes to the folder `..\shared-target` next to the project (see `.cargo\config.toml`), the setup to
`..\shared-target-static`. The three DLLs of the Visual C++ runtime are not in the repository; `make_dist.ps1` copies
them from your Visual Studio installation. Comments in the source code are in German.

## Licence

Copyright 2026 the-soundlab. MOD Player is licensed under the [Apache License 2.0](LICENSE). Anyone who redistributes
it, modified or not, must include the contents of the [NOTICE](NOTICE) file and thereby credit the-soundlab as the
original author.

The licences of the libraries used (including libopenmpt) are in
[installer/THIRD-PARTY-LICENSES.txt](installer/THIRD-PARTY-LICENSES.txt). Saving as MP3 uses LAME (GNU LGPL); its
source code is in [vendor/lgpl-source](vendor/lgpl-source). `openmpt-mpg123.dll` is licensed under the
GNU LGPL; the matching source package belongs among the downloads of every release, see
[vendor/lgpl-source](vendor/lgpl-source).
