//! Wiedergabelisten als M3U speichern und lesen, fehlende Dateien erkennen.
//! Dieselbe Datei liegt in MIDI Studio und im MOD Player; Änderungen in beide übernehmen.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io;
use std::path::{Component, Path, PathBuf};

pub struct Item {
    pub path: PathBuf,
    pub title: String,
    pub secs: Option<f64>,
}

/// Ist das eine Wiedergabeliste (.m3u8, .m3u)?
pub fn is_playlist(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("m3u8") || e.eq_ignore_ascii_case("m3u"))
}

/// Prüft, ob Dateien fehlen. Merkt sich nicht erreichbare Laufwerke und Freigaben, damit nicht
/// jede Datei darauf einzeln auf eine Zeitüberschreitung wartet.
#[derive(Default)]
pub struct Checker {
    roots: HashMap<PathBuf, bool>,
}

impl Checker {
    pub fn missing(&mut self, p: &Path) -> bool {
        // Kein Zugriffsrecht heißt nicht, dass es die Datei nicht gibt
        let gone = |e: io::Error| e.kind() != io::ErrorKind::PermissionDenied;
        let root: PathBuf = p.components().take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir)).collect();
        if !root.as_os_str().is_empty()
            && *self.roots.entry(root).or_insert_with_key(|r| std::fs::metadata(r).is_err_and(gone))
        {
            return true;
        }
        match std::fs::metadata(p) {
            Ok(m) => !m.is_file(),
            // Titel in einem ZIP-Archiv („Archiv.zip\Titel.mod“): da, wenn das Archiv da ist
            Err(e) => match in_zip(p) {
                Some(zip) => std::fs::metadata(zip).map_or_else(gone, |m| !m.is_file()),
                None => gone(e),
            },
        }
    }
}

/// Das ZIP-Archiv, in dem ein Pfad liegt (nur nach dem Namen, ohne Plattenzugriff)
pub fn in_zip(p: &Path) -> Option<&Path> {
    p.ancestors().skip(1).find(|a| a.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")))
}

/// Schreibt alle Einträge, auch solche, deren Datei es hier gerade nicht gibt.
pub fn write(file: &Path, items: &[Item]) -> io::Result<()> {
    // .m3u8 ist immer UTF-8; bei .m3u sagt es die Kennung am Anfang
    let bom = !file.extension().is_some_and(|e| e.eq_ignore_ascii_case("m3u8"));
    let mut s = String::from(if bom { "\u{feff}#EXTM3U\r\n" } else { "#EXTM3U\r\n" });
    for i in items {
        let secs = i.secs.map_or(-1, |d| d.round() as i64);
        let title = i.title.replace(['\r', '\n'], " ");
        let _ = write!(s, "#EXTINF:{secs},{}\r\n{}\r\n", title.trim(), i.path.display());
    }
    // Erst vollständig schreiben, dann austauschen: eine vorhandene Liste geht nie halb verloren
    let mut tmp = file.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, s)?;
    std::fs::rename(&tmp, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Alle Dateipfade einer Wiedergabeliste, ohne Doppelte und ungeprüft; ändert die Liste nie.
pub fn read(file: &Path) -> io::Result<Vec<PathBuf>> {
    let file = std::path::absolute(file)?;
    Ok(parse(&std::fs::read(&file)?, file.parent().unwrap_or(Path::new(""))))
}

fn parse(bytes: &[u8], base: &Path) -> Vec<PathBuf> {
    let text = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| windows_1252(b)).collect(),
    };
    let mut known = HashSet::new();
    let lines = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines
        .filter_map(|l| {
            let local = match l.get(..8) {
                Some(p) if p.eq_ignore_ascii_case("file:///") => percent_decode(&l[8..]),
                _ if l.contains("://") => return None,
                _ => l.to_string(),
            };
            // `join` nimmt vollständige Pfade, wie sie sind; `absolute` löst „..“ auf
            let p = base.join(local);
            Some(std::path::absolute(&p).unwrap_or(p))
        })
        .filter(|p| known.insert(p.clone()))
        .collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“',
        '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    if (0x80..0xA0).contains(&b) {
        HIGH[b as usize - 0x80]
    } else {
        b as char
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn exported_list_keeps_missing_files() {
        let dir = std::env::temp_dir().join(format!("playlist-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let here = dir.join("Lied – schön.mid");
        std::fs::write(&here, b"x").unwrap();
        let all = vec![here.clone(), dir.join("fehlt.mid"), PathBuf::from(r"\\?\Q:\weg\#1 100%.mid")];
        for name in ["liste.m3u8", "liste.m3u"] {
            let file = dir.join(name);
            let items: Vec<Item> = all.iter().map(|p| Item { path: p.clone(), title: "Titel\nzwei".into(), secs: Some(61.6) }).collect();
            write(&file, &items).unwrap();
            let before = std::fs::read(&file).unwrap();
            assert!(String::from_utf8_lossy(&before).contains("#EXTINF:62,Titel zwei\r\n"));
            let back = read(&file).unwrap();
            assert_eq!(back, all, "{name}");
            let mut check = Checker::default();
            assert_eq!(back.iter().map(|p| check.missing(p)).collect::<Vec<_>>(), [false, true, true]);
            assert_eq!(std::fs::read(&file).unwrap(), before, "Lesen ändert die Liste nicht");
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3, "keine Reste");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_lists_of_other_programs() {
        let base = Path::new(r"C:\Musik\Listen");
        let text = b"#EXTM3U\n#EXTINF:12,x\n..\\MIDI\\a.mid\nb.mid\n\\c.mid\nD:/m/d.mid\nfile:///C:/m/e%20f.mid\nhttp://x/y.mid\nb.mid\n";
        assert_eq!(
            parse(text, base),
            paths(&[r"C:\Musik\MIDI\a.mid", r"C:\Musik\Listen\b.mid", r"C:\c.mid", r"D:\m\d.mid", r"C:\m\e f.mid"])
        );
        assert_eq!(parse(b"C:\\Gr\xFC\xDFe \x96 1.mid", base), paths(&[r"C:\Grüße – 1.mid"]), "alte .m3u in Windows-1252");
        assert!(is_playlist(Path::new("A.M3U8")) && is_playlist(Path::new("b.m3u")) && !is_playlist(Path::new("c.mid")));
    }
}
