//! Installieren und Deinstallieren ohne Oberfläche (Assistent, stiller Modus und der
//! Hilfsprozess mit Administratorrechten verwenden das alle).
//!
//! Eine Installation durch das frühere Inno-Setup (bis 2.6.1) wird übernommen: Das Setup
//! schlägt ihren Ordner und ihre Optionen vor, ersetzt die Programmdateien, räumt die Reste
//! des Inno-Setups weg (unins000.*, der alte Ordner licenses, THIRD-PARTY.txt) und löscht
//! dessen Apps-Eintrag. Einstellungen, Wiedergabeliste und Lautheitswerte unter
//! %APPDATA%\ModPlayer bleiben unberührt.

use crate::payload::Payload;
use crate::system::{
    self, reg_delete_key_if_empty, reg_delete_tree, reg_delete_value, reg_get, reg_set, RegValue, APP_EXE, APP_NAME,
    INNO_KEY, PORTABLE_FILE, UNINSTALL_EXE, UNINSTALL_KEY, UNINSTALL_RECORD,
};
use crate::text::{t, Lang};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug)]
pub struct Options {
    pub lang: Lang,
    pub portable: bool,
    pub dir: PathBuf,
    pub desktop: bool,
    pub start_menu: bool,
    /// MOD Player als Standardprogramm für Tracker-Module eintragen
    pub assoc: bool,
}

/// Was die Deinstallation wissen muss (uninstall.json im Programmordner).
#[derive(Serialize, Deserialize, Debug, Default)]
pub struct Record {
    pub version: String,
    pub lang: String,
    pub files: Vec<String>,
}

pub enum Failure {
    Cancelled,
    /// Das Programm läuft aus dem Zielordner.
    InUse,
    /// Löschen braucht Administratorrechte.
    NeedsAdmin,
    Damaged,
    Other(String),
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::InvalidData {
            Failure::Damaged
        } else {
            Failure::Other(e.to_string())
        }
    }
}

impl Failure {
    pub fn text(&self) -> String {
        match self {
            Failure::Cancelled => "cancelled".into(),
            Failure::InUse => "in use".into(),
            Failure::NeedsAdmin => "needs administrator rights".into(),
            Failure::Damaged => "damaged".into(),
            Failure::Other(s) => s.clone(),
        }
    }
}

fn native(rel: &str) -> PathBuf {
    rel.split('/').collect()
}

/// Was bei einer vorhandenen Installation gewählt war: (Desktop, Startmenü, Standard-Player).
/// Zuerst der Apps-Eintrag dieses Setups, sonst der des früheren Inno-Setups.
pub fn previous_choices() -> Option<(bool, bool, bool)> {
    if reg_get(UNINSTALL_KEY, "DisplayName").is_some() {
        let has = |name: &str| reg_get(UNINSTALL_KEY, name).is_some_and(|s| !s.is_empty());
        let assoc = reg_get(UNINSTALL_KEY, "DefaultPlayer").is_none_or(|v| v != "0");
        return Some((has("DesktopShortcut"), has("StartMenuShortcut"), assoc));
    }
    let tasks = reg_get(INNO_KEY, "Inno Setup: Selected Tasks")?.to_lowercase();
    let task = |name: &str| tasks.split(',').any(|t| t.trim() == name);
    // (das Inno-Setup legte den Startmenü-Eintrag immer an)
    Some((task("desktopicon"), true, task("assoc")))
}

/// Dateien, die das frühere Inno-Setup installiert hat und die es jetzt nicht mehr gibt
/// (die Lizenztexte stehen jetzt gesammelt in THIRD-PARTY-LICENSES.txt).
const INNO_LEFTOVERS: [&str; 16] = [
    "unins000.exe",
    "unins000.dat",
    "THIRD-PARTY.txt",
    r"licenses\License.FLAC.txt",
    r"licenses\License.mpg123.Authors.txt",
    r"licenses\License.mpg123.txt",
    r"licenses\License.mpt.BSD-3-Clause.txt",
    r"licenses\License.mpt.BSL-1.0.txt",
    r"licenses\License.ogg.txt",
    r"licenses\License.PortAudio.txt",
    r"licenses\License.portaudiocpp.txt",
    r"licenses\License.PugiXML.txt",
    r"licenses\License.Vorbis.txt",
    r"licenses\License.zlib.txt",
    r"licenses\wxWidgets-LGPL.txt",
    r"licenses\wxWidgets-Licence.txt",
];

