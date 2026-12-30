//! Oberfläche aus nativen Windows-Steuerelementen (wxWidgets über wxDragon).
//!
//! Grundsätze für Barrierefreiheit:
//! * Jedes Bedienelement hat eine sichtbare Beschriftung mit Zugriffstaste (Alt+Buchstabe).
//!   Windows meldet diese Beschriftung auch als Namen an Bildschirmleser.
//! * Alles ist per Tastatur erreichbar; die Menüs nennen ihre Tastenkürzel.
//! * Zustandsänderungen ohne Fokuswechsel (Pause, neuer Titel, Lautstärke …) werden angesagt.
//! * Farben kommen aus dem System, damit Hochkontrast und dunkles Design funktionieren.
//! * Die Pattern- und Pegelanzeige ist reine Dekoration und nicht fokussierbar.

use crate::a11y;
use crate::audio::{lock, Shared};
use crate::i18n::{dec, en, t};
use crate::ipc;
use crate::media;
use crate::openmpt;
use crate::player::{fmt_time, speak_time, AddResult, Check, Entry, Player, Prev};
use crate::playlist;
use crate::playtree::{self, Sel};
use crate::settings::{Profile, RepeatMode, Settings};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use wxdragon::accessible::{AccObjectType, AccRole, Accessible};
use wxdragon::prelude::*;

// ---------- Befehls-IDs ----------

const ID_ADD_FILES: i32 = 6001;
const ID_ADD_FOLDER: i32 = 6002;
const ID_PLAY_SELECTED: i32 = 6003;
const ID_REMOVE: i32 = 6004;
const ID_REVEAL: i32 = 6005;
const ID_CLEAR: i32 = 6006;
const ID_IMPORT: i32 = 6007;
const ID_EXPORT: i32 = 6008;
const ID_REFRESH: i32 = 6009;
const ID_FAVORITE: i32 = 6019;
const ID_QUEUE: i32 = 6040;
const ID_QUEUE_CLEAR: i32 = 6041;
const ID_SAVE_AUDIO: i32 = 6042;
/// Bericht nach einem Export mit Fehlern (`App::export_report`) zeigen
const ID_EXPORT_REPORT: i32 = 6043;
/// Eine ins Fenster gezogene Wiedergabeliste (`App::dropped_list`) einlesen
const ID_DROPPED_LIST: i32 = 6018;

const ID_PLAY_PAUSE: i32 = 6010;
const ID_STOP: i32 = 6011;
const ID_NEXT: i32 = 6012;
const ID_PREV: i32 = 6013;
const ID_FORWARD: i32 = 6014;
const ID_BACKWARD: i32 = 6015;
const ID_GOTO: i32 = 6016;
const ID_SAY_STATUS: i32 = 6017;
const ID_REPEAT_OFF: i32 = 6020;
const ID_REPEAT_ALL: i32 = 6021;
const ID_REPEAT_ONE: i32 = 6022;
const ID_REPEAT_CYCLE: i32 = 6023;
const ID_SHUFFLE: i32 = 6024;
const ID_VOL_UP: i32 = 6030;
const ID_VOL_DOWN: i32 = 6031;
const ID_MUTE: i32 = 6032;
const ID_RESUME: i32 = 6033;
const ID_SUBSONG_PICK: i32 = 6034;
const ID_SUBSONG_NEXT: i32 = 6035;
const ID_SUBSONG_PREV: i32 = 6036;
const ID_SUBSONGS_ALL: i32 = 6037;
const ID_MEDIA_KEYS: i32 = 6038;

const ID_INTERP: i32 = 6100;
const ID_STEREO: i32 = 6120;
const ID_AMIGA: i32 = 6140;
const ID_INTERP_MOD: i32 = 6150;
const ID_STEREO_MOD: i32 = 6160;
const ID_SOUND_DIALOG: i32 = 6170;
const ID_PROFILE_VIDEO: i32 = 6171;
const ID_PROFILE_ORIGINAL: i32 = 6172;
const ID_PROFILE_CUSTOM: i32 = 6173;
const ID_NORMALIZE: i32 = 6174;
const ID_CROSSFEED: i32 = 6175;
const ID_CHANNELS: i32 = 6176;
const ID_DEVICE: i32 = 6177;

const ID_FOCUS_LIST: i32 = 6200;
const ID_FOCUS_SEARCH: i32 = 6201;
const ID_FOCUS_INFO: i32 = 6202;
const ID_SHOW_CURRENT: i32 = 6203;
const ID_VIEW_PATTERN: i32 = 6204;
const ID_TREE_FULL_PATHS: i32 = 6205;
const ID_ONLY_FAVORITES: i32 = 6206;
const ID_READ_PATTERN: i32 = 6207;
/// Sprache der Oberfläche (Reihenfolge wie `LANGUAGES`)
const ID_LANGUAGE: i32 = 6210;
// Sortieren im Kontextmenü der Titelliste (Reihenfolge wie `SORTS`)
const ID_SORT_NAME: i32 = 6050;
const ID_SORT_FORMAT: i32 = 6055;
const ID_SORT_ASC: i32 = 6056;
const ID_SORT_DESC: i32 = 6057;
const ID_SORT_ALL: i32 = 6058;

const ID_HELP_KEYS: i32 = 6300;
const ID_UPDATE: i32 = 6301;
const ID_UPDATE_AUTO: i32 = 6302;
const ID_UPDATE_RESULT: i32 = 6303;

/// MSAA: EVENT_OBJECT_VALUECHANGE
const EVENT_OBJECT_VALUECHANGE: u32 = 0x800E;

const INTERPOLATION: [(i32, &str); 5] = [
    (0, tl!("&Standard (libopenmpt, sehr sauber)")),
    (8, tl!("Sinc mit &8 Stützstellen")),
    (4, tl!("&Kubisch")),
    (2, tl!("&Linear")),
    (1, tl!("Kei&ne (knackig wie alte Tracker)")),
];
const STEREO: [(i32, &str); 7] = [
    (0, tl!("&Mono (0 %)")),
    (25, "&25 %"),
    (50, "&50 %"),
    (75, "&75 %"),
    (100, tl!("&Original (100 %)")),
    (150, tl!("&Breiter (150 %)")),
    (200, tl!("&Sehr breit (200 %)")),
];
/// Sortierungen im Kontextmenü der Titelliste (IDs ab `ID_SORT_NAME`): Name in den
/// Einstellungen, Menüeintrag, Wort für die Ansage
const SORTS: [(&str, &str, &str); 6] = [
    ("name", tl!("Nach &Name"), tl!("nach Name")),
    ("title", tl!("Nach &Titel aus der Datei"), tl!("nach Titel")),
    ("date", tl!("Nach &Datum"), tl!("nach Datum")),
    ("duration", tl!("Nach Da&uer"), tl!("nach Dauer")),
    ("size", tl!("Nach &Größe"), tl!("nach Größe")),
    ("format", tl!("Nach &Format"), tl!("nach Format")),
];
const AMIGA: [(&str, &str); 5] = [
    ("off", tl!("&Aus")),
    ("auto", tl!("Au&tomatisch")),
    ("a500", "Amiga &500"),
    ("a1200", "Amiga &1200"),
    ("unfiltered", tl!("&Ungefiltert")),
];

/// Oberflächensprachen: Wert in den Einstellungen und Name (Namen bleiben unübersetzt)
const LANGUAGES: [(&str, &str); 3] = [("", tl!("Wie &Windows")), ("de", "&Deutsch"), ("en", "&English")];

const HELP_TEXT_EN: &str = "Playback
Ctrl+P: play or pause (also Space in the track list)
Ctrl+S: stop
Ctrl+F: next track
Ctrl+B: previous track
Ctrl+Shift+F: 10 seconds forward
Ctrl+Shift+B: 10 seconds back
Ctrl+G: go to position
Ctrl+Shift+I: what is playing? (announces title and position)
Ctrl+T: change repeat mode (off, whole list, current track)
Ctrl+H: shuffle on or off
F9 and F8: louder and quieter
F7: mute
Ctrl+U: choose a subsong; Ctrl+N and Ctrl+Shift+N: next and previous subsong. Some modules contain several pieces.
Ctrl+M: mute channels or hear them alone (in the list: M mute, S solo)
At the next start the player offers the last track at the last position, paused; Ctrl+P continues. The Playback menu has a switch for it.
Media keys, remote controls and the buttons of Bluetooth headphones also work while another window is active: play, pause, stop, next and previous track. The Playback menu has a switch for it.

Track list
The list is a tree: every added folder and every ZIP archive is a folder of its own at the top, with its subfolders and tracks below. Files added one by one are directly at the top.
Folders are labelled with their name only; View, Show Full Folder Paths in the Tree shows the full paths.
Right and left arrow: expand and collapse folders, asterisk on the numeric keypad: expand all
Enter: play the track, on a folder its first track
Del: remove the track from the list, on a folder all its tracks after a question (the files are kept)
Ctrl+D: make the track a favourite or take it back, Ctrl+Shift+D: show and play favourites only
Ctrl+Shift+P: play next. The track goes to the end of the queue; press again to take it out. After the queue the list continues where it was.
F5: refresh the list. Tracks whose file is currently missing (for example on a USB stick) are hidden and stay saved; F5 shows them again as soon as they are back.
Context menu key or Shift+F10: more actions
Help menu: check GitHub for a new version, optionally at every start

Jumping
Ctrl+L: track list
Ctrl+E: search (Escape clears the search, down arrow jumps to the list)
Ctrl+I: track information
Ctrl+J: show the current track in the list
Ctrl+R: read the pattern row by row, with note, instrument, volume and effect of each channel. Left and right arrow change the channel, Ctrl+Page Up and Ctrl+Page Down the section, Enter plays from this row.
Alt+underlined letter: to the control with that label

Position and volume sliders
Arrow keys: 5 seconds or 5 percent
Page up and page down: 30 seconds or 20 percent
Home and End: start and end

Files
Ctrl+O: add files
Ctrl+Shift+O: add a folder
Files and folders can also be dropped onto the window.
Ctrl+Shift+S: save as audio (WAV, FLAC or MP3): the selected track, a whole folder, the favourites or the whole list. Saving goes on in the background; choose the command again to see the progress or to cancel.
File menu: import and export the track list (M3U8, also reads M3U of other players). The export contains all tracks, including hidden ones. A playlist dropped onto the window is imported as well.

Sound
Ctrl+K: sound settings (equalizer, reverb, loudness levelling, tempo, pitch)
In the Sound menu, Profile: “Like in the Video” or “Original”.
Amiga MODs have their own values for stereo width and interpolation (Sound menu, MOD Files).

Sound menu, Output Device: play through a particular device instead of the Windows default. If it is missing, the default device steps in until it is back.
The language can be changed in the View menu.
The status bar shows title and position (in NVDA read it with NVDA+End).";

const HELP_TEXT: &str = "Wiedergabe
Strg+P: Abspielen oder Pause (in der Titelliste auch Leertaste)
Strg+S: Stopp
Strg+F: Nächster Titel
Strg+B: Vorheriger Titel
Strg+Umschalt+F: 10 Sekunden vorspulen
Strg+Umschalt+B: 10 Sekunden zurückspulen
Strg+G: Gehe zu Position
Strg+Umschalt+I: Was läuft gerade? (Titel und Position ansagen)
Strg+T: Wiederholung umschalten (aus, ganze Liste, aktueller Titel)
Strg+H: Zufällige Reihenfolge ein oder aus
F9 und F8: Lauter und leiser
F7: Stumm
Strg+U: Unterlied wählen; Strg+N und Strg+Umschalt+N: nächstes und voriges Unterlied. Manche Module enthalten mehrere Stücke.
Strg+M: Kanäle stummschalten oder einzeln hören (in der Liste: M stumm, S solo)
Beim nächsten Start steht der letzte Titel an der letzten Stelle bereit, angehalten; Strg+P spielt weiter. Abschaltbar im Menü Wiedergabe.
Medientasten, Fernbedienungen und die Tasten von Bluetooth-Kopfhörern wirken auch, wenn ein anderes Fenster aktiv ist: Abspielen, Pause, Stopp, nächster und voriger Titel. Abschaltbar im Menü Wiedergabe.

Titelliste
Die Liste ist ein Baum: Jeder hinzugefügte Ordner und jedes ZIP-Archiv ist ein eigener Ordner ganz oben, darunter seine Unterordner und Titel. Einzeln hinzugefügte Dateien stehen direkt ganz oben.
Ordner heißen nur wie ihr Ordner; volle Pfade zeigt auf Wunsch Ansicht, Volle Ordnerpfade im Baum anzeigen.
Pfeil rechts und links: Ordner auf- und zuklappen, Stern auf dem Ziffernblock: alle aufklappen
Eingabetaste: Titel abspielen, auf einem Ordner seinen ersten Titel
Entf: Titel aus der Liste entfernen, auf einem Ordner alle Titel darin nach Rückfrage (die Dateien bleiben erhalten)
Strg+D: Titel zum Favoriten machen oder zurücknehmen, Strg+Umschalt+D: nur Favoriten zeigen und spielen
Strg+Umschalt+P: Als Nächstes spielen. Der Titel kommt ans Ende der Warteschlange; noch einmal nimmt ihn heraus. Danach geht es in der Liste dort weiter, wo sie war.
F5: Liste aktualisieren. Titel, deren Datei gerade fehlt (zum Beispiel auf einem USB-Stick), sind ausgeblendet und bleiben gespeichert; F5 zeigt sie wieder, sobald sie da sind.
Kontextmenütaste oder Umschalt+F10: weitere Aktionen
Menü Hilfe: auf GitHub nach einer neuen Version suchen, auf Wunsch auch bei jedem Start

Springen
Strg+L: Titelliste
Strg+E: Suchen (Escape leert die Suche, Pfeil runter springt in die Liste)
Strg+I: Informationen zum Titel
Strg+J: Aktuellen Titel in der Liste zeigen
Strg+R: Pattern Zeile für Zeile lesen, mit Note, Instrument, Lautstärke und Effekt je Kanal. Pfeil links und rechts wechseln den Kanal, Strg+Bild auf und Strg+Bild ab den Abschnitt, die Eingabetaste spielt ab dieser Zeile.
Alt+unterstrichener Buchstabe: zum beschrifteten Bedienelement

Positions- und Lautstärkeregler
Pfeiltasten: 5 Sekunden oder 5 Prozent
Bild auf und Bild ab: 30 Sekunden oder 20 Prozent
Pos1 und Ende: Anfang und Ende

Dateien
Strg+O: Dateien hinzufügen
Strg+Umschalt+O: Ordner hinzufügen
Dateien und Ordner können auch ins Fenster gezogen werden.
Strg+Umschalt+S: Als Audio speichern (WAV, FLAC oder MP3): den ausgewählten Titel, einen ganzen Ordner, die Favoriten oder die ganze Liste. Das Speichern läuft im Hintergrund weiter; derselbe Befehl zeigt dann den Fortschritt und lässt es abbrechen.
Menü Datei: Titelliste importieren und exportieren (M3U8, liest auch M3U anderer Player). Der Export enthält alle Titel, auch die ausgeblendeten. Eine ins Fenster gezogene Wiedergabeliste wird ebenso importiert.

Klang
Strg+K: Klangeinstellungen (Equalizer, Hall, Lautstärkeausgleich, Tempo, Tonhöhe)
Im Menü Klang, Profil: „Wie im Video“ oder „Original“.
Amiga-MODs haben eigene Werte für Stereobreite und Interpolation (Menü Klang, MOD-Dateien).

Menü Klang, Ausgabegerät: über ein bestimmtes Gerät statt über das Standardgerät von Windows spielen. Fehlt es, springt das Standardgerät ein, bis es wieder da ist.
Die Sprache lässt sich im Menü Ansicht umstellen.
Die Statusleiste nennt Titel und Position (in NVDA mit NVDA+Ende vorlesen).";

mod exporter;
mod extras;
mod pattern;
mod updates;

type AppRc = Rc<RefCell<App>>;

#[derive(Clone, Copy)]
struct Widgets {
    frame: Frame,
    panel: Panel,
    headline: StaticText,
    subline: StaticText,
    techline: StaticText,
    vu: Panel,
    play_btn: Button,
    pos_slider: Slider,
    time_label: StaticText,
    vol_slider: Slider,
    search: TextCtrl,
    tree: TreeCtrl,
    info: TextCtrl,
    pattern: Panel,
    status: StatusBar,
}

