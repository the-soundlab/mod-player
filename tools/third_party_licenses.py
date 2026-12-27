"""Schreibt installer/THIRD-PARTY-LICENSES.txt: die Lizenztexte aller Rust-Bibliotheken, die in
ModPlayer.exe und das Setup kompiliert werden (aus den Quellen der Crates, cargo metadata
offline), dazu die mitgebauten C-Bibliotheken (wxWidgets samt libpng und zlib, LAME) und die
mitgelieferten DLLs von libopenmpt (Lizenztexte aus vendor/libopenmpt/licenses).
Nach Änderungen an den Abhängigkeiten neu ausführen (aus dem Projektordner):

    python -E -P tools\\third_party_licenses.py

Crates unter "MIT OR Apache-2.0" (o. ä.) werden mit ihrem MIT-Text aufgeführt; gleiche Texte
stehen einmal, mit allen Crates, für die sie gelten. (Wie das Skript in MIDI Studio.)"""
import hashlib, json, os, pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "installer" / "THIRD-PARTY-LICENSES.txt"
VENDOR = ROOT / "vendor" / "wxwidgets-licenses"
OPENMPT = ROOT / "vendor" / "libopenmpt" / "licenses"
ROOTS = ["modplayer", "modplayer-setup"]
NAMES = re.compile(r"^(licen[cs]e|copying|notice|unlicense|copyright)", re.I)

HEADER = """Lizenzen fremder Bestandteile – MOD Player
Third-party licenses – MOD Player
==========================================

Der MOD Player selbst steht unter der Apache-Lizenz 2.0 (Dateien LICENSE und NOTICE).
ModPlayer.exe, die mitgelieferten DLLs und das Setup enthalten die folgenden fremden
Bibliotheken. Ihre Lizenztexte folgen weiter unten, jeweils mit den Bibliotheken, für
die sie gelten. Bibliotheken, die eine Wahl zwischen Lizenzen lassen (etwa „MIT OR
Apache-2.0“), werden unter der MIT-Lizenz verwendet.

- libopenmpt 0.8.10 (Wiedergabe-Engine, libopenmpt.dll, unverändert aus dem offiziellen
  Windows-Paket von https://lib.openmpt.org): BSD-3-Clause, Teile unter der Boost
  Software License 1.0. Dazu die Codec-DLLs desselben Pakets:
  - openmpt-mpg123.dll (MP3 in Modulen): mpg123 1.33.7 mit kleinen Anpassungen des
    OpenMPT-Projekts, GNU LGPL 2.1. Die DLL ist wie im Paket und eine eigene Datei; sie lässt sich durch eine eigene Fassung ersetzen, auch
    Rückentwicklung zur Fehlersuche ist dafür erlaubt. Passendes Quellpaket:
    https://lib.openmpt.org/files/libopenmpt/src/libopenmpt-0.8.10+release.msvc.zip
    Es wird bei jeder Veröffentlichung neben dem Programm mit angeboten.
    Projektseite: https://www.mpg123.de
  - openmpt-ogg.dll, openmpt-vorbis.dll (Ogg Vorbis): Xiph.Org, BSD-Lizenz.
  - openmpt-zlib.dll: zlib-Lizenz.
  Die Texte für FLAC, PortAudio und pugixml liegen dem libopenmpt-Paket bei und stehen
  der Vollständigkeit halber ebenfalls hier.
- wxWidgets 3.3 (Oberfläche, statisch eingebunden, mit libpng und zlib):
  wxWindows Library Licence 3.1; sie erlaubt ausdrücklich die Weitergabe in Binärform.
- LAME @LAME@ (Speichern als MP3, statisch eingebunden): GNU Library General Public License
  (LGPL), Version 2 oder später. LAME wird so verwendet, wie es im Crate mp3lame-sys @CRATE@
  liegt. Der vollständige Quelltext dieser Fassung wird mit angeboten: im Quelltext des
  MOD Players im Ordner vendor/lgpl-source und bei jeder Veröffentlichung neben dem
  Programm als ModPlayer-<Version>-LAME-Quelltext.zip (Herkunft:
  https://crates.io/crates/mp3lame-sys/@CRATE@, Projekt: https://lame.sourceforge.io).
  Die README.txt darin beschreibt, wie man den MOD Player mit einer veränderten LAME baut.
  Dafür sind Änderungen am Programm und die Rückentwicklung zur Fehlersuche erlaubt.
- Microsoft Visual C++ Runtime (msvcp140.dll, vcruntime140.dll, vcruntime140_1.dll):
  weitergegeben gemäß den Lizenzbedingungen von Visual Studio (verteilbarer Code).
- Der Quelltext jeder Rust-Bibliothek steht auf https://crates.io/crates/<Name>.

MOD Player itself is licensed under the Apache License 2.0 (files LICENSE and NOTICE).
ModPlayer.exe, the included DLLs and the setup contain the third-party libraries listed
below, each licence text with the libraries it applies to. Libraries offered under a
choice of licences (e.g. "MIT OR Apache-2.0") are used under the MIT licence.

- libopenmpt 0.8.10 (playback engine, libopenmpt.dll, unmodified from the official
  Windows package at https://lib.openmpt.org): BSD-3-Clause, parts under the Boost
  Software License 1.0. Plus the codec DLLs of the same package:
  - openmpt-mpg123.dll (MP3 in modules): mpg123 1.33.7 with small adaptations by the
    OpenMPT project, GNU LGPL 2.1. The DLL is as in the package and a separate file; it can be replaced with a version of your own, and reverse
    engineering for debugging such changes is permitted. Matching source package:
    https://lib.openmpt.org/files/libopenmpt/src/libopenmpt-0.8.10+release.msvc.zip
    It is offered next to the program with every release.
    Project page: https://www.mpg123.de
  - openmpt-ogg.dll, openmpt-vorbis.dll (Ogg Vorbis): Xiph.Org, BSD licence.
  - openmpt-zlib.dll: zlib licence.
  The texts for FLAC, PortAudio and pugixml come with the libopenmpt package and are
  included here for completeness.
- wxWidgets 3.3 (user interface, linked statically, with libpng and zlib): wxWindows
  Library Licence 3.1, which explicitly allows distribution in binary form.
- LAME @LAME@ (saving as MP3, linked statically): GNU Library General Public License (LGPL),
  version 2 or later. LAME is used as contained in the crate mp3lame-sys @CRATE@. The
  complete source code of this version is offered along with the program: in the source
  code of MOD Player in the folder vendor/lgpl-source, and with every release next to
  the program as ModPlayer-<version>-LAME-Quelltext.zip (origin:
  https://crates.io/crates/mp3lame-sys/@CRATE@, project: https://lame.sourceforge.io).
  Its README.txt describes how to build MOD Player with a modified LAME. For that
  purpose, modifying the program and reverse engineering for debugging are permitted.
- Microsoft Visual C++ Runtime (msvcp140.dll, vcruntime140.dll, vcruntime140_1.dll):
  redistributed under the Visual Studio licence terms (distributable code).
- The source code of every Rust library is available from https://crates.io/crates/<name>.
"""


