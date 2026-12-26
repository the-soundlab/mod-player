//! Windows-Besonderheiten: Ordner, Verknüpfungen, Registry (Eintrag unter Apps,
//! Dateizuordnung), Administratorrechte, Löschen der Deinstallation nach ihrem Ende.
//!
//! Testmodus: Mit MODPLAYER_SETUP_TEST=<Ordner> wird außerhalb dieses Ordners nichts
//! angefasst – Desktop, Startmenü, %APPDATA% und %LOCALAPPDATA% sind Unterordner davon, die
//! Registry ist <Ordner>\registry.json, und „jetzt starten“ schreibt nur <Ordner>\started.txt.
//! MODPLAYER_SETUP_TEST_REGKEY=<Name> prüft zusätzlich den echten Registry-Code, aber unter
//! HKCU\Software\<Name>\… statt HKCU\… (den Schlüssel danach wieder löschen).

use serde_json::{Map, Value};
use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    STGM_READ,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegQueryInfoKeyW,
    RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE,
    REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{
    IShellLinkW, SHChangeNotify, SHGetKnownFolderPath, ShellExecuteExW, ShellLink, FOLDERID_Desktop,
    FOLDERID_LocalAppData, FOLDERID_Programs, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, SEE_MASK_NOASYNC,
    SEE_MASK_NOCLOSEPROCESS, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub const APP_NAME: &str = "MOD Player";
pub const APP_EXE: &str = "ModPlayer.exe";
pub const UNINSTALL_EXE: &str = "Uninstall.exe";
pub const UNINSTALL_RECORD: &str = "uninstall.json";
pub const SETTINGS_FILE: &str = "settings.json";
/// Gemessene Lautheit der Titel (wie im Programm, loudness.rs)
pub const LOUDNESS_FILE: &str = "lautheit.json";
/// Neben ModPlayer.exe: das Programm speichert Einstellungen und Lautheitswerte in seinem Ordner.
pub const PORTABLE_FILE: &str = "portable.txt";
/// Ordner der Einstellungen unter %APPDATA% (wie im Programm, settings.rs).
const DATA_DIR: &str = "ModPlayer";
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MOD Player";
/// Apps-Eintrag des früheren Inno-Setups (bis 2.6.1, für den Benutzer installiert). Das neue
/// Setup übernimmt eine solche Installation: gleicher Ordner, gleiche Optionen, und der alte
/// Eintrag verschwindet, damit „MOD Player“ unter Apps nur einmal steht.
pub const INNO_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{B6E1F0A2-5C3D-4E8F-9A71-2D4C6B8E0F13}_is1";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn test_dir() -> Option<PathBuf> {
    std::env::var_os("MODPLAYER_SETUP_TEST").filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn wide_str(s: &str) -> Vec<u16> {
    wide(OsStr::new(s))
}

#[derive(Clone, Copy)]
pub enum Folder {
    Desktop,
    StartMenuPrograms,
    LocalAppData,
    RoamingAppData,
}

/// Ein Benutzerordner (der echte – der Desktop kann in OneDrive liegen – oder der
/// Stellvertreter im Testordner).
pub fn known_folder(folder: Folder) -> Option<PathBuf> {
    if let Some(test) = test_dir() {
        let sub = match folder {
            Folder::Desktop => "Desktop",
            Folder::StartMenuPrograms => "StartMenu",
            Folder::LocalAppData => "LocalAppData",
            Folder::RoamingAppData => "AppData",
        };
        return Some(test.join(sub));
    }
    let id = match folder {
        Folder::Desktop => FOLDERID_Desktop,
        Folder::StartMenuPrograms => FOLDERID_Programs,
        Folder::LocalAppData => FOLDERID_LocalAppData,
        Folder::RoamingAppData => FOLDERID_RoamingAppData,
    };
    unsafe {
        let p = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        path
    }
}

/// Vorschlag für den Zielordner: der einer vorhandenen Installation (dieses Setups oder des
/// früheren Inno-Setups), sonst %LOCALAPPDATA%\Programs\MOD Player (wie das Inno-Setup).
pub fn default_install_dir() -> PathBuf {
    existing_install_dir().unwrap_or_else(|| {
        known_folder(Folder::LocalAppData).unwrap_or_else(|| PathBuf::from(r"C:\Programs")).join("Programs").join(APP_NAME)
    })
}

/// Ordner einer vorhandenen Installation laut ihrem Apps-Eintrag.
pub fn existing_install_dir() -> Option<PathBuf> {
    [(UNINSTALL_KEY, "InstallLocation"), (INNO_KEY, "Inno Setup: App Path"), (INNO_KEY, "InstallLocation")]
        .iter()
        .filter_map(|(key, name)| reg_get(key, name))
        .map(|s| PathBuf::from(s.trim().trim_end_matches('\\')))
        .find(|d| !d.as_os_str().is_empty())
}

/// Portabel: ein Ordner neben der Setup-Datei (auf einem USB-Stick also auf dem Stick).
pub fn default_portable_dir() -> PathBuf {
    if let Some(test) = test_dir() {
        return test.join("Portable").join(APP_NAME);
    }
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    here.or_else(|| known_folder(Folder::Desktop)).unwrap_or_else(|| PathBuf::from(r"C:\")).join(APP_NAME)
}

/// %APPDATA%\ModPlayer (Einstellungen, Wiedergabeliste und Lautheitswerte der installierten Fassung).
pub fn user_data_dir() -> Option<PathBuf> {
    known_folder(Folder::RoamingAppData).map(|d| d.join(DATA_DIR))
}

pub fn desktop_link() -> Option<PathBuf> {
    known_folder(Folder::Desktop).map(|d| d.join(format!("{APP_NAME}.lnk")))
}

pub fn start_menu_link() -> Option<PathBuf> {
    known_folder(Folder::StartMenuPrograms).map(|d| d.join(format!("{APP_NAME}.lnk")))
}

/// Ob in `dir` Dateien angelegt werden können (legt ihn an, falls er fehlt).
pub fn is_writable(dir: &Path) -> io::Result<bool> {
    match std::fs::create_dir_all(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Ok(false),
        Err(e) => return Err(e),
    }
    let probe = dir.join(format!(".write-test-{}", std::process::id()));
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Ok(false),
        Err(e) => Err(e),
    }
}

/// Ob die Programmdatei benutzt wird (das Programm läuft): Eine laufende EXE lässt sich
/// nicht zum Schreiben öffnen (Freigabeverletzung).
pub fn is_in_use(file: &Path) -> bool {
    match std::fs::OpenOptions::new().write(true).open(file) {
        Ok(_) => false,
        Err(e) => e.raw_os_error() == Some(32),
    }
}

/// Legt eine Verknüpfung (.lnk) auf `target` an.
pub fn create_shortcut(link: &Path, target: &Path, description: &str) -> Result<(), String> {
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let dir = target.parent().unwrap_or(Path::new(""));
    let (target_w, dir_w, desc_w, link_w) =
        (wide(target.as_os_str()), wide(dir.as_os_str()), wide_str(description), wide(link.as_os_str()));
    unsafe {
        // (der Thread kann COM schon haben; das ist in Ordnung)
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> windows::core::Result<()> {
            let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shell_link.SetPath(PCWSTR(target_w.as_ptr()))?;
            shell_link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()))?;
            shell_link.SetDescription(PCWSTR(desc_w.as_ptr()))?;
            shell_link.SetIconLocation(PCWSTR(target_w.as_ptr()), 0)?;
            shell_link.cast::<IPersistFile>()?.Save(PCWSTR(link_w.as_ptr()), true)
        })();
        result.map_err(|e| format!("{}: {e}", link.display()))
    }
}