struct Menus {
    repeat: [MenuItem; 3],
    shuffle: MenuItem,
    mute: MenuItem,
    interp: Vec<MenuItem>,
    stereo: Vec<MenuItem>,
    interp_mod: Vec<MenuItem>,
    stereo_mod: Vec<MenuItem>,
    amiga: Vec<MenuItem>,
    pattern: MenuItem,
    /// Ansicht: volle Ordnerpfade im Baum
    full_paths: MenuItem,
    profile: [MenuItem; 3],
    normalize: MenuItem,
    crossfeed: MenuItem,
    resume: MenuItem,
    subsongs_all: MenuItem,
    only_favorites: MenuItem,
    media_keys: MenuItem,
    update_check: MenuItem,
}

struct App {
    w: Widgets,
    m: Menus,
    p: Player,
    hwnd: *mut c_void,
    /// Sichtbare Titel (ohne fehlende und ohne die, die die Suche ausblendet), Indizes in
    /// `p.entries`. Die Liste ist ein Baum (playtree.rs): Ordner und ZIP-Archive als Knoten,
    /// darunter die Titel; `p.entries` steht immer in Baumreihenfolge (`Player::regroup`).
    view: Vec<usize>,
    ptree: playtree::TreeView,
    filter: String,
    /// Ins Fenster gezogene Wiedergabeliste, wird nach dem Ziehen eingelesen
    dropped_list: Option<PathBuf>,
    search_changed: Option<Instant>,
    ipc_rx: Receiver<Vec<PathBuf>>,
    /// Zuletzt angezeigte (Position, Dauer) in ganzen Sekunden
    shown: (i64, i64),
    pos_max: i32,
    play_label: Option<bool>,
    title: String,
    status_fields: [String; 3],
    message: Option<(String, Instant)>,
    vu: Rc<RefCell<Vec<f32>>>,
    pattern_key: Option<(i32, i32)>,
    /// Anzeige der Lautheit im offenen Dialog „Klangeinstellungen“
    sound_info: Option<StaticText>,
    sound_info_text: String,
    timer: Option<Timer<Frame>>,
    /// Beim Start bereitgestellter Titel, noch nicht angesagt
    resumed: Option<(usize, Instant)>,
    /// Laufende Suchen in Ordnern; `true`: das Gefundene danach gleich spielen
    searches: std::collections::VecDeque<(crate::scan::Search, bool)>,
    /// Wann wieder angesagt wird, wie weit die Suche ist
    search_next: Instant,
    /// Ansage zur Suche, die noch auf einen ruhigen Moment wartet
    later: a11y::Later,
    /// Laufender Export und danach sein Fehlerbericht
    export: Option<exporter::ExportRun>,
    export_report: Option<String>,
    /// Mediensteuerung von Windows und was ihr zuletzt gemeldet wurde
    media: Option<media::Media>,
    media_status: media::Status,
    media_title: (String, String),
    media_time: Option<(Instant, f64)>,
    /// Letzte Medientaste: Befehl, ob sie im eigenen Fenster ankam, Zeit
    media_echo: media::Echo,
    update: Option<crate::update::Check>,
}

fn with<R>(rc: &AppRc, f: impl FnOnce(&mut App) -> R) -> Option<R> {
    // Ereignisse, die während einer eigenen Änderung synchron eintreffen, werden übergangen.
    rc.try_borrow_mut().ok().map(|mut a| f(&mut a))
}

/// `&` ist in Beschriftungen das Zeichen für Zugriffstasten.
fn esc(s: &str) -> String {
    s.replace('&', "&&")
}

fn plain(label: &str) -> String {
    label.replace('&', "")
}

fn mix(a: Colour, b: Colour, t: f32) -> Colour {
    let l = |x: u8, y: u8| (x as f32 * t + y as f32 * (1.0 - t)).round().clamp(0.0, 255.0) as u8;
    Colour::new(l(a.r, b.r), l(a.g, b.g), l(a.b, b.b), 255)
}

fn mono_font(points: i32) -> Option<Font> {
    Font::builder()
        .with_family(FontFamily::Teletype)
        .with_face_name("Consolas")
        .with_point_size(points)
        .build()
}

fn item(menu: &Menu, id: i32, label: &str, help: &str) {
    let _ = menu.append(id, label, help, ItemKind::Normal);
}

fn checkable(menu: &Menu, id: i32, label: &str, help: &str, kind: ItemKind) -> MenuItem {
    menu.append(id, label, help, kind).expect("Menüeintrag konnte nicht angelegt werden")
}

/// Untermenü „Sortieren“ des Kontextmenüs; die zuletzt gewählte Sortierung und Richtung haben
/// ein Häkchen. Jeder Eintrag sortiert sofort.
fn sort_menu(by: &str, desc: bool) -> Menu {
    let m = Menu::builder().build();
    for (k, (code, label, _)) in SORTS.iter().enumerate() {
        checkable(&m, ID_SORT_NAME + k as i32, t(label), "", ItemKind::Radio).check(*code == by);
    }
    m.append_separator();
    checkable(&m, ID_SORT_ASC, t("&Aufsteigend"), "", ItemKind::Radio).check(!desc);
    checkable(&m, ID_SORT_DESC, t("A&bsteigend"), "", ItemKind::Radio).check(desc);
    m.append_separator();
    item(&m, ID_SORT_ALL, t("Ganze &Liste sortieren"), "");
    m
}

fn build_menus(frame: &Frame, language: &str) -> Menus {
    let file = Menu::builder().build();
    item(&file, ID_ADD_FILES, t("&Dateien hinzufügen …\tCtrl+O"), t("Moduldateien zur Titelliste hinzufügen"));
    item(&file, ID_ADD_FOLDER, t("&Ordner hinzufügen …\tCtrl+Shift+O"), t("Einen Ordner samt Unterordnern hinzufügen"));
    file.append_separator();
    item(&file, ID_PLAY_SELECTED, t("Ausgewählten Titel &abspielen"), t("Auch mit der Eingabetaste in der Titelliste"));
    item(&file, ID_QUEUE, t("Als &Nächstes spielen\tCtrl+Shift+P"), t("Stellt den ausgewählten Titel in die Warteschlange oder nimmt ihn heraus"));
    item(&file, ID_QUEUE_CLEAR, t("&Warteschlange leeren"), t("Nimmt alle Titel aus der Warteschlange; sie bleiben in der Liste"));
    item(&file, ID_FAVORITE, t("Fa&vorit an oder aus\tCtrl+D"), t("Macht den ausgewählten Titel zum Favoriten oder nimmt das zurück"));
    item(&file, ID_SAVE_AUDIO, t("Als Audio &speichern …\tCtrl+Shift+S"), t("Speichert Titel oder ganze Ordner als WAV, FLAC oder MP3"));
    item(&file, ID_REMOVE, t("Ausgewählte Titel ent&fernen"), t("Auch mit Entf in der Titelliste; die Dateien bleiben erhalten"));
    item(&file, ID_REVEAL, t("Im &Explorer zeigen"), t("Öffnet den Ordner des ausgewählten Titels"));
    item(&file, ID_CLEAR, t("Liste &leeren …"), t("Entfernt alle Titel aus der Liste"));
    file.append_separator();
    item(&file, ID_IMPORT, t("Titelliste &importieren …"), t("Liest eine Wiedergabeliste (M3U8 oder M3U) ein"));
    item(&file, ID_EXPORT, t("Titelliste e&xportieren …"), t("Speichert alle Titel als Wiedergabeliste, auch die gerade ausgeblendeten"));
    item(
        &file,
        ID_REFRESH,
        t("Titelliste akt&ualisieren\tF5"),
        t("Zeigt ausgeblendete Titel wieder, deren Dateien wieder da sind, zum Beispiel nach dem Anstecken eines USB-Sticks"),
    );
    file.append_separator();
    item(&file, ID_EXIT, t("&Beenden"), t("MOD Player beenden"));

    let play = Menu::builder().build();
    item(&play, ID_PLAY_PAUSE, t("&Abspielen/Pause\tCtrl+P"), "");
    item(&play, ID_STOP, t("S&topp\tCtrl+S"), "");
    item(&play, ID_NEXT, t("&Nächster Titel\tCtrl+F"), "");
    item(&play, ID_PREV, t("&Vorheriger Titel\tCtrl+B"), t("Nach den ersten 3 Sekunden: zurück zum Titelanfang"));
    play.append_separator();
    item(&play, ID_FORWARD, t("Vor&spulen (10 Sekunden)\tCtrl+Shift+F"), "");
    item(&play, ID_BACKWARD, t("&Zurückspulen (10 Sekunden)\tCtrl+Shift+B"), "");
    item(&play, ID_GOTO, t("Gehe zu &Position …\tCtrl+G"), t("Springt zu einer eingegebenen Zeit"));
    item(&play, ID_SAY_STATUS, t("Was läuft &gerade?\tCtrl+Shift+I"), t("Sagt Titel, Zustand und Position an"));
    let sub = Menu::builder().build();
    item(&sub, ID_SUBSONG_PICK, t("&Auswählen …\tCtrl+U"), "");
    item(&sub, ID_SUBSONG_NEXT, t("&Nächstes Unterlied\tCtrl+N"), "");
    item(&sub, ID_SUBSONG_PREV, t("&Voriges Unterlied\tCtrl+Shift+N"), "");
    let subsongs_all = checkable(
        &sub,
        ID_SUBSONGS_ALL,
        t("Alle nacheinander &spielen"),
        t("Spielt am Ende eines Unterlieds das nächste, dann erst den nächsten Titel"),
        ItemKind::Check,
    );
    let _ = play.append_submenu(sub, t("Unterlie&der"), t("Manche Module enthalten mehrere Stücke"));
    play.append_separator();
    let rep = Menu::builder().build();
    let repeat = [
        checkable(&rep, ID_REPEAT_OFF, t("&Aus"), "", ItemKind::Radio),
        checkable(&rep, ID_REPEAT_ALL, t("Ganze &Liste"), "", ItemKind::Radio),
        checkable(&rep, ID_REPEAT_ONE, t("Aktuellen &Titel"), "", ItemKind::Radio),
    ];
    let _ = play.append_submenu(rep, t("&Wiederholen"), "");
    item(&play, ID_REPEAT_CYCLE, t("Wiederholung &umschalten\tCtrl+T"), t("Aus, ganze Liste, aktueller Titel"));
    let shuffle = checkable(&play, ID_SHUFFLE, t("Zu&fällige Reihenfolge\tCtrl+H"), "", ItemKind::Check);
    play.append_separator();
    item(&play, ID_VOL_UP, t("&Lauter\tF9"), "");
    item(&play, ID_VOL_DOWN, t("L&eiser\tF8"), "");
    let mute = checkable(&play, ID_MUTE, t("Stu&mm\tF7"), "", ItemKind::Check);
    play.append_separator();
    let resume = checkable(
        &play,
        ID_RESUME,
        t("&Beim Start an der letzten Stelle weitermachen"),
        t("Stellt den letzten Titel beim Start angehalten bereit; Strg+P spielt weiter"),
        ItemKind::Check,
    );
    let media_keys = checkable(
        &play,
        ID_MEDIA_KEYS,
        t("Medientasten auch im &Hintergrund"),
        t("Tasten der Tastatur, von Fernbedienungen und Bluetooth-Kopfhörern wirken auch, wenn ein anderes Fenster aktiv ist"),
        ItemKind::Check,
    );

    let sound = Menu::builder().build();
    item(&sound, ID_SOUND_DIALOG, t("&Klangeinstellungen …\tCtrl+K"), t("Equalizer, Hall, Lautstärkeausgleich, Tempo und mehr"));
    item(&sound, ID_CHANNELS, t("K&anäle stumm oder solo …\tCtrl+M"), t("Kanäle des laufenden Titels stummschalten oder einzeln hören"));
    item(&sound, ID_DEVICE, t("A&usgabegerät …"), t("Über welches Gerät gespielt wird"));
    let profile_menu = Menu::builder().build();
    let profile = [
        checkable(
            &profile_menu,
            ID_PROFILE_VIDEO,
            t("&Wie im Video (lauter, mehr Bass, ohne Interpolation)"),
            t("Lautstärkeausgleich, Bässe +4 dB, Mitten −1 dB, Höhen +1 dB, keine Interpolation; MODs mit 50 % Stereobreite"),
            ItemKind::Radio,
        ),
        checkable(&profile_menu, ID_PROFILE_ORIGINAL, t("&Original (unbearbeitet)"), t("libopenmpt ohne Bearbeitung"), ItemKind::Radio),
        checkable(&profile_menu, ID_PROFILE_CUSTOM, t("&Benutzerdefiniert …"), t("Öffnet die Klangeinstellungen"), ItemKind::Radio),
    ];
    let _ = sound.append_submenu(profile_menu, t("&Profil"), "");
    let normalize = checkable(
        &sound,
        ID_NORMALIZE,
        t("Lautstärke an&gleichen (wie YouTube)"),
        t("Bringt jeden Titel auf −14 LUFS; ein Limiter verhindert Übersteuerung"),
        ItemKind::Check,
    );
    let crossfeed = checkable(
        &sound,
        ID_CROSSFEED,
        t("Kopfhörer-&Crossfeed"),
        t("Mischt hart links oder rechts liegende Kanäle für Kopfhörer etwas zusammen"),
        ItemKind::Check,
    );
    sound.append_separator();
    let radio_menu = |base: i32, labels: &[&str]| {
        let menu = Menu::builder().build();
        let items: Vec<MenuItem> = labels
            .iter()
            .enumerate()
            .map(|(k, l)| checkable(&menu, base + k as i32, l, "", ItemKind::Radio))
            .collect();
        (menu, items)
    };
    let interp_labels: Vec<&str> = INTERPOLATION.iter().map(|(_, l)| t(l)).collect();
    let stereo_labels: Vec<&str> = STEREO.iter().map(|(_, l)| t(l)).collect();
    let amiga_labels: Vec<&str> = AMIGA.iter().map(|(_, l)| t(l)).collect();

    let (interp_menu, interp) = radio_menu(ID_INTERP, &interp_labels);
    let _ = sound.append_submenu(
        interp_menu,
        t("&Interpolation (außer MOD)"),
        t("Wie zwischen den Abtastwerten der Samples gerechnet wird; gilt für S3M, XM, IT und alle anderen"),
    );
    let (stereo_menu, stereo) = radio_menu(ID_STEREO, &stereo_labels);
    let _ = sound.append_submenu(stereo_menu, t("&Stereobreite (außer MOD)"), t("Gilt für S3M, XM, IT und alle anderen"));

    let mod_menu = Menu::builder().build();
    let (m_interp, interp_mod) = radio_menu(ID_INTERP_MOD, &interp_labels);
    let _ = mod_menu.append_submenu(
        m_interp,
        t("&Interpolation (nur ohne Amiga-Klang)"),
        t("Ist der Amiga-Klang an, ersetzt die Paula-Emulation die Interpolation"),
    );
    let (m_stereo, stereo_mod) = radio_menu(ID_STEREO_MOD, &stereo_labels);
    let _ = mod_menu.append_submenu(
        m_stereo,
        t("&Stereobreite"),
        t("Amiga-MODs sind hart links/rechts gemischt; 50 % klingt auf Kopfhörern oft angenehmer"),
    );
    let (m_amiga, amiga) = radio_menu(ID_AMIGA, &amiga_labels);
    let _ = mod_menu.append_submenu(m_amiga, t("&Amiga-Klang"), t("Emuliert den Paula-Chip samt Filter"));
    let _ = sound.append_submenu(mod_menu, t("&MOD-Dateien (Amiga)"), t("Eigene Klangwerte für Amiga-MODs"));

    let view = Menu::builder().build();
    item(&view, ID_FOCUS_LIST, t("&Titelliste\tCtrl+L"), t("Springt in die Titelliste"));
    item(&view, ID_FOCUS_SEARCH, t("&Suchen\tCtrl+E"), t("Springt in das Suchfeld"));
    item(&view, ID_FOCUS_INFO, t("&Informationen zum Titel\tCtrl+I"), t("Springt in das Infofeld"));
    item(&view, ID_SHOW_CURRENT, t("Aktuellen Titel in der Liste &zeigen\tCtrl+J"), "");
    view.append_separator();
    item(&view, ID_READ_PATTERN, t("Pattern &lesen …\tCtrl+R"), t("Liest das Modul Zeile für Zeile, mit Note, Instrument und Effekt"));
    let pattern = checkable(&view, ID_VIEW_PATTERN, t("&Pattern- und Pegelanzeige"), "", ItemKind::Check);
    let only_favorites =
        checkable(&view, ID_ONLY_FAVORITES, t("Nur &Favoriten\tCtrl+Shift+D"), t("Zeigt und spielt nur Favoriten"), ItemKind::Check);
    let full_paths = checkable(
        &view,
        ID_TREE_FULL_PATHS,
        t("&Volle Ordnerpfade im Baum anzeigen"),
        t("Beschriftet die Ordner der Titelliste mit dem ganzen Pfad statt nur mit ihrem Namen"),
        ItemKind::Check,
    );
    view.append_separator();
    let lang_menu = Menu::builder().build();
    for (k, (code, name)) in LANGUAGES.iter().enumerate() {
        checkable(&lang_menu, ID_LANGUAGE + k as i32, t(name), "", ItemKind::Radio).check(*code == language);
    }
    let _ = view.append_submenu(lang_menu, t("Sp&rache (Language)"), t("Sprache der Oberfläche, wirkt nach einem Neustart"));

    let help = Menu::builder().build();
    item(&help, ID_HELP_KEYS, t("&Tastenkürzel\tF1"), "");
    help.append_separator();
    item(&help, ID_UPDATE, t("Nach neuer &Version suchen …"), t("Fragt GitHub nach der neuesten Version; heruntergeladen wird nichts"));
    let update_check = checkable(&help, ID_UPDATE_AUTO, t("Beim &Start nach neuer Version suchen"), "", ItemKind::Check);
    help.append_separator();
    item(&help, ID_ABOUT, t("Ü&ber MOD Player"), "");

    let bar = MenuBar::builder()
        .append(file, t("&Datei"))
        .append(play, t("&Wiedergabe"))
        .append(sound, t("&Klang"))
        .append(view, t("&Ansicht"))
        .append(help, t("&Hilfe"))
        .build();
    frame.set_menu_bar(bar);

    Menus { repeat, shuffle, mute, interp, stereo, interp_mod, stereo_mod, amiga, pattern, full_paths, profile, normalize, crossfeed, resume, subsongs_all, only_favorites, media_keys, update_check }
}

