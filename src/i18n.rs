//! Oberflächensprache: Deutsch (Ausgangssprache im Quelltext) oder Englisch.
//!
//! * `t("deutscher Text")` liefert bei Englisch die Übersetzung aus der Tabelle, sonst den
//!   deutschen Text. Fehlt eine Übersetzung, kommt ebenfalls das Deutsche zurück.
//! * `tf!("Datei {} geladen", name)` übersetzt die Vorlage und setzt die Werte der Reihe nach
//!   für die `{}` ein. Formatangaben wie `{:.1}` gibt es in der Vorlage nicht; solche Werte
//!   formatiert der Aufrufer vorher mit `format!`.
//! * `tl!("Text")` markiert einen übersetzbaren Text in Konstanten und Feldern. Der Text bleibt
//!   unverändert; übersetzt wird erst dort, wo er angezeigt wird (`t(wert)`).
//! * Ein Test prüft, dass jeder dieser Texte im Quelltext eine Übersetzung hat.
//!
//! Die Tabelle liegt in `src/i18n/t_ui.rs`. Diese Datei entspricht `i18n.rs` in MIDI Studio.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

mod t_scan;
mod t_ui;
mod t_update;

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_english(on: bool) {
    LANG.store(on as u8, Ordering::Relaxed);
}

pub fn en() -> bool {
    LANG.load(Ordering::Relaxed) != 0
}

/// Windows-Anzeigesprache ist Deutsch?
fn windows_is_german() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // Hauptsprache = untere 10 Bit; Deutsch = 0x07
    unsafe { GetUserDefaultUILanguage() & 0x3FF == 0x07 }
}

/// Setzt die Sprache aus der Einstellung: "" folgt Windows, "de" Deutsch, "en" Englisch.
pub fn apply_setting(language: &str) {
    set_english(match language {
        "de" => false,
        "en" => true,
        _ => !windows_is_german(),
    });
}

/// Paare (deutsch, englisch), zusammengefasst aus den Dateien in `src/i18n/`
const TABLES: &[&[(&str, &str)]] = &[t_ui::PAIRS, t_scan::PAIRS, t_update::PAIRS];

fn map() -> &'static HashMap<&'static str, &'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| TABLES.iter().flat_map(|t| t.iter().copied()).collect())
}

/// Übersetzt einen deutschen Text; ohne Eintrag bleibt er deutsch.
pub fn t(de: &'static str) -> &'static str {
    if !en() {
        return de;
    }
    map().get(de).copied().unwrap_or(de)
}

/// Setzt die Werte der Reihe nach für die `{}` der Vorlage ein.
pub fn fill(template: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut it = args.iter();
    let mut rest = template;
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        if let Some(a) = it.next() {
            out.push_str(a);
        }
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

/// Dezimalzahl für die Anzeige: Komma im Deutschen, Punkt im Englischen
pub fn dec(s: String) -> String {
    if en() {
        s
    } else {
        s.replace('.', ",")
    }
}

/// Text mit Werten: `tf!("Datei {} geladen", name)`
#[macro_export]
macro_rules! tf {
    ($t:literal $(, $a:expr)* $(,)?) => {
        $crate::i18n::fill($crate::i18n::t($t), &[$(::std::string::ToString::to_string(&$a)),*])
    };
}

/// Markiert einen übersetzbaren Text in Konstanten und Feldern (liefert den Text selbst)
#[macro_export]
macro_rules! tl {
    ($t:literal) => {
        $t
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// Liest ein Rust-Zeichenkettenliteral; `s` beginnt nach dem öffnenden Anführungszeichen.
    fn literal(s: &str) -> Option<String> {
        let mut out = String::new();
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            match c {
                '"' => return Some(out),
                '\\' => match it.next()? {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '0' => out.push('\0'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    'u' => {
                        it.next()?; // {
                        let mut hex = String::new();
                        for h in it.by_ref() {
                            if h == '}' {
                                break;
                            }
                            hex.push(h);
                        }
                        out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    }
                    '\n' | '\r' => {
                        while it.peek().is_some_and(|c| c.is_whitespace()) {
                            it.next();
                        }
                    }
                    _ => return None,
                },
                c => out.push(c),
            }
        }
        None
    }

    fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// Alle Texte in `t("…")`, `tf!("…"` und `tl!("…")` des Quelltexts
    fn used_texts() -> Vec<(String, String)> {
        let mut files = Vec::new();
        rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut found = Vec::new();
        for f in files {
            if f.file_name().is_some_and(|n| n == "i18n.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap();
            for marker in ["t(", "tf!(", "tl!("] {
                let mut from = 0;
                while let Some(i) = text[from..].find(marker) {
                    let at = from + i;
                    from = at + marker.len();
                    let prev = text[..at].chars().next_back().unwrap_or(' ');
                    if prev.is_alphanumeric() || prev == '_' || prev == '.' || prev == '!' {
                        continue;
                    }
                    let rest = text[from..].trim_start();
                    let Some(body) = rest.strip_prefix('"') else { continue };
                    if let Some(lit) = literal(body) {
                        found.push((lit, f.display().to_string()));
                    }
                }
            }
        }
        found
    }

    #[test]
    fn every_text_has_a_translation() {
        let m = map();
        let used = used_texts();
        assert!(used.len() > 100, "zu wenige Texte gefunden: {}", used.len());
        let missing: Vec<String> =
            used.iter().filter(|(t, _)| !m.contains_key(t.as_str())).map(|(t, f)| format!("{t:?} in {f}")).collect();
        assert!(missing.is_empty(), "Übersetzung fehlt:\n{}", missing.join("\n"));
    }

    #[test]
    fn no_conflicting_duplicates() {
        let mut seen: HashMap<&str, &str> = HashMap::new();
        for (de, en) in TABLES.iter().flat_map(|t| t.iter()) {
            if let Some(prev) = seen.insert(de, en) {
                assert_eq!(prev, *en, "widersprüchliche Übersetzungen für {de:?}");
            }
        }
    }

    #[test]
    fn placeholders_match() {
        for (de, en) in TABLES.iter().flat_map(|t| t.iter()) {
            assert_eq!(de.matches("{}").count(), en.matches("{}").count(), "Platzhalter ungleich: {de:?}");
            let (a, b) = (de.matches('&').count(), en.matches('&').count());
            assert!(b <= a.max(1), "zu viele Zugriffstasten: {en:?}");
            if de.contains('&') && !de.contains("&&") {
                assert!(en.contains('&'), "Zugriffstaste fehlt: {en:?}");
            }
        }
    }

    #[test]
    fn fill_replaces_in_order() {
        assert_eq!(fill("a {} b {}", &["1".into(), "2".into()]), "a 1 b 2");
        assert_eq!(fill("{}", &["{}".into()]), "{}");
    }
}
