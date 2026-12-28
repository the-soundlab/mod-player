use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub playlist: Vec<PathBuf>,
    /// Hinzugefügte Ordner und ZIP-Archive (eigene Knoten im Baum). Fehlt bei Einstellungen
    /// aus älteren Versionen; dann wird es aus der Liste erraten.
    pub playlist_roots: Option<Vec<PathBuf>>,
    /// Ordner im Baum mit vollem Pfad statt nur mit ihrem Namen beschriften
    pub tree_full_paths: bool,
    /// Zuletzt gewählte Sortierung der Titelliste: "name", "title", "date", "duration", "size"
    /// oder "format"; dazu absteigend ja/nein
    pub playlist_sort: String,
    pub playlist_sort_desc: bool,
    pub current: Option<usize>,
    /// Beim Start beim letzten Titel an der letzten Stelle weitermachen
    pub resume: bool,
    /// Letzte Stelle in Sekunden (0 = nichts zum Weitermachen) und Unterlied
    pub resume_pos: f64,
    pub resume_subsong: i32,
    /// Favoriten (auch solche, die gerade nicht in der Liste stehen)
    pub favorites: Vec<PathBuf>,
    /// Nur Favoriten zeigen und spielen
    pub only_favorites: bool,
    /// Alle Unterlieder eines Moduls nacheinander spielen
    pub subsongs_all: bool,
    /// Ausgabegerät (leer = Windows-Standard)
    pub audio_device: String,
    /// Medientasten und Kopfhörertasten auch im Hintergrund
    pub media_keys: bool,
    /// Beim Start auf GitHub nach einer neuen Version suchen
    pub update_check: bool,
    /// Zuletzt gewählte Werte des Exportdialogs
    pub export: crate::export::ExportSettings,
    pub volume: f32,
    /// 0 = libopenmpt-Standard, 1/2/4/8 = Filterlänge (alle Formate außer MOD)
    pub interpolation: i32,
    /// Stereobreite in Prozent (alle Formate außer MOD)
    pub stereo_separation: i32,
    /// Interpolation und Stereobreite für Amiga-MODs
    pub interpolation_mod: i32,
    pub stereo_mod: i32,
    /// "off", "auto", "a500", "a1200", "unfiltered"
    pub amiga: String,
    pub repeat: RepeatMode,
    pub shuffle: bool,
    pub last_dir: Option<PathBuf>,
    /// Oberflächensprache: "" wie Windows, "de" oder "en"
    pub language: String,
    /// Pattern- und Pegelanzeige sichtbar
    pub show_pattern: bool,

    // --- Klangkette (dsp.rs) ---
    /// Bässe, Mitten, Höhen in dB
    pub bass_db: i32,
    pub mid_db: i32,
    pub treble_db: i32,
    /// Kopfhörer-Crossfeed
    pub crossfeed: bool,
    /// Hallanteil und Raumgröße in Prozent
    pub reverb: i32,
    pub reverb_room: i32,
    /// Lautstärkeausgleich auf −14 LUFS
    pub normalize: bool,
    /// Zusätzliche Verstärkung in dB
    pub preamp_db: i32,
    /// Tempo in Prozent, Tonhöhe in Halbtönen
    pub tempo: i32,
    pub pitch: i32,
    /// Fehlt in Einstellungen älterer Versionen (dann 0)
    #[serde(default)]
    pub sound_version: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Profile {
    /// Wie die Videos: lauter, mehr Bass, MODs schmaler und mit linearer Interpolation
    Video,
    /// libopenmpt ohne Bearbeitung
    Original,
}

/// 2 = Version 2.1, 3 = Version 2.2 (eigene Werte für MOD), 4 = Version 2.3 (ohne Interpolation)
pub const SOUND_VERSION: u32 = 4;

impl Default for Settings {
    fn default() -> Self {
        let mut s = Settings {
            playlist: Vec::new(),
            playlist_roots: None,
            tree_full_paths: false,
            playlist_sort: "name".into(),
            playlist_sort_desc: false,
            current: None,
            resume: true,
            resume_pos: 0.0,
            resume_subsong: 0,
            favorites: Vec::new(),
            only_favorites: false,
            subsongs_all: false,
            audio_device: String::new(),
            media_keys: true,
            update_check: false,
            export: Default::default(),
            volume: 0.8,
            interpolation: 0,
            stereo_separation: 100,
            interpolation_mod: 0,
            stereo_mod: 100,
            amiga: "off".into(),
            repeat: RepeatMode::Off,
            shuffle: false,
            last_dir: None,
            language: String::new(),
            show_pattern: true,
            bass_db: 0,
            mid_db: 0,
            treble_db: 0,
            crossfeed: false,
            reverb: 0,
            reverb_room: 50,
            normalize: false,
            preamp_db: 0,
            tempo: 100,
            pitch: 0,
            sound_version: SOUND_VERSION,
        };
        s.apply_profile(Profile::Video);
        s
    }
}

