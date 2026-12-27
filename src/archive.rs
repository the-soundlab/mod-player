//! Titel in ZIP-Archiven (dieselbe Datei im MOD Player und in MIDI Studio). Ein Titel im Archiv hat den Pfad „Archiv.zip\Ordner\Titel.mod“:
//! der Archivpfad plus der Pfad im Archiv. So bleibt er in Liste, Einstellungen und M3U8 ein
//! gewöhnlicher Pfad, und beim Abspielen wird er direkt aus dem Archiv gelesen.

use std::collections::HashMap;
use std::io::{self, Read};
use crate::i18n::t;
use std::path::{Path, PathBuf};

fn is_zip(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

/// (Archivdatei, Name im Archiv mit „/“), wenn der Pfad in einem ZIP-Archiv liegt
pub fn split(p: &Path) -> Option<(PathBuf, String)> {
    for anc in p.ancestors().skip(1) {
        if is_zip(anc) && anc.is_file() {
            let inner = p.strip_prefix(anc).ok()?;
            let name: Vec<String> = inner.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            return (!name.is_empty()).then(|| (anc.to_path_buf(), name.join("/")));
        }
    }
    None
}

/// Liest eine Datei, auch aus einem ZIP-Archiv
pub fn read(p: &Path) -> io::Result<Vec<u8>> {
    let Some((zip, name)) = split(p) else { return std::fs::read(p) };
    let mut ar = zip::ZipArchive::new(std::fs::File::open(&zip)?).map_err(io::Error::other)?;
    // Manche Windows-Packer speichern „\“ statt „/“: dann den Eintrag über den Namen suchen
    let index = match ar.index_for_name(&name) {
        Some(i) => i,
        None => (0..ar.len())
            .find(|&i| ar.name_for_index(i).and_then(|n| n.ok()).is_some_and(|n| n.replace('\\', "/").trim_start_matches('/') == name))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, t("Datei nicht im Archiv")))?,
    };
    let mut f = ar.by_index(index).map_err(io::Error::other)?;
    let mut out = Vec::with_capacity(f.size().min(256 << 20) as usize);
    f.read_to_end(&mut out)?;
    Ok(out)
}

/// Ist das ein ZIP-Archiv auf der Platte?
pub fn is_archive(p: &Path) -> bool {
    is_zip(p) && p.is_file()
}

/// Titel in einem Archiv, die `supported` abspielen kann, nach Namen sortiert
pub fn members(zip: &Path, supported: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let Ok(file) = std::fs::File::open(zip) else { return Vec::new() };
    let Ok(mut ar) = zip::ZipArchive::new(file) else { return Vec::new() };
    let mut out = Vec::new();
    for i in 0..ar.len() {
        let Ok(f) = ar.by_index(i) else { continue };
        if !f.is_file() {
            continue;
        }
        let Ok(name) = f.name().map(|n| n.to_string()) else { continue };
        // Keine Pfade, die aus dem Archiv herausführen
        if name.split(['/', '\\']).any(|c| c == ".." || c.contains(':')) || name.starts_with(['/', '\\']) {
            continue;
        }
        let mut p = zip.to_path_buf();
        for c in name.split(['/', '\\']).filter(|c| !c.is_empty()) {
            p.push(c);
        }
        if supported(&p) {
            out.push(p);
        }
    }
    out.sort_by_key(|a| a.to_string_lossy().to_lowercase());
    out
}

/// Tage seit dem 1.1.1970 für ein Datum des gregorianischen Kalenders
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// Größe und Änderungszeit (Sekunden seit 1970) jeder Datei im Archiv, nach ihrem Namen im
/// Archiv mit „/“ und in Kleinbuchstaben (zum Sortieren). Die Zeit steht im Archiv als Ortszeit;
/// zum Vergleichen reicht das.
pub fn member_stats(zip: &Path) -> HashMap<String, (u64, Option<f64>)> {
    let mut out = HashMap::new();
    let Ok(file) = std::fs::File::open(zip) else { return out };
    let Ok(mut ar) = zip::ZipArchive::new(file) else { return out };
    for i in 0..ar.len() {
        let Ok(f) = ar.by_index(i) else { continue };
        let Ok(name) = f.name().map(|n| n.replace('\\', "/").trim_start_matches('/').to_lowercase()) else { continue };
        let secs = f.last_modified().map(|t| {
            let days = days_from_civil(t.year().into(), t.month().into(), t.day().into());
            (days * 86_400 + i64::from(t.hour()) * 3600 + i64::from(t.minute()) * 60 + i64::from(t.second())) as f64
        });
        out.insert(name, (f.size(), secs));
    }
    out
}

/// Das Archiv, in dem ein Titel liegt, sonst der Pfad selbst (für „Im Explorer zeigen“)
pub fn on_disk(p: &Path) -> PathBuf {
    split(p).map_or_else(|| p.to_path_buf(), |(zip, _)| zip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn modules_are_read_from_a_zip() {
        let dir = std::env::temp_dir().join(format!("modplayer-zip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("Pack.zip");
        {
            let mut w = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
            let when = zip::DateTime::from_date_and_time(2020, 5, 17, 12, 30, 0).unwrap();
            let opt = zip::write::SimpleFileOptions::default().last_modified_time(when);
            w.start_file("Sub/b song.xm", opt).unwrap();
            w.write_all(b"second").unwrap();
            w.start_file("a.mod", opt).unwrap();
            w.write_all(b"first").unwrap();
            w.start_file("readme.txt", opt).unwrap();
            w.write_all(b"text").unwrap();
            w.start_file("../evil.mod", opt).unwrap();
            w.write_all(b"no").unwrap();
            w.finish().unwrap();
        }
        let found = members(&zip_path, |p| p.extension().is_some_and(|e| e == "mod" || e == "xm"));
        assert_eq!(found, vec![zip_path.join("a.mod"), zip_path.join("Sub").join("b song.xm")]);
        assert_eq!(split(&found[1]), Some((zip_path.clone(), "Sub/b song.xm".to_string())));
        assert_eq!(read(&found[0]).unwrap(), b"first");
        assert_eq!(read(&found[1]).unwrap(), b"second");
        assert_eq!(on_disk(&found[1]), zip_path);
        assert!(read(&zip_path.join("fehlt.mod")).is_err());
        assert_eq!(split(&dir.join("normal.mod")), None);
        // Größe und Datum zum Sortieren (17.5.2020 12:30 = 1589718600 s)
        let stats = member_stats(&zip_path);
        assert_eq!(stats.get("sub/b song.xm"), Some(&(6, Some(1_589_718_600.0))));
        assert_eq!(stats.get("a.mod").map(|s| s.0), Some(5));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn calendar_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(1969, 12, 31), -1);
    }
}