pub fn run(args: Vec<PathBuf>) {
    let _ = wxdragon::main(move |app| {
        let _ = app.set_app_name("MOD Player");
        let _ = wxdragon::set_appearance(Appearance::System);
        build(args);
    });
}

fn build(args: Vec<PathBuf>) {
    let player = Player::new();
    // Sprache festlegen, bevor irgendein Text der Oberfläche entsteht
    crate::i18n::apply_setting(&player.settings.language);

    let frame = Frame::builder()
        .with_title("MOD Player")
        .with_size(Size::new(1080, 720))
        .build();
    frame.set_size(frame.from_dip(Size::new(1080, 720)));
    frame.set_min_size(frame.from_dip(Size::new(720, 480)));
    if let Some(bmp) = Bitmap::from_rgba(include_bytes!("../assets/icon_128.rgba"), 128, 128) {
        frame.set_icon(&bmp);
    }
    let menus = build_menus(&frame, &player.settings.language);

    let panel = Panel::builder(&frame).build();
    // Reiner Layout-Bereich: Bildschirmleser sollen den internen Namen „panel“ nicht ansagen
    panel.set_accessibility_role(AccRole::Pane);
    let dip = |v: i32| panel.from_dip_int(v);

    // --- Jetzt läuft ---
    let headline = StaticText::builder(&panel).with_label(t("Kein Titel geladen")).build();
    if let Some(f) = Font::builder().with_face_name("Segoe UI").with_point_size(14).with_weight(FontWeight::Bold).build() {
        headline.set_font(&f);
    }
    let subline = StaticText::builder(&panel).with_label("").build();
    let techline = StaticText::builder(&panel).with_label("").build();
    for t in [headline, subline, techline] {
        t.set_min_size(Size::new(dip(120), -1));
    }
    let vu = Panel::builder(&panel).build();
    vu.set_min_size(Size::new(dip(240), dip(58)));

    // --- Transport ---
    let prev_btn = Button::builder(&panel).with_label(t("&Vorheriger")).build();
    let play_btn = Button::builder(&panel).with_label(t("Abs&pielen")).build();
    let stop_btn = Button::builder(&panel).with_label(t("St&opp")).build();
    let next_btn = Button::builder(&panel).with_label(t("&Nächster")).build();
    prev_btn.set_tooltip(t("Vorheriger Titel (Strg+B)"));
    play_btn.set_tooltip(t("Abspielen oder Pause (Strg+P)"));
    stop_btn.set_tooltip(t("Stopp (Strg+S)"));
    next_btn.set_tooltip(t("Nächster Titel (Strg+F)"));
    let pos_label = StaticText::builder(&panel).with_label(t("Pos&ition:")).build();
    let pos_slider = Slider::builder(&panel).with_min_value(0).with_max_value(1).with_value(0).build();
    let time_label = StaticText::builder(&panel).with_label("0:00 / 0:00").build();
    time_label.set_min_size(Size::new(dip(118), -1));
    let vol_label = StaticText::builder(&panel).with_label(t("&Lautstärke:")).build();
    let vol_pct = (player.settings.volume * 100.0).round() as i32;
    let vol_slider = Slider::builder(&panel).with_min_value(0).with_max_value(100).with_value(vol_pct).build();
    vol_slider.set_min_size(Size::new(dip(130), -1));

    // --- Suche, Titelliste, Info ---
    let search_label = StaticText::builder(&panel).with_label(t("&Suchen:")).build();
    let search = TextCtrl::builder(&panel).build();
    let list_label = StaticText::builder(&panel).with_label(t("&Titelliste:")).build();
    // Ordner und ZIP-Archive als Knoten, die Titel darunter (playtree.rs)
    let tree = TreeCtrl::builder(&panel)
        .with_style(TreeCtrlStyle::HasButtons | TreeCtrlStyle::LinesAtRoot | TreeCtrlStyle::HideRoot | TreeCtrlStyle::Single)
        .build();
    tree.set_min_size(Size::new(dip(420), -1));
    let info_label = StaticText::builder(&panel).with_label(t("In&fo:")).build();
    let info = TextCtrl::builder(&panel)
        .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly)
        .build();
    if let Some(f) = mono_font(10) {
        info.set_font(&f);
    }
    let pattern = Panel::builder(&panel).build();
    pattern.set_min_size(Size::new(dip(200), dip(150)));

    // Rein visuelle Anzeigen: nicht fokussierbar, aber benannt
    for p in [vu, pattern] {
        p.set_background_style(BackgroundStyle::Paint);
        p.set_can_focus(false);
        p.disable_focus_from_keyboard();
    }
    vu.set_accessibility_label(t("Pegelanzeige"));
    pattern.set_accessibility_label(t("Pattern-Anzeige"));
    // Ausdrückliche Namen, damit auch UIA-Bildschirmleser (Sprachausgabe) nicht raten müssen
    pos_slider.set_accessibility_label("Position");
    vol_slider.set_accessibility_label(t("Lautstärke"));
    search.set_accessibility_label(t("Suchen"));
    tree.set_accessibility_label(t("Titelliste"));
    info.set_accessibility_label(t("Info zum Titel"));

    // --- Layout ---
    let root = BoxSizer::builder(Orientation::Vertical).build();
    let top = BoxSizer::builder(Orientation::Horizontal).build();
    let np = BoxSizer::builder(Orientation::Vertical).build();
    np.add(&headline, 0, SizerFlag::Expand, 0);
    np.add(&subline, 0, SizerFlag::Expand | SizerFlag::Top, dip(4));
    np.add(&techline, 0, SizerFlag::Expand | SizerFlag::Top, dip(2));
    top.add_sizer(&np, 1, SizerFlag::AlignCenterVertical | SizerFlag::Right, dip(12));
    top.add(&vu, 0, SizerFlag::Expand, 0);
    root.add_sizer(&top, 0, SizerFlag::Expand | SizerFlag::All, dip(10));

    let tr = BoxSizer::builder(Orientation::Horizontal).build();
    for b in [prev_btn, play_btn, stop_btn, next_btn] {
        tr.add(&b, 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, dip(4));
    }
    tr.add(&pos_label, 0, SizerFlag::AlignCenterVertical | SizerFlag::Left | SizerFlag::Right, dip(8));
    tr.add(&pos_slider, 1, SizerFlag::AlignCenterVertical, 0);
    tr.add(&time_label, 0, SizerFlag::AlignCenterVertical | SizerFlag::Left | SizerFlag::Right, dip(8));
    tr.add(&vol_label, 0, SizerFlag::AlignCenterVertical | SizerFlag::Left | SizerFlag::Right, dip(4));
    tr.add(&vol_slider, 0, SizerFlag::AlignCenterVertical, 0);
    root.add_sizer(&tr, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom, dip(10));

    let body = BoxSizer::builder(Orientation::Horizontal).build();
    let left = BoxSizer::builder(Orientation::Vertical).build();
    let srow = BoxSizer::builder(Orientation::Horizontal).build();
    srow.add(&search_label, 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, dip(6));
    srow.add(&search, 1, SizerFlag::AlignCenterVertical, 0);
    left.add_sizer(&srow, 0, SizerFlag::Expand | SizerFlag::Bottom, dip(8));
    left.add(&list_label, 0, SizerFlag::Bottom, dip(3));
    left.add(&tree, 1, SizerFlag::Expand, 0);
    body.add_sizer(&left, 3, SizerFlag::Expand | SizerFlag::Right, dip(10));
    let right = BoxSizer::builder(Orientation::Vertical).build();
    right.add(&info_label, 0, SizerFlag::Bottom, dip(3));
    right.add(&info, 1, SizerFlag::Expand | SizerFlag::Bottom, dip(8));
    right.add(&pattern, 2, SizerFlag::Expand, 0);
    body.add_sizer(&right, 2, SizerFlag::Expand, 0);
    root.add_sizer(&body, 1, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom, dip(10));
    panel.set_sizer(root, true);

    let status = StatusBar::builder(&frame).with_fields_count(3).with_status_widths(vec![-5, -3, -3]).build();

    let (ipc_tx, ipc_rx) = channel();
    ipc::serve(ipc_tx);

    let w = Widgets {
        frame,
        panel,
        headline,
        subline,
        techline,
        vu,
        play_btn,
        pos_slider,
        time_label,
        vol_slider,
        search,
        tree,
        info,
        pattern,
        status,
    };
    let vu_levels = Rc::new(RefCell::new(Vec::<f32>::new()));
    let shared = player.shared.clone();
    let app = App {
        w,
        m: menus,
        p: player,
        hwnd: frame.get_handle(),
        view: Vec::new(),
        ptree: playtree::TreeView::new(tree),
        filter: String::new(),
        dropped_list: None,
        search_changed: None,
        ipc_rx,
        shown: (-1, -1),
        pos_max: 1,
        play_label: None,
        title: String::new(),
        status_fields: Default::default(),
        message: None,
        vu: vu_levels.clone(),
        pattern_key: None,
        sound_info: None,
        sound_info_text: String::new(),
        timer: None,
        resumed: None,
        searches: Default::default(),
        search_next: Instant::now(),
        later: Default::default(),
        export: None,
        export_report: None,
        media: None,
        media_status: Default::default(),
        media_title: Default::default(),
        media_time: None,
        media_echo: media::Echo::default(),
        update: None,
    };
    let rc: AppRc = Rc::new(RefCell::new(app));

    // --- Ereignisse ---
    {
        let h = rc.clone();
        frame.on_menu(move |e: Event| dispatch(&h, frame, e.get_id()));
    }
    for (b, id) in [(prev_btn, ID_PREV), (play_btn, ID_PLAY_PAUSE), (stop_btn, ID_STOP), (next_btn, ID_NEXT)] {
        let h = rc.clone();
        b.on_click(move |_| dispatch(&h, frame, id));
    }
    {
        let h = rc.clone();
        pos_slider.on_slider(move |e| {
            // Maus: absolute Position (Tastatur wird unten selbst behandelt)
            with(&h, |a| {
                a.p.seek_to(e.get_value() as f64);
                a.sync_pos_slider(false);
            });
        });
        let h = rc.clone();
        pos_slider.on_key_down(move |e| {
            let handled = match &e {
                WindowEventData::Keyboard(k) if !k.control_down() && !k.alt_down() => {
                    let code = k.get_key_code().unwrap_or(0);
                    with(&h, |a| a.pos_key(code)).unwrap_or(false)
                }
                _ => false,
            };
            // wxDragon reicht jedes Ereignis weiter, das nicht ausdrücklich verbraucht wird
            e.skip(!handled);
        });
        let h = rc.clone();
        pos_slider.on_set_focus(move |e| {
            with(&h, |a| a.sync_pos_slider(false));
            e.skip(true);
        });
    }
    {
        let h = rc.clone();
        vol_slider.on_slider(move |e| {
            with(&h, |a| a.set_volume_pct(e.get_value(), false));
        });
        let h = rc.clone();
        vol_slider.on_key_down(move |e| {
            let handled = match &e {
                WindowEventData::Keyboard(k) if !k.control_down() && !k.alt_down() => {
                    let code = k.get_key_code().unwrap_or(0);
                    with(&h, |a| a.volume_key(code)).unwrap_or(false)
                }
                _ => false,
            };
            e.skip(!handled);
        });
    }
    {
        let h = rc.clone();
        search.on_text_updated(move |_| {
            with(&h, |a| {
                a.filter = a.w.search.get_value();
                let keep = a.ptree.selection();
                a.rebuild_list(keep);
                a.search_changed = Some(Instant::now());
            });
        });
        let h = rc.clone();
        search.on_key_down(move |e| {
            let handled = match &e {
                WindowEventData::Keyboard(k) => {
                    let code = k.get_key_code().unwrap_or(0);
                    with(&h, |a| a.search_key(code)).unwrap_or(false)
                }
                _ => false,
            };
            e.skip(!handled);
        });
    }
    {
        // Bei sehr langen Listen kommt der Inhalt eines Ordners erst jetzt in den Baum
        let h = rc.clone();
        tree.on_item_expanding(move |e| {
            if let Some(it) = e.get_item() {
                with(&h, |a| a.ptree.expanding(&it));
            }
        });
    }
    {
        // Eingabetaste oder Doppelklick: den Titel abspielen, bei einem Ordner seinen ersten.
        // Verbraucht, damit ein Doppelklick den Ordner nicht nebenbei auf- oder zuklappt.
        let h = rc.clone();
        tree.on_item_activated(move |e| {
            let item = e.get_item();
            with(&h, |a| {
                if let Some(n) = item.and_then(|it| a.ptree.node_of(&it)) {
                    a.play_node(n);
                }
            });
            e.event.skip(false);
        });
        // Leertaste hier verbrauchen: sonst meldet wxWidgets sie zusätzlich als Aktivierung
        let h = rc.clone();
        on_list_key(&tree, move |key, ctrl, shift| {
            match key {
                WXK_DELETE => dispatch(&h, frame, ID_REMOVE),
                WXK_SPACE if !ctrl && !shift => dispatch(&h, frame, ID_PLAY_PAUSE),
                _ => return false,
            }
            true
        });
        let h = rc.clone();
        tree.bind_internal(EventType::CONTEXT_MENU, move |_e| {
            let sort = h
                .try_borrow()
                .ok()
                .filter(|a| a.ptree.selected().is_some())
                .map(|a| (a.p.settings.playlist_sort.clone(), a.p.settings.playlist_sort_desc));
            let Some((by, desc)) = sort else { return };
            // Bei einem Ordner: ersten Titel abspielen, Ordner zeigen, Ordner sortieren, ganzen
            // Ordner entfernen; bei einem Titel sortiert „Sortieren“ seinen Ordner
            let mut menu = Menu::builder().build();
            item(&menu, ID_PLAY_SELECTED, t("&Abspielen"), "");
            item(&menu, ID_QUEUE, t("Als &Nächstes spielen\tCtrl+Shift+P"), "");
            item(&menu, ID_FAVORITE, t("Fa&vorit an oder aus\tCtrl+D"), "");
            item(&menu, ID_REVEAL, t("Im E&xplorer zeigen"), "");
            let _ = menu.append_submenu(sort_menu(&by, desc), t("&Sortieren"), "");
            menu.append_separator();
            item(&menu, ID_REMOVE, t("Aus der Liste &entfernen"), "");
            tree.popup_menu(&mut menu, None);
        });
    }
    {
        // Medientasten der Tastatur, wenn das Fenster aktiv ist; sonst siehe `media_tick`
        let h = rc.clone();
        frame.on_char_hook(move |e| {
            // Escape bricht die Suche in einem Ordner ab
            let escape = matches!(&e, WindowEventData::Keyboard(k) if k.get_key_code() == Some(WXK_ESCAPE));
            if escape && with(&h, |a| a.stop_search()) == Some(true) {
                e.skip(false);
                return;
            }
            let id = match &e {
                WindowEventData::Keyboard(k) => match k.get_raw_key_code() {
                    Some(0xB3) => Some(ID_PLAY_PAUSE),
                    Some(0xB2) => Some(ID_STOP),
                    Some(0xB0) => Some(ID_NEXT),
                    Some(0xB1) => Some(ID_PREV),
                    _ => None,
                },
                _ => None,
            };
            e.skip(id.is_none());
            if let Some(id) = id {
                with(&h, |a| a.media_key(id, true));
            }
        });
    }
    {
        let h = rc.clone();
        frame.on_close(move |e| {
            if !exporter::confirm_stop(&h, frame) {
                if let WindowEventData::General(ev) = &e {
                    if ev.can_veto() {
                        ev.veto();
                        return;
                    }
                }
            }
            if let Ok(mut a) = h.try_borrow_mut() {
                a.media = None;
                if let Some(t) = a.timer.take() {
                    t.stop();
                }
                a.p.save();
                a.p.save_titles();
            }
            ipc::cleanup();
            e.skip(true);
        });
    }
    {
        let font = mono_font(9);
        pattern.on_paint(move |_| {
            let dc = AutoBufferedPaintDC::new(&pattern);
            paint_pattern(&dc, &shared, font.as_ref());
        });
        let levels = vu_levels;
        vu.on_paint(move |_| {
            let dc = AutoBufferedPaintDC::new(&vu);
            paint_vu(&dc, &levels.borrow());
        });
    }
    add_drop_target(&frame, &rc);
    add_drop_target(&panel, &rc);
    add_drop_target(&tree, &rc);
    add_drop_target(&info, &rc);

    // --- Anfangszustand ---
    with(&rc, |a| {
        a.sync_menus();
        // Player::new hat die Liste schon in Baumreihenfolge gebracht
        a.ptree.full_paths = a.p.settings.tree_full_paths;
        let keep = a.p.settings.current.filter(|&c| c < a.p.entries.len());
        a.rebuild_list(keep.map(Sel::File));
        a.show_now_playing();
        a.set_volume_pct(vol_pct, false);
        a.apply_pattern_visibility();
        if !args.is_empty() {
            a.add(&args, true);
        } else if let Some(i) = a.p.resume() {
            a.refresh_changed_rows();
            a.show_now_playing();
            a.select_entry(i);
            a.resumed = Some((i, Instant::now()));
        }
        a.update_status_bar();
    });

    let timer = Timer::new(&frame);
    {
        let h = rc.clone();
        timer.on_tick(move |_| {
            with(&h, |a| a.tick());
        });
    }
    timer.start(40, false);
    with(&rc, |a| {
        a.timer = Some(timer);
        if a.p.settings.update_check {
            a.update_start(false);
        }
    });

    frame.centre();
    frame.show(true);
    tree.set_focus();
}

