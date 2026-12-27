//! Texte des Installers (Deutsch, Englisch; das Programm selbst ist deutschsprachig). `&` vor einem
//! Buchstaben ist die Zugriffstaste; sie ist je Seite und Sprache eindeutig (siehe Test).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    De,
    En,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::De, Lang::En];

    pub fn code(self) -> &'static str {
        match self {
            Lang::De => "de",
            Lang::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        match code {
            "de" => Some(Lang::De),
            "en" => Some(Lang::En),
            _ => None,
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Lang::De => "Deutsch",
            Lang::En => "English",
        }
    }

    /// Deutsch, wenn Windows auf Deutsch läuft, sonst Englisch.
    pub fn system() -> Lang {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // Hauptsprache = untere 10 Bit; Deutsch = 0x07
        if unsafe { GetUserDefaultUILanguage() } & 0x3FF == 0x07 {
            Lang::De
        } else {
            Lang::En
        }
    }
}

/// (Schlüssel, Deutsch, Englisch)
const TEXTS: &[(&str, &str, &str)] = &[
    ("setup-title", "MOD Player – Installation", "MOD Player – Setup"),
    (
        "setup-welcome",
        "Willkommen! Dieser Assistent richtet den MOD Player {version} auf diesem Computer ein: normal installiert oder als portable Version in einem Ordner. Ist er schon installiert, wird er aktualisiert; deine Einstellungen, die Titelliste und die Lautheitswerte bleiben erhalten.",
        "Welcome! This wizard sets up MOD Player {version} on this computer: installed normally or as a portable version in one folder. If it is already installed, it is updated; your settings, the track list and the loudness values are kept.",
    ),
    ("setup-lang-group", "Sprache (Language)", "Language"),
    (
        "setup-lang",
        "&Sprache des Installers (der MOD Player richtet sich nach Windows, umstellbar im Menü Ansicht):",
        "&Language of the setup (MOD Player follows Windows; change it in the View menu):",
    ),
    ("setup-license-group", "Lizenz", "License"),
    (
        "setup-license-hint",
        "Der MOD Player ist Open Source und steht unter der Apache-Lizenz 2.0. Du musst nichts bestätigen: Die Lizenz erlaubt dir, das Programm frei zu nutzen, und regelt, wie es weitergegeben werden darf. Nach der Installation liegen LICENSE und NOTICE im Programmordner, die Lizenzen der verwendeten Bibliotheken (darunter libopenmpt) in THIRD-PARTY-LICENSES.txt.",
        "MOD Player is open source and licensed under the Apache License 2.0. You don't need to accept anything: the license lets you use the program freely and sets the terms for passing it on. After the installation, LICENSE and NOTICE are in the program folder, the licenses of the libraries used (including libopenmpt) in THIRD-PARTY-LICENSES.txt.",
    ),
    ("setup-license-text", "&Lizenztext:", "License &text:"),
    ("setup-mode-group", "Art der Installation", "Type of installation"),
    ("setup-mode-install", "&Normal installieren (empfohlen)", "&Regular installation (recommended)"),
    (
        "setup-mode-install-hint",
        "Mit Eintrag im Startmenü, auf Wunsch Desktop-Verknüpfung und Tracker-Modulen per Doppelklick; deinstallierbar über die Windows-Einstellungen (Apps). Einstellungen, Titelliste und Lautheitswerte liegen in deinem Benutzerprofil.",
        "With a Start menu entry and, if you like, a desktop shortcut and tracker modules opening on double-click; can be uninstalled via the Windows settings (Apps). Settings, track list and loudness values are kept in your user profile.",
    ),
    ("setup-mode-portable", "&Portabel (ohne Installation)", "&Portable (no installation)"),
    (
        "setup-mode-portable-hint",
        "Alles liegt in einem Ordner, auch auf einem USB-Stick; Einstellungen, Titelliste und Lautheitswerte werden im selben Ordner gespeichert. Nichts wird in Windows eingetragen; zum Entfernen löschst du einfach den Ordner.",
        "Everything is in one folder, also on a USB stick; settings, track list and loudness values are saved in the same folder. Nothing is registered in Windows; to remove it, simply delete the folder.",
    ),
    ("setup-folder-group", "Zielordner", "Destination folder"),
    ("setup-folder", "&Ordner:", "&Folder:"),
    ("setup-browse", "&Durchsuchen …", "Bro&wse …"),
    ("setup-browse-title", "Ordner für den MOD Player wählen", "Choose the folder for MOD Player"),
    ("setup-options-group", "Optionen", "Options"),
    ("setup-desktop", "Verknüpfung auf dem D&esktop", "&Desktop shortcut"),
    ("setup-startmenu", "Eintrag im S&tartmenü", "Start &menu entry"),
    (
        "setup-assoc",
        "Als Standard-&Player für Tracker-Module eintragen (MOD, S3M, XM, IT …)",
        "Make MOD Player the default &player for tracker modules (MOD, S3M, XM, IT …)",
    ),
    (
        "setup-assoc-hint",
        "Unter „Öffnen mit“ und in den Standard-Apps von Windows steht der MOD Player in jedem Fall. Hat Windows für diese Dateien schon ein anderes Standardprogramm festgelegt, bleibt es dabei; ändern kannst du das in den Windows-Einstellungen unter Apps, Standard-Apps. Bei der Deinstallation kommt eine vorher eingetragene Zuordnung zurück.",
        "MOD Player is always listed under \"Open with\" and in the Windows default apps. If Windows already has another default program for these files, it stays; you can change that in the Windows settings under Apps, Default apps. Uninstalling brings back an association that was there before.",
    ),
    ("setup-back", "&Zurück", "&Back"),
    ("setup-next", "&Weiter", "&Next"),
    ("setup-install", "&Installieren", "&Install"),
    ("setup-cancel", "&Abbrechen", "&Cancel"),
    ("setup-progress-group", "Installation läuft", "Installing"),
    ("setup-copying", "Kopiere {name} …", "Copying {name} …"),
    ("setup-admin-wait", "Installation mit Administratorrechten läuft …", "Installing with administrator rights …"),
    ("setup-done-group", "Fertig", "Done"),
    ("setup-done", "Der MOD Player {version} wurde installiert in:\n{dir}", "MOD Player {version} was installed in:\n{dir}"),
    (
        "setup-done-portable",
        "Die portable Version des MOD Players {version} liegt in:\n{dir}\nGestartet wird sie mit ModPlayer.exe in diesem Ordner.",
        "The portable version of MOD Player {version} is in:\n{dir}\nStart it with ModPlayer.exe in that folder.",
    ),
    ("setup-start-now", "MOD Player jetzt &starten", "&Start MOD Player now"),
    ("setup-finish", "&Fertigstellen", "&Finish"),
    ("setup-cancel-question", "Installation wirklich abbrechen?", "Really cancel the setup?"),
    ("setup-cancelled", "Die Installation wurde abgebrochen.", "The setup was cancelled."),
    ("setup-error", "Die Installation ist fehlgeschlagen:\n{error}", "The installation failed:\n{error}"),
    (
        "setup-folder-empty",
        "Bitte gib einen vollständigen Zielordner an (zum Beispiel C:\\Programme\\MOD Player).",
        "Please enter a complete destination folder (for example C:\\Program Files\\MOD Player).",
    ),
    (
        "setup-folder-not-empty",
        "Der Ordner „{dir}“ ist nicht leer und enthält keinen MOD Player. Trotzdem dorthin installieren?",
        "The folder \"{dir}\" is not empty and does not contain MOD Player. Install there anyway?",
    ),
    (
        "setup-in-use",
        "Der MOD Player läuft gerade aus diesem Ordner. Bitte schließe das Programm und wähle dann OK.",
        "MOD Player is running from this folder. Please close the program and then choose OK.",
    ),
    (
        "setup-admin",
        "Für den Ordner „{dir}“ braucht die Installation Administratorrechte. Mit Administratorrechten installieren? Windows fragt danach um Bestätigung.\n\nMit „Nein“ kannst du einen anderen Ordner wählen.",
        "The folder \"{dir}\" needs administrator rights. Install with administrator rights? Windows will ask you to confirm.\n\nChoose \"No\" to pick another folder.",
    ),
    (
        "setup-admin-failed",
        "Die Installation mit Administratorrechten wurde abgelehnt oder ist fehlgeschlagen.",
        "The installation with administrator rights was refused or failed.",
    ),
    (
        "setup-damaged",
        "Die Installationsdatei ist beschädigt oder unvollständig. Bitte lade sie erneut herunter.",
        "The setup file is damaged or incomplete. Please download it again.",
    ),
    (
        "portable-note",
        "Diese Datei sorgt dafür, dass der MOD Player Einstellungen, Titelliste und Lautheitswerte in diesem Ordner speichert (settings.json, lautheit.json).\r\nZum Entfernen löschst du einfach den ganzen Ordner.\r\n",
        "This file makes MOD Player keep its settings, track list and loudness values in this folder (settings.json, lautheit.json).\r\nTo remove it, simply delete the whole folder.\r\n",
    ),
    ("file-type", "Tracker-Modul", "Tracker module"),
    (
        "app-description",
        "Barrierefreier Player für Tracker-Musik (libopenmpt)",
        "Accessible player for tracker music (libopenmpt)",
    ),
    ("uninstall-title", "MOD Player – Deinstallation", "MOD Player – Uninstall"),
    (
        "uninstall-question",
        "Den MOD Player wirklich von diesem Computer entfernen?\n{dir}",
        "Really remove MOD Player from this computer?\n{dir}",
    ),
    (
        "uninstall-settings",
        "Auch deine Einstellungen löschen (Titelliste, Lautheitswerte, Klangeinstellungen)?\n{dir}\n\nMit „Nein“ bleiben sie für eine spätere Installation erhalten. Deine Musikdateien selbst bleiben in jedem Fall erhalten.",
        "Also delete your settings (track list, loudness values, sound settings)?\n{dir}\n\nChoose \"No\" to keep them for a later installation. Your music files themselves are kept in any case.",
    ),
    ("uninstall-done", "Der MOD Player wurde entfernt.", "MOD Player was removed."),
    ("uninstall-error", "Beim Entfernen ist ein Fehler aufgetreten:\n{error}", "An error occurred while removing it:\n{error}"),
];