/// Das Ziel einer Verknüpfung, über die Shell gelesen (in der Datei kann der Pfad auch nur
/// als Netzwerkpfad einer Freigabe stehen, etwa \\Rechner\Users\…, wenn C:\Users freigegeben ist).
pub fn shortcut_target(link: &Path) -> Option<PathBuf> {
    let link_w = wide(link.as_os_str());
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shell_link.cast::<IPersistFile>().ok()?.Load(PCWSTR(link_w.as_ptr()), STGM_READ).ok()?;
        let mut buf = vec![0u16; 32768];
        shell_link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        (len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len])))
    }
}

// ---------------------------------------------------------------------------------------
// Registry (immer HKEY_CURRENT_USER: keine Administratorrechte nötig)

/// Ein Registry-Wert.
#[derive(Clone, Debug)]
pub enum RegValue {
    Text(String),
    Number(u32),
}

fn test_reg_key() -> Option<String> {
    std::env::var("MODPLAYER_SETUP_TEST_REGKEY").ok().filter(|v| !v.is_empty() && !v.contains(['\\', '/']))
}

/// Testmodus ohne echten Registry-Zugriff: die Datei, die die Registry nachbildet.
fn registry_file() -> Option<PathBuf> {
    if test_reg_key().is_some() {
        return None;
    }
    test_dir().map(|d| d.join("registry.json"))
}