impl Settings {
    /// Werte aus einem Messvergleich mit 14 YouTube-Videos der Titel und einem Hörvergleich:
    /// ohne Interpolation wie in alten Trackern, S3M/XM/IT mit voller Stereobreite, MODs schmaler.
    pub fn apply_profile(&mut self, p: Profile) {
        let video = p == Profile::Video;
        self.interpolation = if video { 1 } else { 0 };
        self.stereo_separation = 100;
        self.interpolation_mod = if video { 1 } else { 0 };
        self.stereo_mod = if video { 50 } else { 100 };
        self.amiga = "off".into();
        self.bass_db = if video { 4 } else { 0 };
        self.mid_db = if video { -1 } else { 0 };
        self.treble_db = if video { 1 } else { 0 };
        self.crossfeed = false;
        self.reverb = 0;
        self.reverb_room = 50;
        self.normalize = video;
        self.preamp_db = 0;
        self.tempo = 100;
        self.pitch = 0;
    }

    /// Welches Profil die aktuellen Klangeinstellungen genau treffen
    pub fn profile(&self) -> Option<Profile> {
        [Profile::Video, Profile::Original].into_iter().find(|&p| {
            let mut t = self.clone();
            t.apply_profile(p);
            t.sound_eq(self)
        })
    }

    pub fn sound_eq(&self, o: &Settings) -> bool {
        (self.interpolation, &self.amiga, self.stereo_separation, self.bass_db, self.mid_db, self.treble_db)
            == (o.interpolation, &o.amiga, o.stereo_separation, o.bass_db, o.mid_db, o.treble_db)
            && (self.interpolation_mod, self.stereo_mod) == (o.interpolation_mod, o.stereo_mod)
            && (self.crossfeed, self.reverb, self.reverb_room, self.normalize, self.preamp_db, self.tempo, self.pitch)
                == (o.crossfeed, o.reverb, o.reverb_room, o.normalize, o.preamp_db, o.tempo, o.pitch)
    }

    /// Nur die Klangeinstellungen von `o` übernehmen
    pub fn copy_sound_from(&mut self, o: &Settings) {
        self.interpolation = o.interpolation;
        self.amiga = o.amiga.clone();
        self.stereo_separation = o.stereo_separation;
        self.interpolation_mod = o.interpolation_mod;
        self.stereo_mod = o.stereo_mod;
        self.bass_db = o.bass_db;
        self.mid_db = o.mid_db;
        self.treble_db = o.treble_db;
        self.crossfeed = o.crossfeed;
        self.reverb = o.reverb;
        self.reverb_room = o.reverb_room;
        self.normalize = o.normalize;
        self.preamp_db = o.preamp_db;
        self.tempo = o.tempo;
        self.pitch = o.pitch;
    }
}

/// Ordner für Einstellungen, Lautheitswerte und die Instanzdatei. Portabel (eine Datei
/// „portable.txt“ neben der EXE, so legt es das Setup an): der Ordner der EXE, auch auf einem
/// USB-Stick. Sonst %APPDATA%\ModPlayer.
pub fn data_dir() -> PathBuf {
    static PORTABLE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    let portable = PORTABLE.get_or_init(|| {
        let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
        dir.join("portable.txt").is_file().then_some(dir)
    });
    match portable {
        Some(dir) => dir.clone(),
        None => std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("ModPlayer"),
    }
}

impl Settings {
    fn file() -> PathBuf {
        data_dir().join("settings.json")
    }

    pub fn load() -> Settings {
        let text = std::fs::read_to_string(Self::file()).ok();
        let mut s: Settings = text
            .as_deref()
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default();
        s.migrate();
        s
    }

    fn migrate(&mut self) {
        if self.sound_version >= SOUND_VERSION {
            return;
        }
        let v = self.sound_version;
        if v < 2 || (v == 2 && self.is_video_profile_v2()) || (v == 3 && self.is_video_profile_v3()) {
            // Version 2.0, oder unverändertes Videoprofil einer älteren Version: neues Profil übernehmen
            self.apply_profile(Profile::Video);
        } else if v == 2 {
            // Eigene Einstellungen aus 2.1: MODs klingen weiter genau wie bisher
            self.interpolation_mod = self.interpolation;
            self.stereo_mod = self.stereo_separation;
        }
        // Eigene Einstellungen aus 2.2 bleiben, wie sie sind
        self.sound_version = SOUND_VERSION;
    }

    /// Das Profil „Wie im Video“ aus Version 2.2
    fn is_video_profile_v3(&self) -> bool {
        (self.interpolation, self.interpolation_mod, self.stereo_separation, self.stereo_mod) == (0, 2, 100, 50)
            && self.amiga == "off"
            && (self.bass_db, self.mid_db, self.treble_db) == (4, -1, 1)
            && (self.crossfeed, self.reverb, self.reverb_room, self.normalize) == (false, 0, 50, true)
            && (self.preamp_db, self.tempo, self.pitch) == (0, 100, 0)
    }

    /// Das Profil „Wie im Video“ aus Version 2.1
    fn is_video_profile_v2(&self) -> bool {
        (self.interpolation, self.amiga.as_str(), self.stereo_separation) == (0, "off", 50)
            && (self.bass_db, self.mid_db, self.treble_db) == (4, -2, 4)
            && (self.crossfeed, self.reverb, self.reverb_room, self.normalize) == (false, 0, 50, true)
            && (self.preamp_db, self.tempo, self.pitch) == (0, 100, 0)
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let tmp = Self::file().with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, Self::file());
            }
        }
    }
}