/// Reste des Inno-Setups im Programmordner löschen (nur die bekannten Dateien; der Ordner
/// licenses nur, wenn er danach leer ist).
fn remove_inno_leftovers(dir: &Path) {
    if !dir.join("unins000.exe").is_file() && !dir.join("unins000.dat").is_file() {
        return;
    }
    for rel in INNO_LEFTOVERS {
        let _ = std::fs::remove_file(dir.join(rel));
    }
    let _ = std::fs::remove_dir(dir.join("licenses"));
}

/// Teil 1 (braucht für geschützte Ordner Administratorrechte): entpackt das Programm nach
/// `opts.dir`; installiert dazu Uninstall.exe und uninstall.json, portabel die Datei, die es
/// portabel macht. Meldet (Byte fertig, Byte gesamt, Dateiname).
pub fn extract(
    payload: &Payload,
    opts: &Options,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64, &str),
) -> Result<u64, Failure> {
    let dir = &opts.dir;
    let exe = dir.join(APP_EXE);
    if exe.is_file() && system::is_in_use(&exe) {
        return Err(Failure::InUse);
    }
    // eine beschädigte Setup-Datei darf nichts ersetzen
    payload.verify()?;
    std::fs::create_dir_all(dir).map_err(|e| Failure::Other(format!("{}: {e}", dir.display())))?;
    let total = payload.total();
    let mut done = 0u64;
    let mut installed = Vec::new();
    let mut buf = vec![0u8; 1 << 20];
    payload
        .extract(|entry, data| {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
            progress(done, total, &entry.path);
            let target = dir.join(native(&entry.path));
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            // daneben schreiben, dann ersetzen: eine Datei ist entweder alt oder neu
            let part = target.with_file_name(format!("{}.part", target.file_name().unwrap().to_string_lossy()));
            let mut out = std::fs::File::create(&part)?;
            loop {
                let n = data.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                done += n as u64;
                if cancel.load(Ordering::Relaxed) {
                    drop(out);
                    let _ = std::fs::remove_file(&part);
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                }
                progress(done, total, &entry.path);
            }
            out.sync_all()?;
            drop(out);
            std::fs::rename(&part, &target)
                .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", target.display())))?;
            installed.push(entry.path.clone());
            Ok(())
        })
        .map_err(|e| match e.kind() {
            io::ErrorKind::Interrupted => Failure::Cancelled,
            io::ErrorKind::InvalidData => Failure::Damaged,
            _ => Failure::Other(e.to_string()),
        })?;

    if opts.portable {
        // portable.txt neben dem Programm = portable Fassung (Einstellungen im selben Ordner)
        let note = dir.join(PORTABLE_FILE);
        if !note.exists() {
            std::fs::write(&note, format!("\u{feff}{}", t(opts.lang, "portable-note")))?;
        }
    } else {
        remove_inno_leftovers(dir);
        payload.copy_stub(&dir.join(UNINSTALL_EXE))?;
        installed.push(UNINSTALL_EXE.into());
        // Dateien einer früheren Installation, die noch da sind
        for old in read_record(dir).map(|r| r.files).unwrap_or_default() {
            if !installed.contains(&old) && dir.join(native(&old)).is_file() {
                installed.push(old);
            }
        }
        let record = Record { version: payload.index.version.clone(), lang: opts.lang.code().into(), files: installed };
        std::fs::write(dir.join(UNINSTALL_RECORD), serde_json::to_string_pretty(&record).unwrap())?;
    }
    progress(total, total, "");
    Ok(total)
}