/// Dateien und Ordner per Drag & Drop annehmen
fn add_drop_target<W: WxWidget>(window: &W, rc: &AppRc) {
    let h = rc.clone();
    let _ = FileDropTarget::builder(window)
        .with_on_drop_files(move |files: Vec<String>, _x: i32, _y: i32| {
            let (lists, paths): (Vec<PathBuf>, Vec<PathBuf>) =
                files.into_iter().map(PathBuf::from).partition(|p| playlist::is_playlist(p));
            with(&h, |a| {
                if !paths.is_empty() {
                    a.add(&paths, false);
                }
                if let Some(f) = lists.into_iter().next() {
                    // Die Rückfrage erst nach dem Ziehen zeigen, sonst wartet der Explorer darauf
                    a.dropped_list = Some(f);
                    a.w.frame.post_menu_command(ID_DROPPED_LIST);
                }
            })
            .is_some()
        })
        .build();
}

/// Tasten einer Liste: `f` bekommt Taste, Strg und Umschalt und gibt `true` zurück, wenn sie
/// verarbeitet ist. Das eigene Tastenereignis der Liste taugt dafür nicht: wxWidgets meldet
/// Entf dort als Ziffernblock-Taste und die Leertaste als Doppelklick.
fn on_list_key(list: &impl WxEvtHandler, f: impl Fn(i32, bool, bool) -> bool + 'static) {
    list.bind_internal(EventType::KEY_DOWN, move |e| {
        let key = match e.get_key_code().unwrap_or(0) {
            WXK_NUMPAD_DELETE => WXK_DELETE,
            WXK_NUMPAD_INSERT => WXK_INSERT,
            k => k,
        };
        // wxDragon reicht jedes Ereignis weiter, das nicht ausdrücklich verbraucht wird
        e.skip(e.alt_down() || !f(key, e.control_down(), e.shift_down()));
    });
}

/// Frage mit zwei eigenen Antworten und Abbrechen: `Some(true)` erste, `Some(false)` zweite
fn ask_choice(frame: Frame, text: &str, caption: &str, first: &str, second: &str) -> Option<bool> {
    let dlg = MessageDialog::builder(&frame, text, caption)
        .with_style(MessageDialogStyle::YesNo | MessageDialogStyle::Cancel | MessageDialogStyle::IconQuestion)
        .build();
    dlg.set_yes_no_labels(first, second);
    dlg.set_ok_cancel_labels("OK", t("Abbrechen"));
    match dlg.show_modal() {
        ID_YES => Some(true),
        ID_NO => Some(false),
        _ => None,
    }
}

const PLAYLIST_WILDCARD: &str = tl!("Wiedergabelisten (*.m3u8;*.m3u)|*.m3u8;*.m3u|Alle Dateien (*.*)|*.*");

/// Die Titelliste als Datei speichern, mit allen Titeln, auch den ausgeblendeten
fn export_list(rc: &AppRc, frame: Frame) {
    let Ok((items, dir)) = rc.try_borrow().map(|a| (a.p.export_items(), a.p.settings.last_dir.clone())) else { return };
    if items.is_empty() {
        with(rc, |a| a.message(t("Die Titelliste ist leer."), true));
        return;
    }
    let mut b = FileDialog::builder(&frame)
        .with_message(t("Titelliste exportieren"))
        .with_wildcard(t(PLAYLIST_WILDCARD))
        .with_default_file(t("Titelliste.m3u8"))
        .with_style(FileDialogStyle::Save | FileDialogStyle::OverwritePrompt);
    if let Some(d) = &dir {
        b = b.with_default_dir(&d.to_string_lossy());
    }
    let dlg = b.build();
    if dlg.show_modal() != ID_OK {
        return;
    }
    let Some(mut path) = dlg.get_path().map(PathBuf::from) else { return };
    if !playlist::is_playlist(&path) {
        let mut name = path.into_os_string();
        name.push(".m3u8");
        path = name.into();
    }
    let text = match playlist::write(&path, &items) {
        Ok(()) => tf!("Titelliste exportiert, Titel: {}.", items.len()),
        Err(e) => tf!("Die Titelliste konnte nicht gespeichert werden: {}", e),
    };
    with(rc, |a| a.message(&text, true));
}

fn import_dialog(rc: &AppRc, frame: Frame) {
    let Ok(dir) = rc.try_borrow().map(|a| a.p.settings.last_dir.clone()) else { return };
    let mut b = FileDialog::builder(&frame)
        .with_message(t("Titelliste importieren"))
        .with_wildcard(t(PLAYLIST_WILDCARD))
        .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist);
    if let Some(d) = &dir {
        b = b.with_default_dir(&d.to_string_lossy());
    }
    let dlg = b.build();
    if dlg.show_modal() != ID_OK {
        return;
    }
    if let Some(p) = dlg.get_path().map(PathBuf::from) {
        import_playlist(rc, frame, &p, false);
    }
}

/// Wiedergabeliste einlesen; die Datei selbst bleibt immer, wie sie ist. Was es hier gerade
/// nicht gibt, kommt ausgeblendet mit. `play`: den ersten Titel spielen, wenn nichts läuft.
fn import_playlist(rc: &AppRc, frame: Frame, file: &Path, play: bool) {
    let name = file.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let files = match playlist::read(file) {
        Ok(v) => v,
        Err(e) => {
            with(rc, |a| a.message(&tf!("„{}“ konnte nicht gelesen werden: {}", name, e), true));
            return;
        }
    };
    let Ok((files, empty)) =
        rc.try_borrow().map(|a| (files.into_iter().filter(|p| a.p.is_supported(p)).collect::<Vec<_>>(), a.p.entries.is_empty()))
    else {
        return;
    };
    if files.is_empty() {
        with(rc, |a| a.message(&tf!("In „{}“ stehen keine Moduldateien.", name), true));
        return;
    }
    let replace = empty || {
        let text = tf!("Titel in „{}“: {}.\n\nDie bisherige Titelliste ersetzen oder unten anhängen?", name, files.len());
        match ask_choice(frame, &text, t("Titelliste importieren"), t("&Ersetzen"), t("&Anhängen")) {
            Some(r) => r,
            None => return,
        }
    };
    with(rc, |a| {
        let keep = if replace { None } else { a.ptree.selection() };
        let r = a.p.import(files, replace);
        a.rebuild_list(keep.and_then(|k| k.remap(&r.map)));
        if replace {
            a.show_now_playing();
        }
        let mut text = tf!("Titelliste importiert, Titel: {}.", r.total);
        if r.hidden > 0 {
            text += &tf!(" Ausgeblendet, weil nicht gefunden: {}. F5 prüft erneut.", r.hidden);
        }
        a.message(&text, true);
        if let (true, false, Some(i)) = (play, a.p.is_loaded(), r.first) {
            a.play_entry(i, true, true);
        }
    });
}

/// Befehle aus Menü, Schaltflächen und Tastenkürzeln. Dialoge laufen ohne gehaltene
/// Sperre, damit Zeitgeber und Neuzeichnen währenddessen weiterlaufen.
fn dispatch(rc: &AppRc, frame: Frame, id: i32) {
    match id {
        ID_ADD_FILES => add_files(rc, frame),
        ID_ADD_FOLDER => add_folder(rc, frame),
        ID_CLEAR => clear_list(rc, frame),
        ID_REMOVE => remove_selected(rc, frame),
        ID_IMPORT => import_dialog(rc, frame),
        ID_EXPORT => export_list(rc, frame),
        ID_DROPPED_LIST => {
            if let Some(f) = rc.try_borrow_mut().ok().and_then(|mut a| a.dropped_list.take()) {
                import_playlist(rc, frame, &f, true);
            }
        }
        ID_GOTO => goto_position(rc, frame),
        ID_HELP_KEYS => message_box(frame, if en() { HELP_TEXT_EN } else { HELP_TEXT }, t("Tastenkürzel")),
        id if (ID_LANGUAGE..ID_LANGUAGE + LANGUAGES.len() as i32).contains(&id) => {
            let code = LANGUAGES[(id - ID_LANGUAGE) as usize].0;
            let changed = with(rc, |a| {
                let changed = a.p.settings.language != code;
                a.p.settings.language = code.to_string();
                a.p.mark_dirty();
                changed
            });
            if changed == Some(true) {
                // Wer die Sprache wechselt, versteht die bisherige vielleicht nicht
                message_box(
                    frame,
                    "Die Sprache wird nach einem Neustart des MOD Players übernommen.\n\nThe language will change after MOD Player is restarted.",
                    "Sprache / Language",
                );
            }
        }
        ID_SOUND_DIALOG | ID_PROFILE_CUSTOM => sound_dialog(rc, frame),
        ID_DEVICE => extras::device_dialog(rc, frame),
        ID_CHANNELS => extras::channels_dialog(rc, frame),
        ID_SUBSONG_PICK => extras::subsong_dialog(rc, frame),
        ID_SAVE_AUDIO => exporter::export_dialog(rc, frame),
        ID_EXPORT_REPORT => exporter::show_report(rc, frame),
        ID_READ_PATTERN => pattern::pattern_dialog(rc, frame),
        ID_ABOUT => message_box(frame, &about_text(), t("Über MOD Player")),
        ID_UPDATE_RESULT => updates::show_result(rc, frame),
        ID_EXIT => frame.close(false),
        _ => {
            with(rc, |a| a.command(id));
        }
    }
}

// ---------- Dialog „Klangeinstellungen“ ----------

#[derive(Clone, Copy)]
enum Unit {
    Db,
    Percent,
    Semitones,
    /// 0 = aus, sonst Prozent
    OffPercent,
}

#[derive(Clone, Copy)]
struct SliderDef {
    label: &'static str,
    min: i32,
    max: i32,
    unit: Unit,
    get: fn(&Settings) -> i32,
    set: fn(&mut Settings, i32),
}

fn interp_index(v: i32) -> usize {
    INTERPOLATION.iter().position(|(x, _)| *x == v).unwrap_or(0)
}

/// Nächstliegender Eintrag im Menü Stereobreite
fn stereo_index(v: i32) -> usize {
    STEREO
        .iter()
        .enumerate()
        .min_by_key(|(_, (x, _))| (x - v).abs())
        .map(|(k, _)| k)
        .unwrap_or(4)
}

const SOUND_SLIDERS: [SliderDef; 10] = [
    SliderDef { label: tl!("&Bässe:"), min: -6, max: 12, unit: Unit::Db, get: |s| s.bass_db, set: |s, v| s.bass_db = v },
    SliderDef { label: tl!("&Mitten:"), min: -6, max: 6, unit: Unit::Db, get: |s| s.mid_db, set: |s, v| s.mid_db = v },
    SliderDef { label: tl!("&Höhen:"), min: -6, max: 12, unit: Unit::Db, get: |s| s.treble_db, set: |s, v| s.treble_db = v },
    SliderDef {
        label: tl!("&Stereobreite (außer MOD):"),
        min: 0,
        max: 200,
        unit: Unit::Percent,
        get: |s| s.stereo_separation,
        set: |s, v| s.stereo_separation = v,
    },
    SliderDef {
        label: tl!("Stereobreite bei MO&D:"),
        min: 0,
        max: 200,
        unit: Unit::Percent,
        get: |s| s.stereo_mod,
        set: |s, v| s.stereo_mod = v,
    },
    SliderDef { label: tl!("Ha&ll:"), min: 0, max: 100, unit: Unit::OffPercent, get: |s| s.reverb, set: |s, v| s.reverb = v },
    SliderDef {
        label: tl!("&Raumgröße:"),
        min: 0,
        max: 100,
        unit: Unit::Percent,
        get: |s| s.reverb_room,
        set: |s, v| s.reverb_room = v,
    },
    SliderDef { label: tl!("&Verstärkung:"), min: -12, max: 12, unit: Unit::Db, get: |s| s.preamp_db, set: |s, v| s.preamp_db = v },
    SliderDef { label: tl!("&Tempo:"), min: 50, max: 200, unit: Unit::Percent, get: |s| s.tempo, set: |s, v| s.tempo = v },
    SliderDef { label: tl!("T&onhöhe:"), min: -12, max: 12, unit: Unit::Semitones, get: |s| s.pitch, set: |s, v| s.pitch = v },
];

/// (sichtbar, gesprochen)
fn value_text(unit: Unit, v: i32) -> (String, String) {
    let signed = |word_one: &str, word_many: &str, short: &str| {
        let word = if v.abs() == 1 { word_one } else { word_many };
        let spoken = match v.signum() {
            1 => format!("plus {v} {word}"),
            -1 => format!("minus {} {word}", -v),
            _ => format!("0 {word}"),
        };
        let shown = match v.signum() {
            1 => format!("+{v} {short}"),
            -1 => format!("−{} {short}", -v),
            _ => format!("0 {short}"),
        };
        (shown, spoken)
    };
    match unit {
        Unit::Db => signed(t("Dezibel"), t("Dezibel"), "dB"),
        Unit::Semitones => signed(t("Halbton"), t("Halbtöne"), if v.abs() == 1 { t("Halbton") } else { t("Halbtöne") }),
        Unit::Percent => (format!("{v} %"), tf!("{} Prozent", v)),
        Unit::OffPercent if v == 0 => (t("aus").into(), t("aus").into()),
        Unit::OffPercent => (format!("{v} %"), tf!("{} Prozent", v)),
    }
}