/// Der Text zu `key` (fehlt er, der Schlüssel selbst – ein Test verhindert das).
pub fn t(lang: Lang, key: &str) -> &'static str {
    match TEXTS.iter().find(|(k, _, _)| *k == key) {
        Some((_, de, en)) => match lang {
            Lang::De => de,
            Lang::En => en,
        },
        None => {
            debug_assert!(false, "Text fehlt: {key}");
            ""
        }
    }
}

/// Text mit Werten für `{name}`-Platzhalter.
pub fn tf(lang: Lang, key: &str, values: &[(&str, String)]) -> String {
    let mut text = t(lang, key).to_string();
    for (name, value) in values {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// Ohne Zugriffstaste (für zugängliche Namen): „&Ordner:“ → „Ordner“.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
            continue;
        }
        out.push(c);
    }
    out.trim_end_matches(':').trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mnemonic(text: &str) -> Option<char> {
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '&' {
                match chars.next() {
                    Some('&') => continue,
                    Some(m) => return Some(m.to_lowercase().next().unwrap()),
                    None => return None,
                }
            }
        }
        None
    }

    /// Was auf einer Seite gleichzeitig sichtbar ist (Seite + Knöpfe unten).
    const PAGES: &[&[&str]] = &[
        &["setup-lang", "setup-next", "setup-cancel"],
        &["setup-license-text", "setup-back", "setup-next", "setup-cancel"],
        &["setup-mode-install", "setup-mode-portable", "setup-back", "setup-next", "setup-cancel"],
        &[
            "setup-folder",
            "setup-browse",
            "setup-desktop",
            "setup-startmenu",
            "setup-assoc",
            "setup-back",
            "setup-install",
            "setup-cancel",
        ],
        &["setup-cancel"],
        &["setup-start-now", "setup-finish"],
    ];

    #[test]
    fn mnemonics_are_unique_per_page() {
        for lang in Lang::ALL {
            for page in PAGES {
                let mut seen = Vec::new();
                for key in *page {
                    let m = mnemonic(t(lang, key)).unwrap_or_else(|| panic!("{lang:?} {key}: keine Zugriffstaste"));
                    assert!(!seen.contains(&m), "{lang:?}: Zugriffstaste {m} doppelt auf der Seite {page:?}");
                    seen.push(m);
                }
            }
        }
    }

    #[test]
    fn every_key_is_once_in_the_table() {
        for (i, (key, de, en)) in TEXTS.iter().enumerate() {
            assert!(!de.is_empty() && !en.is_empty(), "{key}");
            assert!(TEXTS[i + 1..].iter().all(|(k, _, _)| k != key), "{key} doppelt");
        }
    }

    #[test]
    fn placeholders_and_plain() {
        assert_eq!(tf(Lang::De, "setup-done", &[("version", "2.7.0".into()), ("dir", "C:\\X".into())]), "Der MOD Player 2.7.0 wurde installiert in:\nC:\\X");
        assert_eq!(plain("&Ordner:"), "Ordner");
        assert_eq!(plain("Warm && leise"), "Warm & leise");
        assert_eq!(plain("License &text:"), "License text");
    }
}
