//! Pattern in Worten: jede Zeile als Satz für den Bildschirmleser, mit Note, Instrument,
//! Lautstärke und Effekt je Kanal. Die Nummern der Effekte sind die von OpenMPT
//! (soundlib/modcommand.h) und gelten für alle Formate gleich.

use crate::i18n::{en, t};
use crate::openmpt::{Cell, Module};

/// Zelle eines Kanals, leer bei einer leeren Zelle
pub fn cell(m: &Module, pattern: i32, row: i32, ch: i32) -> String {
    let raw = |c: Cell| m.cell_value(pattern, row, ch, c);
    let mut parts = Vec::new();
    match raw(Cell::Note) {
        0 => {}
        255 => parts.push(t("Note aus").to_string()),
        254 => parts.push(t("Note abgeschnitten").to_string()),
        253 => parts.push(t("Note ausblenden").to_string()),
        n if n <= 128 => parts.push(note_name(n, &m.cell_text(pattern, row, ch, Cell::Note))),
        _ => parts.push(m.cell_text(pattern, row, ch, Cell::Note)),
    }
    match raw(Cell::Instrument) {
        0 => {}
        n => parts.push(tf!("Instrument {}", n)),
    }
    if let Some(name) = volume_name(raw(Cell::VolumeEffect)) {
        parts.push(format!("{} {}", t(name), raw(Cell::Volume)));
    }
    let (effect, param) = (raw(Cell::Effect), raw(Cell::Parameter));
    if effect != 0 {
        // Der Name und dahinter die Schreibweise des Trackers, zum Beispiel „Vibrato 44F“
        let code = format!("{}{param:02X}", m.cell_text(pattern, row, ch, Cell::Effect).trim_matches('.'));
        parts.push(format!("{} {code}", t(effect_name(effect, param))));
    }
    parts.join(", ")
}

/// Ganze Zeile: alle Kanäle, in denen etwas steht, oder nur ein Kanal
pub fn row(m: &Module, pattern: i32, row: i32, only: Option<i32>) -> String {
    let text = match only {
        Some(ch) => cell(m, pattern, row, ch),
        None => (0..m.channels())
            .filter_map(|ch| Some(cell(m, pattern, row, ch)).filter(|c| !c.is_empty()).map(|c| format!("{}: {c}", tf!("Kanal {}", ch + 1))))
            .collect::<Vec<_>>()
            .join("; "),
    };
    format!("{row}: {}", if text.is_empty() { t("leer") } else { &text })
}

/// Notenname; die Oktave steht am Ende der Schreibweise von libopenmpt („C-5“)
fn note_name(n: u8, text: &str) -> String {
    const DE: [&str; 12] = ["C", "Cis", "D", "Dis", "E", "F", "Fis", "G", "Gis", "A", "B", "H"];
    const EN: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let names = if en() { &EN } else { &DE };
    let octave = text.trim().chars().last().filter(char::is_ascii_digit);
    format!("{}{}", names[(n as usize - 1) % 12], octave.map(String::from).unwrap_or_default())
}

fn volume_name(command: u8) -> Option<&'static str> {
    Some(match command {
        0 => return None,
        1 => tl!("Lautstärke"),
        2 => tl!("Panorama"),
        3 => tl!("lauter werden"),
        4 => tl!("leiser werden"),
        5 => tl!("etwas lauter"),
        6 => tl!("etwas leiser"),
        7 => tl!("Vibrato-Tempo"),
        8 => tl!("Vibrato-Tiefe"),
        9 => tl!("Panorama nach links"),
        10 => tl!("Panorama nach rechts"),
        11 => tl!("Gleiten zur Note"),
        12 => tl!("Tonhöhe aufwärts"),
        13 => tl!("Tonhöhe abwärts"),
        15 => tl!("Sample-Versatz"),
        _ => tl!("Lautstärkebefehl"),
    })
}