#[derive(Clone, Copy)]
struct SoundCtl {
    profile: Choice,
    sliders: [(Slider, StaticText); 10],
    interp: Choice,
    interp_mod: Choice,
    amiga: Choice,
    crossfeed: CheckBox,
    normalize: CheckBox,
}

fn profile_index(s: &Settings) -> u32 {
    match s.profile() {
        Some(Profile::Video) => 0,
        Some(Profile::Original) => 1,
        None => 2,
    }
}

fn show_slider_value(slider: &Slider, text: &StaticText, unit: Unit, v: i32) {
    let (shown, spoken) = value_text(unit, v);
    text.set_label(&shown);
    slider.set_accessibility_value(&spoken);
}

/// Alle Bedienelemente auf die Einstellungen setzen (löst keine Ereignisse aus)
fn fill_sound(c: &SoundCtl, s: &Settings) {
    c.profile.set_selection(profile_index(s));
    for ((slider, text), def) in c.sliders.iter().zip(SOUND_SLIDERS.iter()) {
        let v = (def.get)(s);
        slider.set_value(v);
        show_slider_value(slider, text, def.unit, v);
    }
    c.interp.set_selection(interp_index(s.interpolation) as u32);
    c.interp_mod.set_selection(interp_index(s.interpolation_mod) as u32);
    c.amiga.set_selection(AMIGA.iter().position(|(v, _)| *v == s.amiga).unwrap_or(0) as u32);
    c.crossfeed.set_value(s.crossfeed);
    c.normalize.set_value(s.normalize);
}

/// Eine Klangeinstellung ändern: sofort hörbar machen und das Profilfeld nachführen
fn change_sound(rc: &AppRc, ctl: &SoundCtl, f: impl FnOnce(&mut Settings)) {
    with(rc, |a| {
        f(&mut a.p.settings);
        a.p.settings_changed();
        a.sync_menus();
        ctl.profile.set_selection(profile_index(&a.p.settings));
    });
}

fn sound_dialog(rc: &AppRc, frame: Frame) {
    let Ok(snapshot) = rc.try_borrow().map(|a| a.p.settings.clone()) else { return };
    let dlg = Dialog::builder(&frame, t("Klangeinstellungen")).build();
    let dip = |v: i32| dlg.from_dip_int(v);

    let root = BoxSizer::builder(Orientation::Vertical).build();
    let intro = StaticText::builder(&dlg)
        .with_label(t("Änderungen sind sofort hörbar. „Abbrechen“ stellt den vorherigen Klang wieder her."))
        .build();
    root.add(&intro, 0, SizerFlag::All, dip(10));

    let grid = FlexGridSizer::builder(0, 3).with_vgap(dip(6)).with_hgap(dip(10)).build();
    grid.add_growable_col(1, 1);
    let add_label = |text: &str| {
        let l = StaticText::builder(&dlg).with_label(text).build();
        grid.add(&l, 0, SizerFlag::AlignCenterVertical, 0);
    };
    let add_slider = |def: &SliderDef| {
        add_label(t(def.label));
        let s = Slider::builder(&dlg)
            .with_min_value(def.min)
            .with_max_value(def.max)
            .with_value(def.min)
            .with_natural_keys(true)
            .build();
        s.set_min_size(Size::new(dip(260), -1));
        s.set_accessibility_label(&plain(t(def.label)).trim_end_matches(':').to_string());
        grid.add(&s, 1, SizerFlag::Expand | SizerFlag::AlignCenterVertical, 0);
        let t = StaticText::builder(&dlg).with_label("").build();
        t.set_min_size(Size::new(dip(90), -1));
        grid.add(&t, 0, SizerFlag::AlignCenterVertical, 0);
        (s, t)
    };
    let add_choice = |label: &str, items: Vec<String>| {
        add_label(label);
        let c = Choice::builder(&dlg).with_choices(items).build();
        c.set_accessibility_label(&plain(label).trim_end_matches(':').to_string());
        grid.add(&c, 0, SizerFlag::AlignCenterVertical, 0);
        grid.add_spacer(1);
        c
    };
    let add_check = |label: &str| {
        grid.add_spacer(1);
        let c = CheckBox::builder(&dlg).with_label(label).build();
        grid.add(&c, 0, SizerFlag::AlignCenterVertical, 0);
        grid.add_spacer(1);
        c
    };

    // Reihenfolge = Tab-Reihenfolge
    let profile = add_choice(
        t("Klang&profil:"),
        vec![t("Wie im Video").into(), t("Original (unbearbeitet)").into(), t("Benutzerdefiniert").into()],
    );
    let s_bass = add_slider(&SOUND_SLIDERS[0]);
    let s_mid = add_slider(&SOUND_SLIDERS[1]);
    let s_treble = add_slider(&SOUND_SLIDERS[2]);
    let interp_items: Vec<String> = INTERPOLATION.iter().map(|(_, l)| plain(t(l))).collect();
    let s_stereo = add_slider(&SOUND_SLIDERS[3]);
    let interp = add_choice(t("&Interpolation (außer MOD):"), interp_items.clone());
    let s_stereo_mod = add_slider(&SOUND_SLIDERS[4]);
    let interp_mod = add_choice(t("I&nterpolation bei MOD (nur ohne Amiga-Klang):"), interp_items);
    let amiga = add_choice(t("&Amiga-Klang (nur MOD):"), AMIGA.iter().map(|(_, l)| plain(t(l))).collect());
    let crossfeed = add_check(t("Kopfhörer-&Crossfeed (mildert hart links oder rechts liegende Kanäle)"));
    let s_reverb = add_slider(&SOUND_SLIDERS[5]);
    let s_room = add_slider(&SOUND_SLIDERS[6]);
    let normalize = add_check(t("Lautstärke an&gleichen wie bei YouTube (−14 LUFS, mit Limiter)"));
    let s_preamp = add_slider(&SOUND_SLIDERS[7]);
    let s_tempo = add_slider(&SOUND_SLIDERS[8]);
    let s_pitch = add_slider(&SOUND_SLIDERS[9]);
    add_label(t("Lautheit des Titels:"));
    let info = StaticText::builder(&dlg).with_label("").build();
    grid.add(&info, 0, SizerFlag::AlignCenterVertical, 0);
    grid.add_spacer(1);
    root.add_sizer(&grid, 1, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right, dip(10));

    let buttons = BoxSizer::builder(Orientation::Horizontal).build();
    let ok = Button::builder(&dlg).with_id(ID_OK).with_label("OK").build();
    let cancel = Button::builder(&dlg).with_id(ID_CANCEL).with_label(t("Abbrechen")).build();
    ok.set_default();
    buttons.add_stretch_spacer(1);
    buttons.add(&ok, 0, SizerFlag::Right, dip(6));
    buttons.add(&cancel, 0, SizerFlag::empty(), 0);
    root.add_sizer(&buttons, 0, SizerFlag::Expand | SizerFlag::All, dip(10));

    let ctl = SoundCtl {
        profile,
        sliders: [s_bass, s_mid, s_treble, s_stereo, s_stereo_mod, s_reverb, s_room, s_preamp, s_tempo, s_pitch],
        interp,
        interp_mod,
        amiga,
        crossfeed,
        normalize,
    };
    fill_sound(&ctl, &snapshot);

    for ((slider, text), def) in ctl.sliders.into_iter().zip(SOUND_SLIDERS) {
        let h = rc.clone();
        slider.on_slider(move |e| {
            let v = e.get_value();
            show_slider_value(&slider, &text, def.unit, v);
            change_sound(&h, &ctl, |s| (def.set)(s, v));
        });
    }
    {
        let h = rc.clone();
        profile.on_selection_changed(move |e| {
            let p = match e.get_selection() {
                Some(0) => Profile::Video,
                Some(1) => Profile::Original,
                _ => return,
            };
            with(&h, |a| {
                a.p.settings.apply_profile(p);
                a.p.settings_changed();
                a.sync_menus();
                fill_sound(&ctl, &a.p.settings);
            });
        });
        let h = rc.clone();
        interp.on_selection_changed(move |e| {
            if let Some(&(v, _)) = e.get_selection().and_then(|i| INTERPOLATION.get(i as usize)) {
                change_sound(&h, &ctl, |s| s.interpolation = v);
            }
        });
        let h = rc.clone();
        interp_mod.on_selection_changed(move |e| {
            if let Some(&(v, _)) = e.get_selection().and_then(|i| INTERPOLATION.get(i as usize)) {
                change_sound(&h, &ctl, |s| s.interpolation_mod = v);
            }
        });
        let h = rc.clone();
        amiga.on_selection_changed(move |e| {
            if let Some(&(v, _)) = e.get_selection().and_then(|i| AMIGA.get(i as usize)) {
                change_sound(&h, &ctl, |s| s.amiga = v.to_string());
            }
        });
        let h = rc.clone();
        crossfeed.on_toggled(move |e| {
            let on = e.is_checked();
            change_sound(&h, &ctl, |s| s.crossfeed = on);
        });
        let h = rc.clone();
        normalize.on_toggled(move |e| {
            let on = e.is_checked();
            change_sound(&h, &ctl, |s| s.normalize = on);
        });
    }

    with(rc, |a| {
        a.sound_info_text = a.p.loudness_info();
        info.set_label(&a.sound_info_text);
        a.sound_info = Some(info);
    });
    dlg.set_sizer_and_fit(root, true);
    dlg.centre();
    let res = dlg.show_modal();
    with(rc, |a| {
        a.sound_info = None;
        if res == ID_OK {
            a.p.mark_dirty();
            a.message(t("Klangeinstellungen übernommen."), false);
        } else {
            a.p.settings.copy_sound_from(&snapshot);
            a.p.settings_changed();
            a.sync_menus();
            a.message(t("Klangeinstellungen verworfen, vorheriger Klang wiederhergestellt."), true);
        }
    });
    dlg.destroy();
}

/// Rückfrage mit Ja und Nein (vorgewählt)
fn ask_yes_no(frame: Frame, text: &str, caption: &str) -> bool {
    let dlg = MessageDialog::builder(&frame, text, caption)
        .with_style(MessageDialogStyle::YesNo | MessageDialogStyle::NoDefault | MessageDialogStyle::IconQuestion)
        .build();
    // Sonst stünden dort die Knöpfe in der Sprache von Windows
    dlg.set_yes_no_labels(t("&Ja"), t("&Nein"));
    dlg.show_modal() == ID_YES
}

fn message_box(frame: Frame, text: &str, caption: &str) {
    let dlg = MessageDialog::builder(&frame, text, caption)
        .with_style(MessageDialogStyle::OK | MessageDialogStyle::IconInformation)
        .build();
    dlg.show_modal();
}

fn about_text() -> String {
    tf!("MOD Player {}\n\nSpielt Tracker-Module (MOD, S3M, XM, IT und {} weitere Formate) in derselben Qualität wie die bekannten Web-Player.\n\nWiedergabe: libopenmpt {}\nOberfläche: wxWidgets über wxDragon (native Windows-Steuerelemente)\n\nTastenkürzel: F1", env!("CARGO_PKG_VERSION"), openmpt::supported_extensions().len().saturating_sub(4), openmpt::library_version())
}

fn add_files(rc: &AppRc, frame: Frame) {
    let Ok((dir, exts)) = rc.try_borrow().map(|a| (a.p.settings.last_dir.clone(), a.p.ext_list.clone())) else {
        return;
    };
    let pattern: Vec<String> = exts.iter().map(|e| format!("*.{e}")).collect();
    let wildcard = tf!("Tracker-Module und ZIP-Archive|{};*.zip|Alle Dateien (*.*)|*.*", pattern.join(";"));
    let mut b = FileDialog::builder(&frame)
        .with_message(t("Module hinzufügen"))
        .with_wildcard(&wildcard)
        .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist | FileDialogStyle::Multiple);
    if let Some(d) = &dir {
        b = b.with_default_dir(&d.to_string_lossy());
    }
    let dlg = b.build();
    if dlg.show_modal() != ID_OK {
        return;
    }
    let paths: Vec<PathBuf> = dlg.get_paths().into_iter().map(PathBuf::from).collect();
    with(rc, |a| {
        if let Some(parent) = paths.first().and_then(|p| p.parent()) {
            a.p.settings.last_dir = Some(parent.to_path_buf());
        }
        a.add(&paths, false);
    });
}

/// Entf: den ausgewählten Titel entfernen, einen Ordner mit mehreren Titeln erst nach Rückfrage
fn remove_selected(rc: &AppRc, frame: Frame) {
    let Ok(ask) = rc.try_borrow().map(|a| a.remove_question()) else { return };
    if let Some(text) = ask {
        if !ask_yes_no(frame, &text, t("Titelliste")) {
            return;
        }
    }
    with(rc, |a| a.remove_node());
}

/// Beschriftung eines Ordners im Baum: Name und Zahl aller Titel darin
fn folder_label(name: &str, files: usize) -> String {
    if files == 1 {
        tf!("{}, 1 Titel", name)
    } else {
        tf!("{}, {} Titel", name, files)
    }
}

fn add_folder(rc: &AppRc, frame: Frame) {
    let Ok(dir) = rc.try_borrow().map(|a| a.p.settings.last_dir.clone()) else { return };
    let start = dir.map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let dlg = DirDialog::builder(&frame, t("Ordner mit Modulen hinzufügen"), &start).build();
    if dlg.show_modal() != ID_OK {
        return;
    }
    let Some(path) = dlg.get_path().map(PathBuf::from) else { return };
    with(rc, |a| {
        a.p.settings.last_dir = Some(path.clone());
        a.add(&[path], false);
    });
}

fn clear_list(rc: &AppRc, frame: Frame) {
    let Ok((all, hidden)) = rc.try_borrow().map(|a| (a.p.entries.len(), a.p.hidden_count())) else { return };
    if all == 0 {
        return;
    }
    let text = if hidden == 0 {
        t("Alle Titel aus der Liste entfernen?\n\nDie Dateien selbst bleiben erhalten.").to_string()
    } else {
        tf!("Alle Titel aus der Liste entfernen, auch die ausgeblendeten ({}), die gerade nicht gefunden werden?\n\nDie Dateien selbst bleiben erhalten.", hidden)
    };
    if !ask_yes_no(frame, &text, t("Liste leeren")) {
        return;
    }
    with(rc, |a| {
        a.searches.clear();
        a.p.clear();
        a.rebuild_list(None);
        a.show_now_playing();
        a.message(t("Titelliste geleert."), true);
    });
}

fn goto_position(rc: &AppRc, frame: Frame) {
    let Ok(Some((pos, dur))) = rc.try_borrow().map(|a| a.p.position()) else { return };
    let dlg = TextEntryDialog::builder(
        &frame,
        &tf!("Zeit eingeben, z. B. 1:30 (Länge {}):", fmt_time(dur)),
        t("Gehe zu Position"),
    )
    .with_default_value(&fmt_time(pos))
    .build();
    if dlg.show_modal() != ID_OK {
        return;
    }
    let text = dlg.get_value().unwrap_or_default();
    with(rc, |a| match parse_time(&text) {
        Some(s) => {
            a.p.seek_to(s);
            a.sync_pos_slider(false);
            a.announce(&format!("Position {}", speak_time(s.min(dur))));
        }
        None => a.message(t("Ungültige Zeitangabe. Beispiel: 1:30"), true),
    });
}

/// „90“, „1:30“ oder „1:02:03“ → Sekunden
fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    if s.is_empty() {
        return None;
    }
    let mut total = 0.0;
    for part in s.split(':') {
        let v: f64 = part.trim().parse().ok()?;
        if v < 0.0 {
            return None;
        }
        total = total * 60.0 + v;
    }
    Some(total)
}

impl App {
    fn announce(&self, text: &str) {
        a11y::announce(self.hwnd, text);
    }

    /// Meldung in der Statusleiste, auf Wunsch auch angesagt
    fn message(&mut self, text: &str, speak: bool) {
        self.message = Some((text.to_string(), Instant::now()));
        self.update_status_bar();
        if speak {
            self.announce(text);
        }
    }

    // ---------- Titelliste ----------