def cargo():
    c = pathlib.Path(os.environ.get("USERPROFILE", "")) / ".cargo" / "bin" / "cargo.exe"
    return str(c) if c.is_file() else "cargo"


def metadata():
    out = subprocess.run([cargo(), "metadata", "--format-version", "1", "--offline", "--filter-platform", "x86_64-pc-windows-msvc"],
                         cwd=ROOT, capture_output=True, check=True)
    return json.loads(out.stdout)


def shipped(meta):
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    pkgs = {p["id"]: p for p in meta["packages"]}
    members = set(meta["workspace_members"])
    seen, stack = set(), [p["id"] for p in meta["packages"] if p["name"] in ROOTS and p["id"] in members]
    while stack:
        i = stack.pop()
        if i in seen:
            continue
        seen.add(i)
        for d in nodes[i]["deps"]:
            if any(k["kind"] is None for k in d["dep_kinds"]):
                stack.append(d["pkg"])
    return sorted((pkgs[i] for i in seen if i not in members), key=lambda p: (p["name"], p["version"]))


def files_of(pkg):
    root = pathlib.Path(pkg["manifest_path"]).parent
    found = [f for f in sorted(root.iterdir()) if f.is_file() and NAMES.match(f.name)]
    if pkg.get("license_file"):
        f = root / pkg["license_file"]
        if f.is_file() and f not in found:
            found.append(f)
    if not found:
        # C-Quellen in einem Unterordner
        for sub in sorted(d for d in root.iterdir() if d.is_dir()):
            found.extend(f for f in sorted(sub.iterdir()) if f.is_file() and NAMES.match(f.name))
    return found


def read(f):
    return f.read_bytes().decode("utf-8", errors="replace").replace("\r\n", "\n").strip("\ufeff\n ")


def choose(pkg, files):
    """Die Texte eines Crates: allein MIT, wo das Crate es anbietet."""
    lic = pkg.get("license") or ""
    texts = [(f, read(f)) for f in files]
    notices = [(f, t) for f, t in texts if f.name.lower().startswith("notice")]
    if re.search(r"\bMIT\b", lic) and (" OR " in lic or "/" in lic):
        mit = [(f, t) for f, t in texts if "Permission is hereby granted" in t]
        if mit:
            return mit[:1] + notices
    return texts


def norm(t):
    return re.sub(r"\s+", " ", t).strip().lower()