/// Der wirkliche Schlüssel unter HKCU (im Registry-Testmodus unter HKCU\Software\<Name>).
fn real_key(key: &str) -> Vec<u16> {
    match test_reg_key() {
        Some(k) => wide_str(&format!(r"Software\{k}\{key}")),
        None => wide_str(key),
    }
}

type RegFile = Map<String, Value>;

fn load_reg_file(file: &Path) -> RegFile {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

fn save_reg_file(file: &Path, map: &RegFile) -> Result<(), String> {
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(file, serde_json::to_string_pretty(map).unwrap()).map_err(|e| e.to_string())
}

/// Setzt Werte eines Schlüssels (legt ihn an). Name "" = Standardwert.
pub fn reg_set<S: AsRef<str>>(key: &str, values: &[(S, RegValue)]) -> Result<(), String> {
    if let Some(file) = registry_file() {
        let mut map = load_reg_file(&file);
        let entry = map.entry(key.to_string()).or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(obj) = entry {
            for (name, value) in values {
                let v = match value {
                    RegValue::Text(s) => Value::from(s.clone()),
                    RegValue::Number(n) => Value::from(*n),
                };
                obj.insert(name.as_ref().to_string(), v);
            }
        }
        return save_reg_file(&file, &map);
    }
    let key_w = real_key(key);
    unsafe {
        let mut hkey = HKEY::default();
        let err = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        );
        if err != ERROR_SUCCESS {
            return Err(format!("registry {key}: {err:?}"));
        }
        let mut result = Ok(());
        for (name, value) in values {
            let name = name.as_ref();
            let name_w = wide_str(name);
            let (kind, bytes): (REG_VALUE_TYPE, Vec<u8>) = match value {
                RegValue::Text(s) => (REG_SZ, wide_str(s).iter().flat_map(|c| c.to_le_bytes()).collect()),
                RegValue::Number(n) => (REG_DWORD, n.to_le_bytes().to_vec()),
            };
            let err = RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), None, kind, Some(&bytes));
            if err != ERROR_SUCCESS {
                result = Err(format!("registry {key}\\{name}: {err:?}"));
            }
        }
        let _ = RegCloseKey(hkey);
        result
    }
}

/// Ein Textwert (Name "" = Standardwert).
pub fn reg_get(key: &str, name: &str) -> Option<String> {
    if let Some(file) = registry_file() {
        let map = load_reg_file(&file);
        return map.get(key)?.get(name)?.as_str().map(str::to_string);
    }
    let key_w = real_key(key);
    let name_w = wide_str(name);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr()), None, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return None;
        }
        let mut size = 0u32;
        let mut kind = REG_VALUE_TYPE::default();
        let mut value = None;
        if RegQueryValueExW(hkey, PCWSTR(name_w.as_ptr()), None, Some(&mut kind), None, Some(&mut size)) == ERROR_SUCCESS
            && kind == REG_SZ
        {
            let mut buf = vec![0u8; size as usize];
            if RegQueryValueExW(hkey, PCWSTR(name_w.as_ptr()), None, None, Some(buf.as_mut_ptr()), Some(&mut size))
                == ERROR_SUCCESS
            {
                let (pairs, _) = buf[..size as usize].as_chunks::<2>();
                let units: Vec<u16> = pairs.iter().map(|c| u16::from_le_bytes(*c)).collect();
                value = Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string());
            }
        }
        let _ = RegCloseKey(hkey);
        value
    }
}

/// Löscht einen Wert (fehlt er, ist nichts zu tun).
pub fn reg_delete_value(key: &str, name: &str) {
    if let Some(file) = registry_file() {
        let mut map = load_reg_file(&file);
        if let Some(Value::Object(obj)) = map.get_mut(key) {
            obj.remove(name);
        }
        let _ = save_reg_file(&file, &map);
        return;
    }
    let key_w = real_key(key);
    let name_w = wide_str(name);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr()), None, KEY_WRITE, &mut hkey) == ERROR_SUCCESS {
            let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

/// Löscht einen Schlüssel mit allem darunter.
pub fn reg_delete_tree(key: &str) {
    if let Some(file) = registry_file() {
        let mut map = load_reg_file(&file);
        let below = format!("{key}\\");
        map.retain(|k, _| k != key && !k.starts_with(&below));
        let _ = save_reg_file(&file, &map);
        return;
    }
    let key_w = real_key(key);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr()));
    }
}