fn effect_name(command: u8, param: u8) -> &'static str {
    match command {
        1 => tl!("Arpeggio"),
        2 => tl!("Tonhöhe aufwärts"),
        3 => tl!("Tonhöhe abwärts"),
        4 => tl!("Gleiten zur Note"),
        5 => tl!("Vibrato"),
        6 => tl!("Gleiten zur Note mit Lautstärkeverlauf"),
        7 => tl!("Vibrato mit Lautstärkeverlauf"),
        8 => tl!("Tremolo"),
        9 => tl!("Panorama"),
        10 | 44 => tl!("Sample-Versatz"),
        11 | 49 => tl!("Lautstärkeverlauf"),
        12 => tl!("Sprung zu Abschnitt"),
        13 | 46 => tl!("Lautstärke"),
        14 => tl!("Pattern beenden"),
        15 => tl!("Note wiederholen"),
        16 => tl!("Geschwindigkeit"),
        17 => tl!("Tempo"),
        18 => tl!("Tremor"),
        19 => match param >> 4 {
            0 => tl!("Amiga-Filter"),
            1 => tl!("Tonhöhe etwas aufwärts"),
            2 => tl!("Tonhöhe etwas abwärts"),
            3 => tl!("Gleiten in Halbtönen"),
            4 => tl!("Vibrato-Form"),
            5 => tl!("Feinstimmung"),
            6 => tl!("Pattern-Schleife"),
            7 => tl!("Tremolo-Form"),
            8 => tl!("Panorama"),
            9 => tl!("Note wiederholen"),
            10 => tl!("etwas lauter"),
            11 => tl!("etwas leiser"),
            12 => tl!("Note kürzen"),
            13 => tl!("Note verzögern"),
            14 => tl!("Pattern verzögern"),
            _ => tl!("Sample umkehren"),
        },
        20 => match param >> 4 {
            1 => tl!("Gleiten in Halbtönen"),
            2 => tl!("Feinstimmung"),
            3 => tl!("Vibrato-Form"),
            4 => tl!("Tremolo-Form"),
            5 => tl!("Panbrello-Form"),
            6 | 14 => tl!("Pattern verzögern"),
            8 => tl!("Panorama"),
            10 => tl!("Sample-Versatz"),
            11 => tl!("Pattern-Schleife"),
            12 => tl!("Note kürzen"),
            13 => tl!("Note verzögern"),
            _ => tl!("Sonderbefehl"),
        },
        21 => tl!("Kanallautstärke"),
        22 => tl!("Kanallautstärke verändern"),
        23 => tl!("Gesamtlautstärke"),
        24 => tl!("Gesamtlautstärke verändern"),
        25 => tl!("Note aus"),
        26 => tl!("Feines Vibrato"),
        27 => tl!("Panbrello"),
        28 => tl!("Tonhöhe sehr fein"),
        29 => tl!("Panorama verändern"),
        30 => tl!("Hüllkurvenposition"),
        31 | 32 => tl!("MIDI-Befehl"),
        33 => tl!("Verzögern und kürzen"),
        34 => tl!("Zusatzwert"),
        35 | 36 => tl!("Feinstimmung"),
        38 | 40 => tl!("Noten aufwärts"),
        39 | 41 => tl!("Noten abwärts"),
        42 | 45 => tl!("Sample umkehren"),
        43 => tl!("Echo"),
        50 | 52 => tl!("Tonhöhe aufwärts"),
        51 | 53 => tl!("Tonhöhe abwärts"),
        54 | 55 => tl!("Gleiten zur Note"),
        56 | 57 => tl!("leiser werden"),
        _ => tl!("Effekt"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openmpt::tests::test_mod;

    /// Pattern 0 des Testmoduls beginnt bei Byte 1084; je Zeile vier Zellen zu vier Bytes
    fn with_cells(cells: &[(usize, usize, [u8; 4])]) -> Module {
        let mut d = test_mod(&[0]);
        for (row, ch, c) in cells {
            let at = 1084 + (row * 4 + ch) * 4;
            d[at..at + 4].copy_from_slice(c);
        }
        Module::load(&d, true).unwrap()
    }

    #[test]
    fn rows_are_spoken() {
        let m = with_cells(&[
            (1, 0, [0x01, 0x94, 0x14, 0x4F]), // Cis, Instrument 1, Vibrato 4F
            (2, 2, [0, 0, 0x0F, 0x03]),
            (3, 3, [0, 0, 0x0A, 0x04]),
            (4, 1, [0, 0, 0x0E, 0xC3]),
            (5, 1, [0, 0, 0x0D, 0x00]),
        ]);
        let r = |i| row(&m, 0, i, None);
        // Kanal 1 spielt ein C, Kanal 2 eines eine Oktave höher
        let first = r(0);
        assert!(first.starts_with("0: Kanal 1: C") && first.contains("; Kanal 2: C") && first.contains("Instrument 1"), "{first}");
        assert!(r(1).starts_with("1: Kanal 1: Cis") && r(1).ends_with(", Instrument 1, Vibrato 44F"), "{}", r(1));
        assert_eq!(r(2), "2: Kanal 3: Geschwindigkeit F03");
        assert_eq!(r(3), "3: Kanal 4: Lautstärkeverlauf A04");
        assert_eq!(r(4), "4: Kanal 2: Note kürzen EC3");
        assert_eq!(r(5), "5: Kanal 2: Pattern beenden D00");
        assert_eq!(r(6), "6: leer");
        assert_eq!(row(&m, 0, 1, Some(1)), "1: leer");
        assert_eq!(row(&m, 0, 2, Some(2)), "2: Geschwindigkeit F03");
    }
}
