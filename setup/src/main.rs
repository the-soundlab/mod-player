//! Setup des MOD Players: installiert ihn (Startmenü, Desktop-Verknüpfung, Dateizuordnung,
//! Eintrag unter Einstellungen > Apps, Deinstallation) oder entpackt die portable Fassung.
//! Dasselbe Programm ist die Deinstallation (als Uninstall.exe, ohne die Programmdaten).
//! Aufgebaut wie das Setup von MIDI Studio und barrierefrei wie das Programm: native
//! Steuerelemente, jedes in einer beschrifteten Gruppe, der Fokus springt auf jeder Seite
//! zum ersten Steuerelement.
//!
//! Befehlszeile (für Tests und Administratoren; Rückgabewert 0 = OK, 1 Fehler, 2 Programm
//! läuft, 3 Setup-Datei beschädigt, 4 abgebrochen, 5 braucht Administratorrechte):
//!   ModPlayer-Setup --silent [--mode install|portable] [--dir D] [--lang de|en]
//!                    [--desktop 0|1] [--start-menu 0|1] [--assoc 0|1] [--log F]
//!   Uninstall --silent [--remove-settings] [--log F]
//! Ohne --silent sind --lang, --mode und --dir nur Vorschläge für den Assistenten. Ohne
//! --desktop/--start-menu/--assoc gilt bei einer vorhandenen Installation deren Auswahl.
//! Die Sprache gilt für das Setup; der MOD Player selbst richtet sich nach Windows (Menü Ansicht).
//! Intern (mit Administratorrechten gestartet): --extract …, --remove-files …

#![windows_subsystem = "windows"]

mod install;
mod payload;
mod system;
mod text;
mod ui;

use install::{Failure, Options};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use text::Lang;

pub struct Args(Vec<String>);

impl Args {
    pub fn has(&self, name: &str) -> bool {
        self.0.iter().any(|a| a == name)
    }
    pub fn value(&self, name: &str) -> Option<&str> {
        self.0.iter().position(|a| a == name).and_then(|i| self.0.get(i + 1)).map(String::as_str)
    }
    fn flag(&self, name: &str, default: bool) -> bool {
        self.value(name).map_or(default, |v| v != "0")
    }
    fn lang(&self) -> Lang {
        self.value("--lang").and_then(Lang::from_code).unwrap_or_else(Lang::system)
    }
}

fn exit_code(result: &Result<(), Failure>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(Failure::Other(_)) => 1,
        Err(Failure::InUse) => 2,
        Err(Failure::Damaged) => 3,
        Err(Failure::Cancelled) => 4,
        Err(Failure::NeedsAdmin) => 5,
    }
}

fn write_log(args: &Args, result: &Result<(), Failure>) {
    for name in ["--log", "--result"] {
        if let Some(file) = args.value(name) {
            let text = match result {
                Ok(()) => "ok".to_string(),
                Err(e) => e.text(),
            };
            let _ = std::fs::write(file, text);
        }
    }
}

pub fn is_uninstaller(args: &Args) -> bool {
    args.has("--uninstall")
        || std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(system::UNINSTALL_EXE)))
            .unwrap_or(false)
}

/// Der Ordner der Installation, zu der diese Deinstallation gehört.
pub fn uninstall_dir(args: &Args) -> PathBuf {
    args.value("--dir").map(PathBuf::from).unwrap_or_else(|| {
        std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default()
    })
}

fn options_from_args(args: &Args) -> Options {
    let portable = args.value("--mode") == Some("portable");
    let dir = args.value("--dir").map(PathBuf::from).unwrap_or_else(|| {
        if portable {
            system::default_portable_dir()
        } else {
            system::default_install_dir()
        }
    });
    let (desktop, start_menu, assoc) = install::previous_choices().unwrap_or((true, true, true));
    Options {
        lang: args.lang(),
        portable,
        dir,
        desktop: args.flag("--desktop", !portable && desktop),
        start_menu: args.flag("--start-menu", start_menu),
        assoc: args.flag("--assoc", assoc),
    }
}

fn run_install(args: &Args, finish: bool) -> Result<(), Failure> {
    let exe = std::env::current_exe().map_err(|e| Failure::Other(e.to_string()))?;
    let payload = payload::open(&exe)?.ok_or(Failure::Damaged)?;
    let opts = options_from_args(args);
    let bytes = install::extract(&payload, &opts, &AtomicBool::new(false), &|_, _, _| {})?;
    if finish {
        install::finish(&opts, &payload.index.version, bytes)?;
    }
    Ok(())
}

fn run_uninstall(args: &Args) -> Result<(), Failure> {
    let dir = uninstall_dir(args);
    install::remove_files(&dir)?;
    install::uninstall_user_part(&dir, args.has("--remove-settings"));
    install::delete_uninstaller_later(&dir);
    Ok(())
}

fn main() {
    let args = Args(std::env::args().skip(1).collect());
    let cli = if args.has("--extract") {
        // Hilfsprozess des Assistenten mit Administratorrechten: nur die Dateien
        Some(run_install(&args, false))
    } else if args.has("--remove-files") {
        // Hilfsprozess der Deinstallation mit Administratorrechten
        let dir = uninstall_dir(&args);
        let result = install::remove_files(&dir);
        if result.is_ok() {
            install::delete_uninstaller_later(&dir);
        }
        Some(result)
    } else if args.has("--silent") {
        Some(if is_uninstaller(&args) { run_uninstall(&args) } else { run_install(&args, true) })
    } else {
        None
    };
    if let Some(result) = cli {
        write_log(&args, &result);
        std::process::exit(exit_code(&result));
    }
    let _ = wxdragon::main(move |_| {
        if is_uninstaller(&args) {
            ui::uninstall(&args);
        } else {
            ui::start(&args);
        }
    });
}