/// Teil 2 (immer als der Benutzer): Verknüpfungen, Dateizuordnung und der Eintrag unter
/// Einstellungen > Apps; der Apps-Eintrag des früheren Inno-Setups verschwindet.
pub fn finish(opts: &Options, version: &str, bytes: u64) -> Result<(), Failure> {
    let exe = opts.dir.join(APP_EXE);
    let mut desktop = String::new();
    let mut start_menu = String::new();
    if opts.desktop {
        if let Some(link) = system::desktop_link() {
            system::create_shortcut(&link, &exe, APP_NAME).map_err(Failure::Other)?;
            desktop = link.display().to_string();
        }
    } else if !opts.portable {
        // abgewählt: eine Verknüpfung einer früheren Installation entfernen
        remove_link_into(system::desktop_link(), &opts.dir);
    }
    if opts.portable {
        return Ok(());
    }
    if opts.start_menu {
        if let Some(link) = system::start_menu_link() {
            system::create_shortcut(&link, &exe, APP_NAME).map_err(Failure::Other)?;
            start_menu = link.display().to_string();
        }
    } else {
        remove_link_into(system::start_menu_link(), &opts.dir);
    }
    register_associations(&exe, opts.lang, opts.assoc).map_err(Failure::Other)?;
    let dir = opts.dir.display().to_string();
    let uninstaller = opts.dir.join(UNINSTALL_EXE).display().to_string();
    let values = [
        ("DisplayName", RegValue::Text(APP_NAME.into())),
        ("DisplayVersion", RegValue::Text(version.into())),
        ("Publisher", RegValue::Text("the-soundlab".into())),
        ("InstallLocation", RegValue::Text(dir)),
        ("DisplayIcon", RegValue::Text(exe.display().to_string())),
        ("UninstallString", RegValue::Text(format!("\"{uninstaller}\""))),
        ("QuietUninstallString", RegValue::Text(format!("\"{uninstaller}\" --silent"))),
        ("NoModify", RegValue::Number(1)),
        ("NoRepair", RegValue::Number(1)),
        ("EstimatedSize", RegValue::Number((bytes / 1024).min(u32::MAX as u64) as u32)),
        ("Language", RegValue::Text(opts.lang.code().into())),
        ("DesktopShortcut", RegValue::Text(desktop)),
        ("StartMenuShortcut", RegValue::Text(start_menu)),
        ("DefaultPlayer", RegValue::Text(if opts.assoc { "1" } else { "0" }.into())),
    ];
    reg_set(UNINSTALL_KEY, &values).map_err(Failure::Other)?;
    // die alte Installation ist jetzt diese: kein zweiter Eintrag unter Apps
    if reg_get(INNO_KEY, "DisplayName").is_some() {
        reg_delete_tree(INNO_KEY);
    }
    Ok(())
}

fn remove_link_into(link: Option<PathBuf>, dir: &Path) {
    if let Some(link) = link.filter(|l| link_points_into(l, dir)) {
        let _ = std::fs::remove_file(link);
    }
}

// ---------------------------------------------------------------------------------------
// Dateizuordnung (alles unter HKCU, dieselben Schlüssel wie im früheren Inno-Setup)

const PROG_ID: &str = "ModPlayer.Module";
/// Endungen, für die der MOD Player Standardprogramm werden kann (wie im Inno-Setup)
pub const EXTENSIONS: [&str; 18] = [
    "mod", "s3m", "xm", "it", "mptm", "mo3", "669", "mtm", "stm", "ult", "far", "okt", "med", "dbm", "mdl", "ptm", "psm",
    "umx",
];
const CLASSES: &str = r"Software\Classes";
const APP_KEY: &str = r"Software\ModPlayer";
const CAPABILITIES: &str = r"Software\ModPlayer\Capabilities";
const REGISTERED_APPS: &str = r"Software\RegisteredApplications";

fn previous_default_name(ext: &str) -> String {
    format!("PreviousDefault.{ext}")
}