    /// Der Titel, auf den sich Befehle für einen einzelnen Titel beziehen: der ausgewählte, bei
    /// einem Ordner sein erster
    fn selected_entry(&self) -> Option<usize> {
        self.ptree.selected().and_then(|n| self.ptree.entries_under(n).first().copied())
    }

    /// Den Titel eines Knotens abspielen, bei einem Ordner seinen ersten. Die Auswahl geht dann
    /// auf diesen Titel, damit der Bildschirmleser nennt, was läuft.
    fn play_node(&mut self, n: usize) {
        let folder = self.ptree.node(n).is_some_and(|x| matches!(x.kind, playtree::Kind::Folder { .. }));
        if let Some(&i) = self.ptree.entries_under(n).first() {
            self.play_entry(i, folder, folder);
        }
    }

    /// Steht der Titel in der Liste (vorhanden und von der Suche nicht ausgeblendet)?
    fn is_visible(&self, e: &Entry) -> bool {
        self.matches(e, &self.filter.trim().to_lowercase())
    }

    fn matches(&self, e: &Entry, needle: &str) -> bool {
        !e.missing && (!self.p.settings.only_favorites || e.favorite) && (needle.is_empty() || e.name.to_lowercase().contains(needle) || e.title.to_lowercase().contains(needle))
    }

    /// Fehlende Titel aus- und wieder vorhandene einblenden
    fn refresh_view(&mut self) {
        let keep = self.ptree.keep_after(|i| !self.is_visible(&self.p.entries[i]));
        self.rebuild_list(keep);
    }

    /// Ergebnis einer Prüfung anzeigen und auf Wunsch ansagen
    fn apply_check(&mut self, c: Check) {
        if c.back + c.gone > 0 {
            self.refresh_view();
        }
        if c.report {
            let text = match (c.back, c.hidden) {
                (0, 0) => t("Liste aktualisiert, kein Titel fehlt.").to_string(),
                (_, 0) => tf!("Liste aktualisiert. Wieder da: {}. Kein Titel fehlt mehr.", c.back),
                _ => tf!("Liste aktualisiert. Wieder da: {}. Ausgeblendet, weil nicht gefunden: {}.", c.back, c.hidden),
            };
            self.message(&text, true);
        } else if c.gone > 0 {
            self.message(&tf!("Ausgeblendet, weil nicht gefunden: {}. F5 prüft erneut.", c.hidden), false);
        }
    }