def lame_source(pkgs):
    """Ordner des Crates, (LAME, Crate): die Fassung, die wirklich eingebaut wird."""
    p = next(p for p in pkgs if p["name"] == "mp3lame-sys")
    root = pathlib.Path(p["manifest_path"]).parent
    header = next(root.glob("lame*/libmp3lame/version.h"))
    part = lambda n: re.search(rf"LAME_{n}_VERSION\s+(\d+)", read(header)).group(1)
    if not (ROOT / "vendor" / "lgpl-source" / f"mp3lame-sys-{p['version']}.crate").is_file():
        sys.exit(f"vendor/lgpl-source: Quelltext von mp3lame-sys {p['version']} fehlt (siehe README.txt dort)")
    return root, f"{part('MAJOR')}.{part('MINOR')}", p["version"]


def extra_c_libraries(lame_root):
    out = []
    o = lambda name: OPENMPT / name
    sections = [
        ("libopenmpt (libopenmpt.dll): BSD-3-Clause", [o("License.mpt.BSD-3-Clause.txt")]),
        ("libopenmpt (libopenmpt.dll), Teile / parts: Boost Software License 1.0", [o("License.mpt.BSL-1.0.txt")]),
        ("mpg123 (openmpt-mpg123.dll): GNU LGPL 2.1", [o("License.mpg123.txt"), o("License.mpg123.Authors.txt")]),
        ("libogg (openmpt-ogg.dll)", [o("License.ogg.txt")]),
        ("libvorbis (openmpt-vorbis.dll)", [o("License.Vorbis.txt")]),
        ("zlib (openmpt-zlib.dll, und in wxWidgets / and in wxWidgets)", [VENDOR / "zlib-LICENSE.txt", o("License.zlib.txt")]),
        ("FLAC (aus dem libopenmpt-Paket / from the libopenmpt package)", [o("License.FLAC.txt")]),
        ("PortAudio (aus dem libopenmpt-Paket / from the libopenmpt package)", [o("License.PortAudio.txt"), o("License.portaudiocpp.txt")]),
        ("pugixml (aus dem libopenmpt-Paket / from the libopenmpt package)", [o("License.PugiXML.txt")]),
        ("wxWidgets (gebaut von wxdragon-sys / built by wxdragon-sys)",
         [VENDOR / "wxWidgets-Licence.txt", VENDOR / "wxWidgets-LGPL.txt"]),
        ("libpng (in wxWidgets)", [VENDOR / "libpng-LICENSE.txt"]),
        ("LAME (gebaut von mp3lame-sys / built by mp3lame-sys)", sorted(lame_root.glob("lame*/COPYING"))[:1]),
    ]
    for title, files in sections:
        found = [f for f in files if f.is_file()]
        if len(found) < len(files):
            print(f"Warnung: Lizenztext fehlt für {title}: {[str(f) for f in files if not f.is_file()]}", file=sys.stderr)
        if not found:
            continue
        out.append("-" * 76)
        out.append(title)
        out.append("-" * 76)
        texts = []
        for f in found:
            t = read(f)
            if norm(t) not in (norm(x) for x in texts):
                texts.append(t)
        for t in texts:
            out.append(t)
            out.append("")
    return out


def main():
    meta = metadata()
    pkgs = shipped(meta)
    groups = {}
    missing = []
    for p in pkgs:
        chosen = choose(p, files_of(p))
        label = f'{p["name"]} {p["version"]} ({p.get("license") or "?"})'
        if not chosen:
            missing.append(label)
            continue
        text = "\n\n".join(t for _, t in chosen)
        key = hashlib.sha256(norm(text).encode()).hexdigest()
        groups.setdefault(key, [text, []])[1].append(label)
    lame_root, lame, crate = lame_source(pkgs)
    lines = HEADER.replace("@LAME@", lame).replace("@CRATE@", crate).split("\n")
    lines.extend(extra_c_libraries(lame_root))
    for text, users in sorted(groups.values(), key=lambda g: g[1][0].lower()):
        lines.append("-" * 76)
        lines.append("Verwendet von / used by: " + ", ".join(users))
        lines.append("-" * 76)
        lines.append(text)
        lines.append("")
    if missing:
        lines.append("-" * 76)
        lines.append("Bibliotheken ohne Lizenzdatei im Paket (Lizenz laut Paketangabe; wo Apache-2.0")
        lines.append("angeboten wird, gilt sie – ihr Text ist die Datei LICENSE dieses Programms).")
        lines.append("Libraries whose package contains no licence file (licence as declared in the")
        lines.append("package; where Apache-2.0 is offered it applies – its text is this program's LICENSE):")
        lines.append("-" * 76)
        lines.extend(missing)
        lines.append("")
    OUT.write_bytes(b"\xef\xbb\xbf" + "\n".join(lines).replace("\n", "\r\n").encode("utf-8"))
    print(f"{OUT}: {len(pkgs)} crates, {len(groups)} texts, missing {len(missing)}: {missing}")


main()