/// „Öffnen mit“, die Standard-Apps-Fähigkeiten und (mit `make_default`) die Zuordnung der
/// Endungen. Eine vorher eingetragene Zuordnung merkt sich der Apps-Eintrag; die
/// Deinstallation stellt sie wieder her. (Eine Auswahl, die der Benutzer in Windows selbst
/// getroffen hat, steht woanders und gewinnt immer.)
pub fn register_associations(exe: &Path, lang: Lang, make_default: bool) -> Result<(), String> {
    let text = |s: &str| RegValue::Text(s.to_string());
    let exe_text = exe.display().to_string();
    let icon = format!("{exe_text},0");
    let command = format!("\"{exe_text}\" \"%1\"");
    let prog = format!(r"{CLASSES}\{PROG_ID}");
    reg_set(&prog, &[("", text(t(lang, "file-type")))])?;
    reg_set(&format!(r"{prog}\DefaultIcon"), &[("", text(&icon))])?;
    reg_set(&format!(r"{prog}\shell\open\command"), &[("", text(&command))])?;
    let app = format!(r"{CLASSES}\Applications\{APP_EXE}");
    reg_set(&app, &[("FriendlyAppName", text(APP_NAME))])?;
    reg_set(&format!(r"{app}\DefaultIcon"), &[("", text(&icon))])?;
    reg_set(&format!(r"{app}\shell\open\command"), &[("", text(&command))])?;
    let types: Vec<(String, RegValue)> = EXTENSIONS.iter().map(|e| (format!(".{e}"), text(""))).collect();
    reg_set(&format!(r"{app}\SupportedTypes"), &types)?;
    reg_set(
        CAPABILITIES,
        &[("ApplicationName", text(APP_NAME)), ("ApplicationDescription", text(t(lang, "app-description")))],
    )?;
    let assoc: Vec<(String, RegValue)> = EXTENSIONS.iter().map(|e| (format!(".{e}"), text(PROG_ID))).collect();
    reg_set(&format!(r"{CAPABILITIES}\FileAssociations"), &assoc)?;
    reg_set(REGISTERED_APPS, &[(APP_NAME, text(CAPABILITIES))])?;
    for e in EXTENSIONS {
        reg_set(&format!(r"{CLASSES}\.{e}\OpenWithProgids"), &[(PROG_ID, text(""))])?;
    }
    if make_default {
        for e in EXTENSIONS {
            let key = format!(r"{CLASSES}\.{e}");
            let current = reg_get(&key, "");
            if current.as_deref() == Some(PROG_ID) {
                continue;
            }
            if let Some(previous) = current.filter(|p| !p.is_empty()) {
                reg_set(UNINSTALL_KEY, &[(previous_default_name(e), text(&previous))])?;
            }
            reg_set(&key, &[("", text(PROG_ID))])?;
        }
    }
    system::notify_associations_changed();
    Ok(())
}

/// Nimmt alles von `register_associations` zurück; fremde Einträge bleiben unberührt.
/// (Vor dem Löschen des Apps-Eintrags aufrufen: dort stehen die früheren Zuordnungen.)
pub fn unregister_associations() {
    for e in EXTENSIONS {
        let key = format!(r"{CLASSES}\.{e}");
        if reg_get(&key, "").as_deref() == Some(PROG_ID) {
            match reg_get(UNINSTALL_KEY, &previous_default_name(e)).filter(|p| !p.is_empty()) {
                Some(previous) => {
                    let _ = reg_set(&key, &[("", RegValue::Text(previous))]);
                }
                None => reg_delete_value(&key, ""),
            }
        }
        let open_with = format!(r"{key}\OpenWithProgids");
        reg_delete_value(&open_with, PROG_ID);
        reg_delete_key_if_empty(&open_with);
        reg_delete_key_if_empty(&key);
    }
    reg_delete_tree(&format!(r"{CLASSES}\{PROG_ID}"));
    reg_delete_tree(&format!(r"{CLASSES}\Applications\{APP_EXE}"));
    reg_delete_tree(APP_KEY);
    reg_delete_value(REGISTERED_APPS, APP_NAME);
    system::notify_associations_changed();
}

// ---------------------------------------------------------------------------------------