    fn entry_status(&self, i: usize) -> &'static str {
        if self.p.current == Some(i) && self.p.now.is_some() {
            if self.p.is_paused() {
                t("pausiert")
            } else {
                t("läuft")
            }
        } else if self.p.entries[i].error {
            t("Fehler")
        } else {
            ""
        }
    }

    /// Beschriftung eines Titels im Baum: Datei, Songtitel, Dauer, Format und Status, soweit
    /// bekannt
    fn entry_label(&self, i: usize) -> String {
        let Some(e) = self.p.entries.get(i) else { return String::new() };
        let parts = [
            e.name.clone(),
            e.title.clone(),
            e.duration.map(fmt_time).unwrap_or_default(),
            e.ext.clone(),
            if e.favorite { t("Favorit").to_string() } else { String::new() },
            if e.queue > 0 { tf!("Warteschlange {}", e.queue) } else { String::new() },
            self.entry_status(i).to_string(),
        ];
        parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")
    }

    /// Beschriftung des Titels `i` auffrischen; nur wenn sie sich ändert, damit Bildschirmleser
    /// keine unnötigen Meldungen bekommen
    fn fill_row(&mut self, i: usize) {
        let text = self.entry_label(i);
        self.ptree.set_label(i, &text);
    }

    /// Baum neu aufbauen (nach Suche, Hinzufügen, Entfernen); `keep` bleibt ausgewählt, wenn
    /// sichtbar. Während einer Suche ist alles aufgeklappt, danach wieder wie vorher.
    fn rebuild_list(&mut self, keep: Option<Sel>) {
        let needle = self.filter.trim().to_lowercase();
        self.view = (0..self.p.entries.len()).filter(|&i| self.matches(&self.p.entries[i], &needle)).collect();
        let labels: Vec<String> = self.view.iter().map(|&i| self.entry_label(i)).collect();
        let entries = &self.p.entries;
        let items: Vec<(usize, &Path, String)> =
            self.view.iter().zip(labels).map(|(&i, l)| (i, entries[i].path.as_path(), l)).collect();
        let searching = !self.filter.trim().is_empty();
        self.ptree.rebuild(&items, &self.p.roots, folder_label, searching, keep.as_ref());
        self.update_status_bar();
    }

    /// Titelliste sortieren (Kontextmenü; Sortierung und Richtung aus den Einstellungen): den
    /// gewählten Ordner mit allen Unterordnern, bei einem Titel seinen Ordner, auf der obersten
    /// Ebene oder mit `whole` die ganze Liste. Die Auswahl bleibt beim selben Eintrag.
    fn sort_list(&mut self, whole: bool) {
        let k = SORTS.iter().position(|s| s.0 == self.p.settings.playlist_sort).unwrap_or(0);
        let desc = self.p.settings.playlist_sort_desc;
        let folder = if whole { None } else { self.ptree.selected().and_then(|n| self.ptree.folder_of(n)) };
        let keep = self.ptree.selection();
        let map = self.p.sort(folder.as_ref().map(|f| f.0.as_path()), SORTS[k].0, desc);
        self.p.mark_dirty();
        self.rebuild_list(keep.and_then(|s| s.remap(&map)));
        let scope = match &folder {
            Some((_, name)) => tf!("Ordner {}", name),
            None => t("ganze Liste").to_string(),
        };
        let dir = if desc { t("absteigend") } else { t("aufsteigend") };
        self.message(&tf!("Sortiert {}, {}: {}.", t(SORTS[k].2), dir, scope), true);
    }

    /// Wählt den Titel im Baum aus, falls ihn die Suche nicht ausblendet
    fn select_entry(&mut self, i: usize) -> bool {
        self.ptree.select_entry(i)
    }

    fn refresh_changed_rows(&mut self) {
        // Beim Weiterschalten verschwundene Titel ausblenden
        if self.p.take_hidden() > 0 {
            self.refresh_view();
            let text = tf!("Ausgeblendet, weil nicht gefunden: {}. F5 prüft erneut.", self.p.hidden_count());
            self.message(&text, false);
        }
        // Nach dem Einlesen großer Ordner können es sehr viele sein: das Fenster bleibt bedienbar
        let list = self.p.take_changed();
        let start = Instant::now();
        for (k, &i) in list.iter().enumerate() {
            if k >= 50 && start.elapsed() > Duration::from_millis(12) {
                self.p.keep_changed(&list[k..]);
                break;
            }
            self.fill_row(i);
        }
    }

    /// Dateien und Ordner hinzufügen. Gesucht wird im Hintergrund; kleine Ordner sind so schnell
    /// fertig, dass es hier gleich weitergeht, bei großen übernimmt der Zeitgeber.
    /// `play`: das Gefundene spielen, auch wenn schon etwas läuft.
    fn add(&mut self, paths: &[PathBuf], play: bool) {
        let search = self.p.search(paths);
        if self.searches.is_empty() {
            if let Ok(f) = search.rx.recv_timeout(Duration::from_millis(200)) {
                let r = self.p.add_found(f);
                self.after_add(r, play, false);
                return;
            }
        }
        self.searches.push_back((search, play));
        self.search_next = Instant::now() + Duration::from_secs(5);
        self.message_later(t("Ordner wird durchsucht … Escape bricht ab."));
    }

    /// Laufende Suchen abbrechen; `false`, wenn keine läuft
    fn stop_search(&mut self) -> bool {
        if self.searches.is_empty() {
            return false;
        }
        self.searches.clear();
        self.later.clear();
        self.message(t("Suche im Ordner abgebrochen."), true);
        true
    }

    fn search_tick(&mut self) {
        let Some((s, play)) = self.searches.front() else { return };
        if let Ok(f) = s.rx.try_recv() {
            // Nach langer Suche nicht unterbrechen, was inzwischen läuft
            let play = *play && !(s.is_long() && self.p.is_playing());
            self.searches.pop_front();
            self.search_next = Instant::now() + Duration::from_secs(5);
            let r = self.p.add_found(f);
            self.after_add(r, play, true);
        } else if Instant::now() >= self.search_next {
            let text = tf!("Ordner wird durchsucht, bisher {} Module.", s.count());
            self.search_next = Instant::now() + Duration::from_secs(10);
            self.message_later(&text);
        }
    }

    /// Meldung zu einer Suche: sofort in der Statusleiste, angesagt im nächsten ruhigen Moment
    fn message_later(&mut self, text: &str) {
        self.message(text, false);
        self.later.set(text.to_string());
    }

    /// `waited`: Die Suche dauerte so lange, dass sie angekündigt wurde
    fn after_add(&mut self, r: AddResult, play_first: bool, waited: bool) {
        self.later.clear();
        if r.found == 0 {
            let text = t("Keine unterstützten Moduldateien gefunden.");
            if waited {
                self.message_later(text);
            } else {
                self.message(text, true);
            }
            return;
        }
        // Neue Titel kommen in ihren Ordner im Baum; die Nummern haben sich dabei geändert
        let keep = self.ptree.selection().and_then(|k| k.remap(&r.map));
        self.rebuild_list(keep);
        let will_play = r.first.is_some() && (play_first || !self.p.is_loaded());
        let text = match r.added {
            0 => t("Die Titel sind bereits in der Liste.").to_string(),
            1 => t("1 Titel hinzugefügt.").to_string(),
            n => tf!("{} Titel hinzugefügt.", n),
        };
        self.message(&text, !will_play && !waited);
        if let (true, Some(first)) = (will_play, r.first) {
            self.play_entry(first, true, !waited);
        }
        if waited {
            // Die Zahl der Titel auch dann, wenn gleich der erste spielt
            let title = self.p.loaded().filter(|_| will_play).map(|i| self.p.entries[i].display_title());
            self.later.set(title.map_or(text.clone(), |n| format!("{text} {n}")));
        }
    }

    /// Rückfrage vor dem Entfernen, nur bei einem Ordner mit mehreren Titeln
    fn remove_question(&self) -> Option<String> {
        let n = self.ptree.selected()?;
        let node = self.ptree.node(n)?;
        let count = self.ptree.entries_under(n).len();
        match node.kind {
            playtree::Kind::Folder { .. } if count > 1 => Some(tf!("Den Ordner „{}“ mit {} Titeln aus der Liste entfernen?\n\nDie Dateien selbst bleiben erhalten.", node.name, count)),
            _ => None,
        }
    }

    /// Den ausgewählten Titel aus der Liste nehmen, bei einem Ordner alle Titel darin
    fn remove_node(&mut self) {
        let Some(n) = self.ptree.selected() else {
            self.message(t("Kein Titel ausgewählt."), true);
            return;
        };
        let mut gone = self.ptree.entries_under(n);
        gone.sort_unstable();
        if gone.is_empty() {
            self.message(t("Kein Titel ausgewählt."), true);
            return;
        }
        let folder = self.ptree.node(n).and_then(|x| match x.kind {
            playtree::Kind::Folder { .. } => Some(x.name.clone()),
            playtree::Kind::File(_) => None,
        });
        let text = match (&folder, gone.as_slice()) {
            (Some(name), [_]) => tf!("Ordner „{}“ mit 1 Titel aus der Liste entfernt.", name),
            (Some(name), _) => tf!("Ordner „{}“ mit {} Titeln aus der Liste entfernt.", name, gone.len()),
            (None, [i]) => tf!("„{}“ aus der Liste entfernt.", self.p.entries[*i].name),
            (None, _) => tf!("{} Titel aus der Liste entfernt.", gone.len()),
        };
        let is_gone = |i: usize| gone.binary_search(&i).is_ok();
        let was_current = self.p.current.is_some_and(is_gone);
        let keep = self.ptree.keep_after(is_gone);
        let before = self.p.entries.len();
        self.p.remove_many(&gone);
        let map: Vec<usize> = (0..before).map(|i| i - gone.partition_point(|&g| g < i)).collect();
        self.rebuild_list(keep.and_then(|k| k.remap(&map)));
        if was_current {
            self.show_now_playing();
        }
        self.message(&text, true);
    }

    // ---------- Wiedergabe ----------

    fn play_entry(&mut self, i: usize, move_selection: bool, announce: bool) {
        match self.p.play(i) {
            Ok(()) => self.after_track_change(move_selection, announce),
            Err(e) => {
                self.refresh_changed_rows();
                let Some(entry) = self.p.entries.get(i) else { return };
                let text = if entry.missing {
                    tf!("„{}“ wurde nicht gefunden und ist jetzt ausgeblendet. F5 prüft erneut.", entry.name)
                } else {
                    tf!("„{}“ konnte nicht geladen werden: {}", entry.name, e)
                };
                self.message(&text, true);
            }
        }
    }

    fn after_track_change(&mut self, move_selection: bool, announce: bool) {
        self.refresh_changed_rows();
        self.show_now_playing();
        let Some(c) = self.p.current else { return };
        let list_focused = self.w.tree.has_focus();
        let moved = move_selection && self.select_entry(c);
        // Bewegt sich der Fokus in der Liste, liest der Bildschirmleser den Titel ohnehin vor.
        if announce && !(moved && list_focused) {
            let mut text = self.p.entries[c].display_title().to_string();
            if let Some(np) = &self.p.now {
                if !np.artist.is_empty() {
                    text += &tf!(" von {}", np.artist);
                }
                if np.subsongs > 1 {
                    text += &tf!(", {} Unterlieder", np.subsongs);
                }
            }
            self.announce(&text);
        }
    }

    fn play_pause(&mut self) {
        if self.p.is_loaded() {
            let paused = self.p.toggle_pause();
            self.refresh_changed_rows();
            self.update_transport();
            self.announce(if paused { t("Pause") } else { t("Wiedergabe") });
        } else if let Some(i) =
            self.selected_entry().or(self.p.current.filter(|&c| self.ptree.has_entry(c))).or(self.view.first().copied())
        {
            self.play_entry(i, false, true);
        } else if self.p.hidden_count() > 0 {
            self.message(t("Kein Titel der Liste ist gerade da. F5 prüft erneut."), true);
        } else {
            self.message(t("Die Titelliste ist leer. Mit Strg+O Dateien hinzufügen."), true);
        }
    }

    fn seek_cmd(&mut self, delta: f64) {
        if !self.p.is_loaded() {
            return;
        }
        self.p.seek_by(delta);
        let focused = self.w.pos_slider.has_focus();
        self.sync_pos_slider(focused);
        if !focused {
            if let Some((pos, _)) = self.p.position() {
                self.announce(&speak_time(pos));
            }
        }
    }

    fn say_status(&self) {
        let text = match (&self.p.now, self.p.current, self.p.position()) {
            (Some(np), Some(c), Some((pos, dur))) => {
                let mut name = self.p.entries[c].display_title().to_string();
                if !np.artist.is_empty() {
                    name += &tf!(" von {}", np.artist);
                }
                let state = if self.p.is_paused() { t("Pausiert") } else { t("Läuft") };
                tf!(
                    "{}. {}, {} von {}. Titel {} von {}. Lautstärke {} Prozent{}.",
                    name,
                    state,
                    speak_time(pos),
                    speak_time(dur),
                    self.p.entries[..=c].iter().filter(|e| !e.missing).count(),
                    self.p.visible_count(),
                    (self.p.settings.volume * 100.0).round(),
                    if self.p.is_muted() { t(", stumm") } else { "" }
                )
            }
            _ => tf!("Keine Wiedergabe. {} Titel in der Liste.", self.p.visible_count()),
        };
        let text = match self.searches.front() {
            Some((s, _)) => format!("{} {text}", tf!("Ordner wird durchsucht, bisher {} Module.", s.count())),
            None => text,
        };
        self.announce(&text);
    }

    fn command(&mut self, id: i32) {
        match id {
            ID_PLAY_PAUSE => self.play_pause(),
            ID_PLAY_SELECTED => {
                if let Some(n) = self.ptree.selected() {
                    self.play_node(n);
                }
            }
            ID_STOP => {
                if self.p.is_loaded() {
                    self.p.stop();
                    self.refresh_changed_rows();
                    self.show_now_playing();
                    self.announce(t("Gestoppt"));
                }
            }
            ID_NEXT => match self.p.play_next(false) {
                Some(_) => self.after_track_change(true, true),
                None => {
                    self.refresh_changed_rows();
                    self.show_now_playing();
                    self.message(t("Kein abspielbarer Titel gefunden."), true);
                }
            },
            ID_PREV => match self.p.play_prev() {
                Prev::Restarted => {
                    self.sync_pos_slider(false);
                    self.announce(t("Titelanfang"));
                }
                Prev::Played => self.after_track_change(true, true),
                Prev::Failed(i, e) => {
                    self.refresh_changed_rows();
                    let name = self.p.entries.get(i).map(|e| e.name.clone()).unwrap_or_default();
                    self.message(&tf!("„{}“ konnte nicht geladen werden: {}", name, e), true);
                }
                Prev::Nothing => {}
            },
            ID_FORWARD => self.seek_cmd(10.0),
            ID_BACKWARD => self.seek_cmd(-10.0),
            ID_SAY_STATUS => self.say_status(),
            ID_REPEAT_OFF => self.set_repeat(RepeatMode::Off),
            ID_REPEAT_ALL => self.set_repeat(RepeatMode::All),
            ID_REPEAT_ONE => self.set_repeat(RepeatMode::One),
            ID_REPEAT_CYCLE => self.set_repeat(match self.p.settings.repeat {
                RepeatMode::Off => RepeatMode::All,
                RepeatMode::All => RepeatMode::One,
                RepeatMode::One => RepeatMode::Off,
            }),
            ID_SHUFFLE => {
                let on = !self.p.settings.shuffle;
                self.p.settings.shuffle = on;
                self.p.mark_dirty();
                self.m.shuffle.check(on);
                self.announce(if on { t("Zufällige Reihenfolge an") } else { t("Zufällige Reihenfolge aus") });
            }
            ID_RESUME => {
                let on = !self.p.settings.resume;
                self.p.settings.resume = on;
                self.p.mark_dirty();
                self.m.resume.check(on);
                self.announce(if on { t("Weitermachen beim Start an") } else { t("Weitermachen beim Start aus") });
            }
            ID_UPDATE => self.update_start(true),
            ID_UPDATE_AUTO => self.update_toggle(),
            ID_MEDIA_KEYS => {
                let on = !self.p.settings.media_keys;
                self.p.settings.media_keys = on;
                self.p.mark_dirty();
                self.m.media_keys.check(on);
                self.announce(if on { t("Medientasten auch im Hintergrund") } else { t("Medientasten nur in diesem Fenster") });
            }
            ID_SUBSONG_NEXT => self.step_subsong(1),
            ID_SUBSONG_PREV => self.step_subsong(-1),
            ID_SUBSONGS_ALL => {
                let on = !self.p.settings.subsongs_all;
                self.p.settings.subsongs_all = on;
                self.p.mark_dirty();
                self.m.subsongs_all.check(on);
                self.announce(if on { t("Alle Unterlieder nacheinander") } else { t("Nur das erste oder gewählte Unterlied") });
            }
            ID_FAVORITE => self.toggle_favorite(),
            ID_ONLY_FAVORITES => self.toggle_only_favorites(),
            ID_QUEUE => self.toggle_queue(),
            ID_QUEUE_CLEAR => self.clear_queue(),
            ID_VOL_UP => self.step_volume(5),
            ID_VOL_DOWN => self.step_volume(-5),
            ID_MUTE => {
                let muted = !self.p.is_muted();
                self.p.set_muted(muted);
                self.m.mute.check(muted);
                self.update_status_bar();
                self.announce(if muted { t("Stumm") } else { t("Ton an") });
            }
            id if (ID_INTERP..ID_INTERP + INTERPOLATION.len() as i32).contains(&id) => {
                let (v, label) = INTERPOLATION[(id - ID_INTERP) as usize];
                self.p.settings.interpolation = v;
                self.sound_changed(&tf!("Interpolation außer MOD: {}", plain(t(label))));
            }
            id if (ID_STEREO..ID_STEREO + STEREO.len() as i32).contains(&id) => {
                let (v, label) = STEREO[(id - ID_STEREO) as usize];
                self.p.settings.stereo_separation = v;
                self.sound_changed(&tf!("Stereobreite außer MOD: {}", plain(t(label))));
            }
            id if (ID_INTERP_MOD..ID_INTERP_MOD + INTERPOLATION.len() as i32).contains(&id) => {
                let (v, label) = INTERPOLATION[(id - ID_INTERP_MOD) as usize];
                self.p.settings.interpolation_mod = v;
                self.sound_changed(&tf!("Interpolation bei MOD: {}", plain(t(label))));
            }
            id if (ID_STEREO_MOD..ID_STEREO_MOD + STEREO.len() as i32).contains(&id) => {
                let (v, label) = STEREO[(id - ID_STEREO_MOD) as usize];
                self.p.settings.stereo_mod = v;
                self.sound_changed(&tf!("Stereobreite bei MOD: {}", plain(t(label))));
            }
            id if (ID_AMIGA..ID_AMIGA + AMIGA.len() as i32).contains(&id) => {
                let (v, label) = AMIGA[(id - ID_AMIGA) as usize];
                self.p.settings.amiga = v.to_string();
                self.sound_changed(&tf!("Amiga-Klang: {}", plain(t(label))));
            }
            ID_PROFILE_VIDEO => {
                self.p.settings.apply_profile(Profile::Video);
                self.sound_changed(t("Profil: Wie im Video"));
            }
            ID_PROFILE_ORIGINAL => {
                self.p.settings.apply_profile(Profile::Original);
                self.sound_changed(t("Profil: Original, unbearbeitet"));
            }
            ID_NORMALIZE => {
                let on = !self.p.settings.normalize;
                self.p.settings.normalize = on;
                self.sound_changed(if on { t("Lautstärkeausgleich an") } else { t("Lautstärkeausgleich aus") });
            }
            ID_CROSSFEED => {
                let on = !self.p.settings.crossfeed;
                self.p.settings.crossfeed = on;
                self.sound_changed(if on { t("Kopfhörer-Crossfeed an") } else { t("Kopfhörer-Crossfeed aus") });
            }
            ID_FOCUS_LIST => self.focus_list(),
            ID_FOCUS_SEARCH => {
                self.w.search.set_focus();
                self.w.search.select_all();
            }
            ID_FOCUS_INFO => self.w.info.set_focus(),
            ID_SHOW_CURRENT => self.show_current(),
            ID_VIEW_PATTERN => {
                self.p.settings.show_pattern = !self.p.settings.show_pattern;
                self.p.mark_dirty();
                self.apply_pattern_visibility();
            }
            ID_TREE_FULL_PATHS => {
                let on = !self.p.settings.tree_full_paths;
                self.p.settings.tree_full_paths = on;
                self.p.mark_dirty();
                self.m.full_paths.check(on);
                self.ptree.full_paths = on;
                let keep = self.ptree.selection();
                self.rebuild_list(keep);
                self.announce(if on { t("Ordner mit vollem Pfad") } else { t("Ordner nur mit Namen") });
            }
            ID_REFRESH => self.p.scan_all(true),
            ID_SORT_NAME..=ID_SORT_FORMAT => {
                self.p.settings.playlist_sort = SORTS[(id - ID_SORT_NAME) as usize].0.into();
                self.sort_list(false);
            }
            ID_SORT_ASC | ID_SORT_DESC => {
                self.p.settings.playlist_sort_desc = id == ID_SORT_DESC;
                self.sort_list(false);
            }
            ID_SORT_ALL => self.sort_list(true),
            ID_REVEAL => match self.ptree.selection() {
                Some(Sel::Folder(key)) => reveal(&crate::archive::on_disk(&key)),
                Some(Sel::File(i)) => {
                    if let Some(e) = self.p.entries.get(i) {
                        reveal(&crate::archive::on_disk(&e.path));
                    }
                }
                None => {}
            },
            _ => {}
        }
    }

    fn set_repeat(&mut self, mode: RepeatMode) {
        self.p.settings.repeat = mode;
        self.p.settings_changed();
        self.sync_menus();
        self.announce(match mode {
            RepeatMode::Off => t("Wiederholen: aus"),
            RepeatMode::All => t("Wiederholen: ganze Liste"),
            RepeatMode::One => t("Wiederholen: aktueller Titel"),
        });
    }

    fn sound_changed(&mut self, text: &str) {
        self.p.settings_changed();
        self.sync_menus();
        self.message(text, true);
    }

    /// Häkchen und Optionspunkte der Menüs an die Einstellungen anpassen
    fn sync_menus(&self) {
        let s = &self.p.settings;
        let rep = match s.repeat {
            RepeatMode::Off => 0,
            RepeatMode::All => 1,
            RepeatMode::One => 2,
        };
        self.m.repeat[rep].check(true);
        self.m.shuffle.check(s.shuffle);
        self.m.mute.check(self.p.is_muted());
        let k = match s.profile() {
            Some(Profile::Video) => 0,
            Some(Profile::Original) => 1,
            None => 2,
        };
        self.m.profile[k].check(true);
        self.m.normalize.check(s.normalize);
        self.m.crossfeed.check(s.crossfeed);
        self.m.interp[interp_index(s.interpolation)].check(true);
        self.m.interp_mod[interp_index(s.interpolation_mod)].check(true);
        self.m.stereo[stereo_index(s.stereo_separation)].check(true);
        self.m.stereo_mod[stereo_index(s.stereo_mod)].check(true);
        let k = AMIGA.iter().position(|(v, _)| *v == s.amiga).unwrap_or(0);
        self.m.amiga[k].check(true);
        self.m.pattern.check(s.show_pattern);
        self.m.full_paths.check(s.tree_full_paths);
        self.m.resume.check(s.resume);
        self.m.subsongs_all.check(s.subsongs_all);
        self.m.only_favorites.check(s.only_favorites);
        self.m.media_keys.check(s.media_keys);
        self.m.update_check.check(s.update_check);
    }

    // ---------- Medientasten ----------

    /// Eine Medientaste ausführen: als Tastendruck im eigenen Fenster (`own`) oder über die
    /// Mediensteuerung von Windows
    fn media_key(&mut self, id: i32, own: bool) {
        if self.media_echo.accept(id, own, Instant::now()) {
            self.command(id);
        }
    }

    /// Tasten der Mediensteuerung ausführen und ihr Titel, Zustand und Position melden
    fn media_tick(&mut self) {
        use media::{Command, Status};
        for c in self.media.as_ref().map(|m| m.commands()).unwrap_or_default() {
            match c {
                // Ein Kopfhörer kann einen veralteten Stand haben: „Pause“ setzt nie fort
                Command::Play if !self.p.is_playing() => self.media_key(ID_PLAY_PAUSE, false),
                Command::Pause if self.p.is_playing() => self.media_key(ID_PLAY_PAUSE, false),
                Command::Play | Command::Pause => {}
                Command::Stop => self.media_key(ID_STOP, false),
                Command::Next => self.media_key(ID_NEXT, false),
                Command::Previous => self.media_key(ID_PREV, false),
                Command::Seek(s) => {
                    self.p.seek_to(s);
                    self.sync_pos_slider(false);
                }
            }
        }
        let position = self.p.position();
        let status = match position {
            _ if !self.p.settings.media_keys => Status::Off,
            Some(_) if self.p.is_paused() => Status::Paused,
            Some(_) => Status::Playing,
            // Erst anmelden, wenn etwas geladen war: vorher gehören die Tasten anderen Programmen
            None if self.media_status == Status::Off => Status::Off,
            None => Status::Stopped,
        };
        if status != Status::Off && self.media.is_none() {
            self.media = media::Media::new(self.hwnd);
        }
        let Some(m) = &self.media else { return };
        if status != self.media_status {
            m.set_status(status);
            self.media_status = status;
            self.media_time = None;
        }
        if status == Status::Off {
            return;
        }
        if let (Some(np), Some(e)) = (&self.p.now, self.p.current.and_then(|c| self.p.entries.get(c))) {
            let title = (e.display_title().to_string(), np.artist.clone());
            if title != self.media_title {
                m.set_title(&title.0, &title.1);
                self.media_title = title;
                self.media_time = None;
            }
        }
        // Windows zählt selbst weiter; gemeldet wird alle paar Sekunden und nach einem Sprung
        if let Some((pos, dur)) = position {
            let expected = self.media_time.map(|(t, p)| (t, if status == Status::Playing { p + t.elapsed().as_secs_f64() } else { p }));
            if expected.is_none_or(|(t, p)| t.elapsed() > Duration::from_secs(5) || (p - pos).abs() > 1.5) {
                m.set_position(pos, dur);
                self.media_time = Some((Instant::now(), pos));
            }
        }
    }

    fn apply_pattern_visibility(&mut self) {
        let show = self.p.settings.show_pattern;
        self.w.pattern.show(show);
        self.w.vu.show(show);
        self.m.pattern.check(show);
        self.w.panel.layout();
    }

    fn focus_list(&mut self) {
        self.w.tree.set_focus();
        if self.ptree.selected().is_none() && !self.ptree.is_empty() {
            match self.p.current.filter(|&c| self.ptree.has_entry(c)) {
                Some(c) => {
                    self.ptree.select_entry(c);
                }
                None => self.ptree.select_node(0),
            }
        }
    }

    fn show_current(&mut self) {
        let Some(c) = self.p.current else {
            self.announce(t("Es läuft kein Titel."));
            return;
        };
        if !self.ptree.has_entry(c) && self.p.settings.only_favorites && !self.p.entries[c].favorite {
            self.toggle_only_favorites();
        }
        if !self.ptree.has_entry(c) && !self.filter.is_empty() {
            // Suche leeren, damit der Titel sichtbar wird
            self.filter.clear();
            self.w.search.change_value("");
            self.rebuild_list(Some(Sel::File(c)));
        }
        self.select_entry(c);
        self.w.tree.set_focus();
    }

    // ---------- Anzeige ----------

    fn show_now_playing(&mut self) {
        let w = self.w;
        match (&self.p.now, self.p.current.and_then(|c| self.p.entries.get(c))) {
            (Some(np), Some(e)) => {
                let head = if np.title.is_empty() { e.name.clone() } else { np.title.clone() };
                w.headline.set_label(&esc(&head));
                let file = e.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                let mut sub = Vec::new();
                if !np.artist.is_empty() {
                    sub.push(np.artist.clone());
                }
                sub.push(file);
                w.subline.set_label(&esc(&sub.join("   ·   ")));
                let mut tech = vec![np.format.clone(), tf!("{} Kanäle", np.channels)];
                if !np.tracker.is_empty() {
                    tech.push(np.tracker.clone());
                }
                w.techline.set_label(&esc(&tech.join("   ·   ")));

                let mut info = String::new();
                let mut line = |k: &str, v: &str| {
                    if !v.trim().is_empty() {
                        info += &format!("{k}: {v}\n");
                    }
                };
                line(t("Titel"), &np.title);
                line(t("Künstler"), &np.artist);
                line(t("Datei"), &e.name);
                line("Format", &np.format);
                line("Tracker", &np.tracker);
                line(t("Kanäle"), &np.channels.to_string());
                line("Orders", &np.orders.to_string());
                line(t("Dauer"), &fmt_time(np.duration));
                line(t("Unterlied"), &self.subsong_info());
                line(t("Pfad"), &np.path.display().to_string());
                info += t("\nNachricht und Samplenamen:\n");
                let msg = np.message.replace("\r\n", "\n").replace('\r', "\n");
                info += if msg.trim().is_empty() { t("(keine)") } else { msg.trim_end() };
                w.info.change_value(&info);
            }
            _ => {
                w.headline.set_label(t("Kein Titel geladen"));
                w.subline.set_label(if self.p.entries.is_empty() {
                    t("Mit Strg+O Dateien hinzufügen oder Dateien ins Fenster ziehen.")
                } else {
                    t("Titel in der Liste auswählen und die Eingabetaste drücken.")
                });
                w.techline.set_label("");
                w.info.change_value(t("Kein Titel geladen."));
            }
        }
        self.shown = (-1, -1);
        self.update_position();
        self.update_transport();
        w.panel.layout();
        w.pattern.refresh(true, None);
    }

    fn update_transport(&mut self) {
        let playing = self.p.is_playing();
        if self.play_label != Some(playing) {
            self.play_label = Some(playing);
            self.w.play_btn.set_label(if playing { t("&Pause") } else { t("Abs&pielen") });
        }
        let title = match self.p.current.and_then(|c| self.p.entries.get(c)) {
            Some(e) if self.p.now.is_some() => {
                if self.p.is_paused() {
                    tf!("{} (pausiert) – MOD Player", e.display_title())
                } else {
                    format!("{} – MOD Player", e.display_title())
                }
            }
            _ => "MOD Player".to_string(),
        };
        if title != self.title {
            self.w.frame.set_title(&title);
            self.title = title;
        }
        self.update_status_bar();
    }

    fn pos_text(&self) -> String {
        match self.p.position() {
            Some((pos, dur)) => tf!("{} von {}", speak_time(pos), speak_time(dur)),
            None => t("Kein Titel geladen").to_string(),
        }
    }

    fn update_position(&mut self) {
        let (pos, dur) = self.p.position().unwrap_or((0.0, 0.0));
        let key = (pos as i64, dur.ceil() as i64);
        if key == self.shown {
            return;
        }
        self.shown = key;
        let w = self.w;
        w.time_label.set_label(&format!("{} / {}", fmt_time(pos), fmt_time(dur)));
        let max = (dur.ceil() as i32).max(1);
        if max != self.pos_max {
            w.pos_slider.set_range(0, max);
            self.pos_max = max;
        }
        // Hat der Regler den Fokus, bleibt er ruhig: sonst würde jede Sekunde angesagt.
        if !w.pos_slider.has_focus() {
            w.pos_slider.set_value(pos as i32);
            w.pos_slider.set_accessibility_value(&self.pos_text());
        }
        self.update_status_bar();
    }

    /// Regler auf die echte Position setzen; `notify` meldet den neuen Wert dem Bildschirmleser.
    fn sync_pos_slider(&mut self, notify: bool) {
        let w = self.w;
        let pos = self.p.position().map(|(p, _)| p).unwrap_or(0.0);
        w.pos_slider.set_value(pos.round() as i32);
        w.pos_slider.set_accessibility_value(&self.pos_text());
        if notify {
            Accessible::notify_event(EVENT_OBJECT_VALUECHANGE, &w.pos_slider, AccObjectType::Client, 0);
        }
        self.shown = (-1, -1);
        self.update_position();
    }

    fn pos_key(&mut self, code: i32) -> bool {
        let Some((pos, dur)) = self.p.position() else {
            // Ohne Titel gibt es nichts zu verschieben; Pfeiltasten nicht an den Regler geben.
            return matches!(code, WXK_LEFT | WXK_RIGHT | WXK_UP | WXK_DOWN | WXK_PAGEUP | WXK_PAGEDOWN | WXK_HOME | WXK_END);
        };
        let target = match code {
            WXK_LEFT | WXK_DOWN => pos - 5.0,
            WXK_RIGHT | WXK_UP => pos + 5.0,
            WXK_PAGEDOWN => pos - 30.0,
            WXK_PAGEUP => pos + 30.0,
            WXK_HOME => 0.0,
            WXK_END => (dur - 5.0).max(0.0),
            _ => return false,
        };
        self.p.seek_to(target);
        self.sync_pos_slider(true);
        true
    }

    fn volume_key(&mut self, code: i32) -> bool {
        let v = (self.p.settings.volume * 100.0).round() as i32;
        let nv = match code {
            WXK_LEFT | WXK_DOWN => v - 5,
            WXK_RIGHT | WXK_UP => v + 5,
            WXK_PAGEDOWN => v - 20,
            WXK_PAGEUP => v + 20,
            WXK_HOME => 0,
            WXK_END => 100,
            _ => return false,
        };
        self.set_volume_pct(nv, false);
        true
    }

    fn step_volume(&mut self, delta: i32) {
        let v = (self.p.settings.volume * 100.0).round() as i32;
        self.set_volume_pct(v + delta, true);
    }

    fn set_volume_pct(&mut self, pct: i32, announce: bool) {
        let pct = pct.clamp(0, 100);
        self.p.set_volume(pct as f32 / 100.0);
        self.m.mute.check(false);
        let s = self.w.vol_slider;
        s.set_value(pct);
        s.set_accessibility_value(&tf!("{} Prozent", pct));
        if s.has_focus() {
            Accessible::notify_event(EVENT_OBJECT_VALUECHANGE, &s, AccObjectType::Client, 0);
        } else if announce {
            self.announce(&tf!("Lautstärke {} Prozent", pct));
        }
        self.update_status_bar();
    }

    fn search_key(&mut self, code: i32) -> bool {
        match code {
            WXK_RETURN | WXK_NUMPAD_ENTER | WXK_DOWN => {
                self.focus_list();
                true
            }
            WXK_ESCAPE if !self.filter.is_empty() => {
                // change_value löst kein Textereignis aus; die Liste wird hier selbst neu aufgebaut.
                self.filter.clear();
                self.w.search.change_value("");
                let keep = self.ptree.selection();
                self.rebuild_list(keep);
                self.announce(t("Suche geleert"));
                true
            }
            _ => false,
        }
    }

    fn update_status_bar(&mut self) {
        let main = match &self.message {
            Some((m, t)) if t.elapsed() < Duration::from_secs(6) => m.clone(),
            _ => match (self.p.current.and_then(|c| self.p.entries.get(c)), self.p.position()) {
                (Some(e), Some((pos, dur))) if self.p.now.is_some() => tf!("{}: {}  –  {} von {}", if self.p.is_paused() { t("Pausiert") } else { t("Wiedergabe") }, e.display_title(), fmt_time(pos), fmt_time(dur)),
                _ => t("Gestoppt").to_string(),
            },
        };
        let (total, secs) = self.p.totals();
        let mut count = if self.view.len() == total {
            tf!("{} Titel · {}", total, fmt_time(secs))
        } else {
            tf!("{} von {} Titeln", self.view.len(), total)
        };
        // Nur bei vielen: kleine Ordner sind gleich gelesen
        let waiting = self.p.scanner.waiting();
        if waiting > 200 {
            count += &tf!(" · noch {} Dateien zu lesen", waiting);
        }
        count += &tf!(" · Lautstärke {} %{}", (self.p.settings.volume * 100.0).round(), if self.p.is_muted() { t(" (stumm)") } else { "" });
        let audio = {
            let info = self.p.audio_info.lock().unwrap_or_else(|e| e.into_inner());
            match &info.error {
                Some(err) => format!("Audio: {err}"),
                None if info.sample_rate > 0 => tf!(
                    "{} · {} kHz · {} Kanäle · {}",
                    info.device,
                    dec((info.sample_rate as f64 / 1000.0).to_string()),
                    info.channels,
                    info.format
                ),
                None => String::new(),
            }
        };
        for (k, text) in [main, count, audio].into_iter().enumerate() {
            if self.status_fields[k] != text {
                self.w.status.set_status_text(&text, k);
                self.status_fields[k] = text;
            }
        }
    }

    fn update_vu(&mut self) {
        let mut changed = false;
        {
            let mut lv = self.vu.borrow_mut();
            let eng = lock(&self.p.shared);
            match eng.module.as_ref() {
                Some(m) => {
                    let n = m.channels().max(0) as usize;
                    if lv.len() != n {
                        *lv = vec![0.0; n];
                    }
                    for (ch, v) in lv.iter_mut().enumerate() {
                        let target = if eng.paused { 0.0 } else { m.channel_vu(ch as i32).clamp(0.0, 1.0) };
                        *v = if target > *v { target } else { (*v * 0.78).max(target) };
                    }
                    changed = true;
                }
                None => {
                    if lv.iter().any(|v| *v > 0.005) {
                        for v in lv.iter_mut() {
                            *v *= 0.8;
                        }
                        changed = true;
                    } else if !lv.is_empty() {
                        lv.clear();
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.w.vu.refresh(false, None);
        }
    }

    // ---------- Zeitgeber ----------

    fn tick(&mut self) {
        // Von einer zweiten Instanz übergebene Dateien
        while let Ok(paths) = self.ipc_rx.try_recv() {
            let f = self.w.frame;
            if f.is_iconized() {
                f.iconize(false);
            }
            f.raise();
            if !paths.is_empty() {
                self.add(&paths, true);
            }
        }
        self.search_tick();
        if let Some(text) = self.later.due() {
            self.announce(&text);
        }

        if let Some(c) = self.p.poll_scan() {
            self.apply_check(c);
        }
        self.p.poll_loudness();
        self.update_tick();
        if let Some(t) = self.sound_info {
            let text = self.p.loudness_info();
            if text != self.sound_info_text {
                t.set_label(&text);
                self.sound_info_text = text;
            }
        }
        self.refresh_changed_rows();

        if self.p.take_ended() {
            if self.p.settings.repeat == RepeatMode::One {
                if let Some(c) = self.p.current {
                    self.play_entry(c, false, false);
                }
            } else if self.next_subsong_at_end() {
                // Dasselbe Modul, nächstes Unterlied
            } else if self.p.play_next(true).is_some() {
                self.after_track_change(false, true);
            } else {
                self.refresh_changed_rows();
                self.show_now_playing();
                self.message(t("Ende der Titelliste."), true);
            }
        }

        // Erst ansagen, wenn das Fenster steht und der Bildschirmleser es vorgelesen hat
        if let Some((i, _)) = self.resumed.take_if(|r| r.1.elapsed() > Duration::from_millis(1500)) {
            if let (true, Some((pos, _)), Some(e)) = (self.p.loaded() == Some(i) && self.p.is_paused(), self.p.position(), self.p.entries.get(i)) {
                let text = tf!("„{}“ steht bei {} bereit, Strg+P spielt weiter.", e.display_title(), speak_time(pos));
                self.message(&text, true);
            }
        }

        self.media_tick();
        self.export_tick();
        self.update_position();
        if self.p.settings.show_pattern {
            self.update_vu();
            // Pattern-Anzeige nur neu zeichnen, wenn sich die Zeile geändert hat
            let key = lock(&self.p.shared).module.as_ref().map(|m| (m.order(), m.row()));
            if key != self.pattern_key {
                self.pattern_key = key;
                self.w.pattern.refresh(false, None);
            }
        }

        // Trefferzahl der Suche ansagen, sobald nicht mehr getippt wird
        if self.search_changed.is_some_and(|t| t.elapsed() > Duration::from_millis(700)) {
            self.search_changed = None;
            if self.w.search.has_focus() {
                let n = self.view.len();
                self.announce(&match n {
                    0 => t("Keine Treffer").to_string(),
                    1 => t("1 Treffer").to_string(),
                    n => tf!("{} Treffer", n),
                });
            }
        }

        if self.message.as_ref().is_some_and(|(_, t)| t.elapsed() >= Duration::from_secs(6)) {
            self.message = None;
        }
        self.update_status_bar();
        self.p.autosave();
    }
}

fn reveal(path: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn();
}

// ---------- Zeichnen ----------

struct PatternSnapshot {
    header: [String; 2],
    /// (sichtbare Zeile, Zeilennummer, Zellen)
    rows: Vec<(i32, i32, Vec<String>)>,
    center: i32,
    vis_ch: i32,
    cell_chars: i32,
}

fn paint_pattern(dc: &AutoBufferedPaintDC, shared: &Shared, font: Option<&Font>) {
    let bg = SystemSettings::get_colour(SystemColour::Window);
    let fg = SystemSettings::get_colour(SystemColour::WindowText);
    let hl = SystemSettings::get_colour(SystemColour::Highlight);
    let hl_text = SystemSettings::get_colour(SystemColour::HighlightText);
    dc.set_background(bg);
    dc.clear();
    if let Some(f) = font {
        dc.set_font(f);
    }
    dc.set_background_mode(BackgroundMode::Transparent);
    let (w, h) = dc.get_size();
    let (cw, ch) = dc.get_text_extent("0");
    let (cw, lh) = (cw.max(1), ch.max(1) + 1);
    let pad = cw;
    let top = 2 * lh + pad + 6;

    // Erst alles unter der Sperre einsammeln, dann ohne Sperre zeichnen
    let snap = {
        let eng = lock(shared);
        eng.module.as_ref().map(|m| {
            let pat = m.pattern();
            let row = m.row();
            let nrows = m.pattern_rows(pat);
            let nch = m.channels().max(1);
            let cell_chars = m.format_cell(pat, 0, 0, 0).chars().count().max(3) as i32;
            let rn_w = cw * 4;
            let cell_w = cw * (cell_chars + 1);
            let vis_ch = ((w - 2 * pad - rn_w + cw) / cell_w).clamp(1, nch);
            let vis_rows = ((h - top - 4) / lh).max(1);
            let center = vis_rows / 2;
            let line1 = tf!("Order {}/{} · Pattern {} · Zeile {}/{}", m.order(), (m.num_orders() - 1).max(0), pat, row, (nrows - 1).max(0));
            let mut line2 = format!("Speed {} · Tempo {:.0}", m.speed(), m.tempo());
            if vis_ch < nch {
                line2 += &tf!(" · Kanäle 1–{} von {}", vis_ch, nch);
            }
            let header = [line1, line2];
            let rows = (0..vis_rows)
                .filter_map(|k| {
                    let r = row - center + k;
                    (r >= 0 && r < nrows).then(|| (k, r, (0..vis_ch).map(|c| m.format_cell(pat, r, c, 0)).collect()))
                })
                .collect();
            PatternSnapshot { header, rows, center, vis_ch, cell_chars }
        })
    };

    let Some(s) = snap else {
        dc.set_text_foreground(mix(fg, bg, 0.55));
        dc.draw_text(t("Kein Modul geladen"), pad, pad);
        return;
    };
    dc.set_text_foreground(mix(fg, bg, 0.7));
    dc.draw_text(&s.header[0], pad, pad);
    dc.draw_text(&s.header[1], pad, pad + lh);

    let rn_w = cw * 4;
    let cell_w = cw * (s.cell_chars + 1);
    // Trennlinien
    dc.set_pen(mix(fg, bg, 0.18), 1, PenStyle::Solid);
    for c in 0..s.vis_ch {
        let x = pad + rn_w + c * cell_w - cw / 2 - 1;
        dc.draw_line(x, top, x, h - 4);
    }
    // Aktuelle Zeile
    let cy = top + s.center * lh;
    dc.set_brush(hl, BrushStyle::Solid);
    dc.set_pen(hl, 1, PenStyle::Transparent);
    dc.draw_rectangle(2, cy - 1, w - 4, lh + 1);

    for (k, r, cells) in &s.rows {
        let y = top + k * lh;
        let is_cur = *k == s.center;
        let rn_col = if is_cur {
            hl_text
        } else if r % 16 == 0 {
            fg
        } else if r % 4 == 0 {
            mix(fg, bg, 0.75)
        } else {
            mix(fg, bg, 0.5)
        };
        dc.set_text_foreground(rn_col);
        dc.draw_text(&format!("{r:03}"), pad, y);
        for (c, cell) in cells.iter().enumerate() {
            let empty = cell.chars().all(|ch| ch == '.' || ch == ' ');
            let col = if is_cur {
                hl_text
            } else if empty {
                mix(fg, bg, 0.35)
            } else {
                fg
            };
            dc.set_text_foreground(col);
            dc.draw_text(cell, pad + rn_w + c as i32 * cell_w, y);
        }
    }
}

fn paint_vu(dc: &AutoBufferedPaintDC, levels: &[f32]) {
    let face = SystemSettings::get_colour(SystemColour::BtnFace);
    let bg = SystemSettings::get_colour(SystemColour::Window);
    let fg = SystemSettings::get_colour(SystemColour::WindowText);
    let hl = SystemSettings::get_colour(SystemColour::Highlight);
    dc.set_background(face);
    dc.clear();
    let (w, h) = dc.get_size();
    dc.set_brush(bg, BrushStyle::Solid);
    dc.set_pen(mix(fg, bg, 0.25), 1, PenStyle::Solid);
    dc.draw_rectangle(0, 0, w, h);
    let n = levels.len() as i32;
    if n == 0 {
        return;
    }
    let (x0, y0, iw, ih) = (5, 5, w - 10, h - 10);
    let gap = if n > 24 { 1 } else { 2 };
    let bw = ((iw - gap * (n - 1)) / n).max(1);
    dc.set_brush(hl, BrushStyle::Solid);
    dc.set_pen(hl, 1, PenStyle::Transparent);
    for (i, v) in levels.iter().enumerate() {
        let bh = ((ih as f32) * v.clamp(0.0, 1.0)).round().max(1.0) as i32;
        let x = x0 + i as i32 * (bw + gap);
        if x + bw > x0 + iw + 1 {
            break;
        }
        dc.draw_rectangle(x, y0 + ih - bh, bw, bh);
    }
}