/// Löscht einen Schlüssel, wenn er weder Werte noch Unterschlüssel hat.
pub fn reg_delete_key_if_empty(key: &str) {
    if let Some(file) = registry_file() {
        let mut map = load_reg_file(&file);
        let below = format!("{key}\\");
        let has_values = map.get(key).and_then(Value::as_object).is_some_and(|o| !o.is_empty());
        let has_subkeys = map.keys().any(|k| k.starts_with(&below));
        if !has_values && !has_subkeys {
            map.remove(key);
            let _ = save_reg_file(&file, &map);
        }
        return;
    }
    let key_w = real_key(key);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr()), None, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return;
        }
        let (mut subkeys, mut values) = (0u32, 0u32);
        let err = RegQueryInfoKeyW(
            hkey,
            None,
            None,
            None,
            Some(&mut subkeys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        );
        let _ = RegCloseKey(hkey);
        if err == ERROR_SUCCESS && subkeys == 0 && values == 0 {
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr()));
        }
    }
}

/// Sagt dem Explorer, dass sich Dateizuordnungen geändert haben (nicht im Testmodus).
pub fn notify_associations_changed() {
    if test_dir().is_some() || test_reg_key().is_some() {
        return;
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

// ---------------------------------------------------------------------------------------

/// Ein Befehlszeilenargument für CommandLineToArgvW.
pub fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
                continue;
            }
            _ => {}
        }
        if c != '\\' {
            out.push_str(&"\\".repeat(backslashes));
            backslashes = 0;
            out.push(c);
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// Startet dieses Programm mit Administratorrechten (Windows fragt nach) und wartet darauf:
/// Ok(Rückgabewert), Err, wenn es abgelehnt wurde oder nicht starten konnte.
pub fn run_elevated(args: &[String]) -> Result<u32, String> {
    // im Testmodus nie: das zeigte dem Benutzer eine Rückfrage der Benutzerkontensteuerung
    if test_dir().is_some() || test_reg_key().is_some() {
        return Err("test mode: no administrator rights".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let params = args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ");
    let (verb_w, exe_w, params_w) = (wide_str("runas"), wide(exe.as_os_str()), wide_str(&params));
    unsafe {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: PCWSTR(verb_w.as_ptr()),
            lpFile: PCWSTR(exe_w.as_ptr()),
            lpParameters: PCWSTR(params_w.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info).map_err(|e| e.message().to_string())?;
        if info.hProcess.is_invalid() {
            return Err("no process".into());
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        Ok(code)
    }
}

/// Startet das installierte Programm (nicht im Testmodus).
pub fn launch(exe: &Path) -> Result<(), String> {
    if let Some(test) = test_dir() {
        return std::fs::write(test.join("started.txt"), exe.display().to_string()).map_err(|e| e.to_string());
    }
    let dir = exe.parent().unwrap_or(Path::new("."));
    Command::new(exe).current_dir(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Löscht Dateien und (leere) Ordner, sobald sie nicht mehr benutzt werden – für die
/// Deinstallation, die sich nicht selbst löschen kann, solange sie läuft (sie zeigt eventuell
/// noch ihre letzte Meldung; versucht es bis zu zehn Minuten lang jede Sekunde).
pub fn delete_after_exit(files: &[PathBuf], dirs: &[PathBuf]) {
    let mut cmd = String::from("/d /c ping 127.0.0.1 -n 2 >nul");
    for f in files {
        let f = f.display();
        cmd.push_str(&format!(
            " & for /l %i in (1,1,600) do @if exist \"{f}\" (del /f /q \"{f}\" >nul 2>&1 & if exist \"{f}\" ping 127.0.0.1 -n 2 >nul)"
        ));
    }
    for d in dirs {
        cmd.push_str(&format!(" & rmdir \"{}\"", d.display()));
    }
    let temp = std::env::temp_dir();
    let _ = Command::new("cmd.exe").raw_arg(cmd).current_dir(temp).creation_flags(CREATE_NO_WINDOW).spawn();
}