/// Ob `dir` wie eine Installation dieses Programms aussieht (oder leer ist).
pub fn is_empty_or_ours(dir: &Path) -> bool {
    match std::fs::read_dir(dir) {
        Err(_) => true,
        Ok(mut entries) => entries.next().is_none() || dir.join(APP_EXE).is_file(),
    }
}

pub fn read_record(dir: &Path) -> Option<Record> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(UNINSTALL_RECORD)).ok()?).ok()
}

/// Löscht die installierten Dateien (nicht Uninstall.exe selbst, die gerade läuft; siehe
/// `delete_uninstaller_later`).
pub fn remove_files(dir: &Path) -> Result<(), Failure> {
    let exe = dir.join(APP_EXE);
    if exe.is_file() && system::is_in_use(&exe) {
        return Err(Failure::InUse);
    }
    let record = read_record(dir).unwrap_or_default();
    let mut files = record.files;
    if files.is_empty() {
        files.push(APP_EXE.into());
    }
    files.push(UNINSTALL_RECORD.into());
    for rel in &files {
        if rel == UNINSTALL_EXE {
            continue;
        }
        let path = dir.join(native(rel));
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Err(Failure::NeedsAdmin),
            Err(e) => return Err(Failure::Other(format!("{}: {e}", path.display()))),
        }
    }
    // Unterordner, die jetzt leer sind (eigene Dateien darin bleiben)
    let mut dirs: Vec<PathBuf> = files.iter().filter_map(|f| dir.join(native(f)).parent().map(Path::to_path_buf)).collect();
    dirs.sort();
    dirs.dedup();
    for d in dirs.iter().rev() {
        if d != dir {
            let _ = std::fs::remove_dir(d);
        }
    }
    Ok(())
}

/// Der Teil der Deinstallation, der als der Benutzer läuft: Verknüpfungen, Dateizuordnung,
/// Apps-Eintrag, auf Wunsch die Einstellungen.
pub fn uninstall_user_part(dir: &Path, remove_user_data: bool) {
    for name in ["DesktopShortcut", "StartMenuShortcut"] {
        if let Some(link) = reg_get(UNINSTALL_KEY, name).filter(|s| !s.is_empty()) {
            let _ = std::fs::remove_file(link);
        }
    }
    // (auch Verknüpfungen, deren Eintrag fehlt, wenn sie hierher zeigen)
    for link in [system::desktop_link(), system::start_menu_link()].into_iter().flatten() {
        let _ = link_points_into(&link, dir).then(|| std::fs::remove_file(&link));
    }
    unregister_associations();
    reg_delete_tree(UNINSTALL_KEY);
    if let Some(data) = system::user_data_dir() {
        if remove_user_data {
            let _ = std::fs::remove_dir_all(data);
        } else {
            // nur die Angabe der laufenden Instanz (das Programm legt sie beim Start neu an)
            let _ = std::fs::remove_file(data.join("instance"));
        }
    }
}

/// Ob eine .lnk-Datei auf das Programm in `dir` zeigt: ihr Ziel laut Shell, sonst grob der
/// Pfad als UTF-16 oder ANSI in der Datei.
fn link_points_into(link: &Path, dir: &Path) -> bool {
    let Ok(bytes) = std::fs::read(link) else { return false };
    let target = dir.join(APP_EXE).display().to_string().to_lowercase();
    if system::shortcut_target(link).is_some_and(|t| t.display().to_string().to_lowercase() == target) {
        return true;
    }
    let utf16: Vec<u8> = target.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let lower: Vec<u8> = bytes.iter().map(|b| b.to_ascii_lowercase()).collect();
    lower.windows(utf16.len()).any(|w| w == utf16.as_slice()) || lower.windows(target.len()).any(|w| w == target.as_bytes())
}

/// Entfernt Uninstall.exe und den dann leeren Ordner, nachdem dieses Programm beendet ist.
pub fn delete_uninstaller_later(dir: &Path) {
    system::delete_after_exit(&[dir.join(UNINSTALL_EXE)], &[dir.to_path_buf()]);
}
