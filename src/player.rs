//! Wiedergabelogik ohne Oberfläche: Titelliste, Laden, Weiterschalten, Speichern.

use crate::audio::{self, lock, AudioCtl, AudioInfo, Engine, Shared};
use crate::dsp::DspParams;
use crate::i18n::{dec, t};
use crate::ipc;
use crate::loudness::{self, MeasureOpts, Reply, Request, TARGET_LUFS};
use crate::playlist::{self, Checker};
use crate::openmpt::{self, Module, RENDER_INTERPOLATIONFILTER_LENGTH, RENDER_STEREOSEPARATION_PERCENT};
use crate::scan::{self, Scanner};
use crate::settings::{RepeatMode, Settings};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Entry {
    pub path: PathBuf,
    /// Dateiname ohne Endung
    pub name: String,
    /// Endung in Großbuchstaben, z. B. „XM“
    pub ext: String,
    /// Im Modul gespeicherter Songtitel (kann leer sein)
    pub title: String,
    pub duration: Option<f64>,
    pub error: bool,
    /// Datei gerade nicht auffindbar (USB-Stick, anderer Computer): ausgeblendet, aber gespeichert
    pub missing: bool,
    pub favorite: bool,
    /// Platz in der Warteschlange „Als Nächstes spielen“ (0 = nicht darin)
    pub queue: usize,
}

impl Entry {
    fn new(path: PathBuf) -> Entry {
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = path.extension().map(|s| s.to_string_lossy().to_uppercase()).unwrap_or_default();
        Entry { path, name, ext, title: String::new(), duration: None, error: false, missing: false, favorite: false, queue: 0 }
    }

    /// Songtitel, ersatzweise der Dateiname
    pub fn display_title(&self) -> &str {
        if self.title.is_empty() {
            &self.name
        } else {
            &self.title
        }
    }
}

pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub format: String,
    pub tracker: String,
    pub message: String,
    pub channels: i32,
    pub orders: i32,
    pub duration: f64,
    pub path: PathBuf,
    /// Zahl der Unterlieder, das gewählte (ab 0) und die Namen
    pub subsongs: i32,
    pub subsong: i32,
    pub subsong_names: Vec<String>,
    pub channel_names: Vec<String>,
}

pub struct AddResult {
    /// Index des ersten gefundenen (neuen oder schon vorhandenen) Titels
    pub first: Option<usize>,
    pub added: usize,
    pub found: usize,
    /// Neue Nummer jedes bisherigen Eintrags (die Liste ist danach in Baumreihenfolge)
    pub map: Vec<usize>,
}

pub enum Prev {
    Restarted,
    Played,
    Failed(usize, String),
    Nothing,
}

/// Ergebnis einer Einlese-Aktion: alle Titel der Liste, wie viele davon ausgeblendet sind und
/// der erste vorhandene
pub struct ImportResult {
    pub total: usize,
    pub hidden: usize,
    pub first: Option<usize>,
    /// Neue Nummer jedes bisherigen Eintrags (die Liste ist danach in Baumreihenfolge)
    pub map: Vec<usize>,
}

/// Ergebnis einer Prüfung, welche Dateien es gibt
pub struct Check {
    /// wieder aufgetaucht
    pub back: usize,
    /// neu ausgeblendet
    pub gone: usize,
    /// jetzt insgesamt ausgeblendet
    pub hidden: usize,
    /// auf Wunsch (F5) geprüft: Ergebnis ansagen
    pub report: bool,
}


/// Kanäle stumm oder solo (gilt für den geladenen Titel)
#[derive(Default, Clone, Debug, PartialEq)]
pub struct ChannelMix {
    pub mute: Vec<bool>,
    pub solo: Vec<bool>,
}

impl ChannelMix {
    fn new(n: usize) -> ChannelMix {
        ChannelMix { mute: vec![false; n], solo: vec![false; n] }
    }

    /// Klingt der Kanal? Sind Kanäle auf Solo, klingen nur diese.
    pub fn audible(&self, ch: usize) -> bool {
        if self.solo.contains(&true) {
            self.solo.get(ch) == Some(&true)
        } else {
            self.mute.get(ch) != Some(&true)
        }
    }

    pub fn is_active(&self) -> bool {
        self.mute.contains(&true) || self.solo.contains(&true)
    }
}

pub struct Player {
    pub shared: Shared,
    pub audio_info: Arc<Mutex<AudioInfo>>,
    audio_ctl: Arc<AudioCtl>,
    pub mix: ChannelMix,
    favorites: HashSet<PathBuf>,
    /// „Als Nächstes spielen“, in dieser Reihenfolge
    queue: Vec<PathBuf>,
    /// Wo es nach der Warteschlange in der Liste weitergeht
    queue_from: Option<PathBuf>,
    /// Seit dem Start etwas geladen oder gestoppt: erst dann die gemerkte Stelle überschreiben
    touched: bool,
    pub settings: Settings,
    pub entries: Vec<Entry>,
    /// Hinzugefügte Ordner und ZIP-Archive: jeder ein eigener Knoten oben im Baum
    pub roots: Vec<PathBuf>,
    pub current: Option<usize>,
    pub now: Option<NowPlaying>,
    pub ext_list: Vec<String>,
    exts: Arc<HashSet<String>>,
    /// Liest Songtitel und Dauer im Hintergrund
    pub scanner: Scanner,
    /// Songtitel und Dauer aus früheren Läufen
    titles: Arc<Mutex<scan::Cache>>,
    /// Nummer des Eintrags zum Schlüssel seines Pfads (`scan::key`); fehlt nach Änderungen der
    /// Liste und entsteht bei Bedarf neu
    index: Option<HashMap<u64, usize>>,
    /// Zahl der sichtbaren Titel und Gesamtdauer für die Statusleiste, mit Zeitpunkt und Länge
    /// der Liste
    totals: Cell<Option<(Instant, usize, (usize, f64))>>,
    /// Beim Weiterschalten neu ausgeblendete Titel (für die Anzeige)
    hidden_now: usize,
    /// Einträge, deren Anzeige (Titel, Dauer, Fehler) sich geändert hat
    changed: Vec<usize>,
    muted: bool,
    rng: u64,
    history: Vec<usize>,
    dirty: bool,
    last_save: Instant,
    // Lautstärkeausgleich
    loud_tx: Sender<Request>,
    loud_rx: Receiver<Reply>,
    loud_cache: HashMap<String, f32>,
    current_key: Option<String>,
    /// Zuletzt beauftragte, noch nicht fertige Messung
    in_flight: Option<String>,
    /// Aktueller Ausgleich in dB (bis zur ersten Messung eine Schätzung)
    norm_db: f32,
    /// Gemessene Lautheit des aktuellen Titels und ob die Messung vollständig ist
    norm_lufs: Option<(f32, bool)>,
}

impl Player {
    pub fn new() -> Player {
        let settings = Settings::load();
        let shared: Shared = Arc::new(Mutex::new(Engine { gain: gain_of(settings.volume), ..Default::default() }));
        let (loud_tx, loud_rx) = loudness::spawn();
        let audio_info = Arc::new(Mutex::new(AudioInfo::default()));
        let audio_ctl = AudioCtl::new(&settings.audio_device);
        audio::spawn(shared.clone(), audio_info.clone(), audio_ctl.clone());

        let mut ext_list = openmpt::supported_extensions();
        ext_list.sort();
        let exts: HashSet<String> = ext_list.iter().cloned().collect();
        // Was nicht lesbar war, kann mit einer neueren libopenmpt gehen
        let titles = Arc::new(Mutex::new(scan::Cache::load(&openmpt::library_version(), false)));

        let mut p = Player {
            shared,
            audio_info,
            audio_ctl,
            mix: ChannelMix::default(),
            favorites: settings.favorites.iter().cloned().collect(),
            queue: Vec::new(),
            queue_from: None,
            touched: false,
            settings,
            entries: Vec::new(),
            roots: Vec::new(),
            current: None,
            now: None,
            ext_list,
            exts: Arc::new(exts),
            scanner: scan::spawn(titles.clone(), read_info),
            titles,
            index: None,
            totals: Cell::new(None),
            hidden_now: 0,
            changed: Vec::new(),
            muted: false,
            rng: ipc::rand64() | 1,
            history: Vec::new(),
            dirty: false,
            last_save: Instant::now(),
            loud_tx,
            loud_rx,
            loud_cache: loudness::load_cache(),
            current_key: None,
            in_flight: None,
            // Typische Module liegen bei etwa −20 LUFS
            norm_db: 6.0,
            norm_lufs: None,
        };
        p.entries = p.settings.playlist.iter().map(|f| p.new_entry(f.clone())).collect();
        p.roots = match p.settings.playlist_roots.take() {
            Some(r) => r,
            // Ältere Einstellungen ohne Wurzeln: erraten, wie die Liste entstand
            None => crate::playtree::infer_roots(&p.entries.iter().map(|e| e.path.as_path()).collect::<Vec<_>>()),
        };
        p.settings.playlist_roots = Some(p.roots.clone());
        p.settings.current = p.settings.current.filter(|&c| c < p.entries.len());
        p.regroup();
        p.scan_all(false);
        p.push_dsp();
        p
    }

    fn new_entry(&self, path: PathBuf) -> Entry {
        let mut e = Entry { favorite: self.favorites.contains(&path), ..Entry::new(path) };
        // Titel und Dauer vom letzten Mal; ob sie noch stimmen, prüft der Leser im Hintergrund
        match scan::lock(&self.titles).get(&e.path) {
            Some(Ok(m)) => (e.title, e.duration) = (m.title.clone(), Some(m.secs)),
            Some(Err(_)) => e.error = true,
            None => {}
        }
        e
    }

    /// Nummer des Eintrags zu einem Pfad. Über den Schlüssel, damit es auch bei sehr langen
    /// Listen sofort geht.
    fn find(&mut self, p: &Path) -> Option<usize> {
        let entries = &self.entries;
        let index = self.index.get_or_insert_with(|| entries.iter().enumerate().map(|(i, e)| (scan::key(&e.path), i)).collect());
        index.get(&scan::key(p)).copied().filter(|&i| entries.get(i).is_some_and(|e| e.path == p))
    }

    /// Gemerkte Songtitel sichern (beim Beenden)
    pub fn save_titles(&self) {
        scan::lock(&self.titles).save();
    }


    /// Ausgabegerät wechseln (leer = Windows-Standard)
    pub fn set_device(&mut self, device: &str) {
        self.settings.audio_device = device.to_string();
        self.audio_ctl.set_device(device);
        self.dirty = true;
    }

    // ---------- Favoriten und Warteschlange ----------

    /// Titel zu Favoriten machen; sind es schon alle, wieder herausnehmen. Gibt den neuen
    /// Zustand zurück.
    pub fn toggle_favorite(&mut self, list: &[usize]) -> bool {
        let on = !list.iter().all(|&i| self.entries[i].favorite);
        for &i in list {
            let e = &mut self.entries[i];
            e.favorite = on;
            if on {
                self.favorites.insert(e.path.clone());
            } else {
                self.favorites.remove(&e.path);
            }
        }
        self.changed.extend(list);
        self.dirty = true;
        on
    }

    /// Titel ans Ende der Warteschlange stellen; stehen schon alle darin, wieder herausnehmen.
    /// Gibt den neuen Zustand zurück.
    pub fn toggle_queue(&mut self, list: &[usize]) -> bool {
        let on = !list.iter().all(|&i| self.entries[i].queue > 0);
        if on {
            let new: Vec<PathBuf> = list.iter().map(|&i| &self.entries[i]).filter(|e| e.queue == 0).map(|e| e.path.clone()).collect();
            self.queue.extend(new);
        } else {
            let gone: HashSet<&PathBuf> = list.iter().map(|&i| &self.entries[i].path).collect();
            self.queue.retain(|p| !gone.contains(p));
        }
        self.number_queue();
        on
    }

    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    pub fn clear_queue(&mut self) {
        self.queue.clear();
        self.number_queue();
    }

    /// Plätze der Warteschlange in die Einträge schreiben; was nicht mehr in der Liste steht,
    /// fällt heraus
    fn number_queue(&mut self) {
        let known: HashSet<&PathBuf> = self.entries.iter().map(|e| &e.path).collect();
        let queue: Vec<PathBuf> = std::mem::take(&mut self.queue).into_iter().filter(|p| known.contains(p)).collect();
        let place: HashMap<&PathBuf, usize> = queue.iter().enumerate().map(|(k, p)| (p, k + 1)).collect();
        for (i, e) in self.entries.iter_mut().enumerate() {
            let q = place.get(&e.path).copied().unwrap_or(0);
            if e.queue != q {
                e.queue = q;
                self.changed.push(i);
            }
        }
        self.queue = queue;
    }

    /// Den ersten Titel der Warteschlange herausnehmen
    fn pop_queue(&mut self) -> Option<usize> {
        let path = self.queue.first()?.clone();
        self.queue.remove(0);
        let i = self.entries.iter().position(|e| e.path == path);
        self.number_queue();
        i
    }

    /// Kommt der Titel beim Weiterschalten in Frage?
    fn playable(&self, i: usize) -> bool {
        let e = &self.entries[i];
        !e.missing && (!self.settings.only_favorites || e.favorite)
    }

    // ---------- Kanäle ----------

    /// Stumm oder solo eines Kanals umschalten; gibt den neuen Zustand zurück
    pub fn toggle_channel(&mut self, ch: usize, solo: bool) -> bool {
        let list = if solo { &mut self.mix.solo } else { &mut self.mix.mute };
        let Some(v) = list.get_mut(ch) else { return false };
        *v = !*v;
        let on = *v;
        self.apply_mix();
        on
    }

    pub fn reset_mix(&mut self) {
        self.mix = ChannelMix::new(self.mix.mute.len());
        self.apply_mix();
    }

    fn apply_mix(&self) {
        if let Some(m) = lock(&self.shared).module.as_mut() {
            for ch in 0..self.mix.mute.len() {
                m.mute_channel(ch as i32, !self.mix.audible(ch));
            }
        }
    }

    // ---------- Unterlieder ----------

    /// Unterlied `n` (ab 0) des geladenen Moduls von vorn spielen
    pub fn select_subsong(&mut self, n: i32) -> bool {
        let duration = {
            let mut eng = lock(&self.shared);
            let Some(m) = eng.module.as_mut() else { return false };
            if !m.select_subsong(n) {
                return false;
            }
            let d = m.duration();
            eng.ended = false;
            d
        };
        if let Some(np) = self.now.as_mut() {
            (np.subsong, np.duration) = (n, duration);
        }
        self.apply_mix();
        true
    }

    // ---------- Titelliste ----------

    /// Alle Titel prüfen; `report`: danach ansagen, wie viele wieder da sind und fehlen
    pub fn scan_all(&self, report: bool) {
        let paths = self.entries.iter().map(|e| (e.path.clone(), e.duration.is_some() || e.error)).collect();
        let _ = self.scanner.tx.send(scan::Job { paths, all: true, report });
    }

    fn scan(&self, paths: Vec<(PathBuf, bool)>) {
        if !paths.is_empty() {
            let _ = self.scanner.tx.send(scan::Job { paths, all: false, report: false });
        }
    }

    /// Index des geladenen Titels
    pub fn loaded(&self) -> Option<usize> {
        self.current.filter(|_| self.now.is_some())
    }

    pub fn hidden_count(&self) -> usize {
        self.entries.iter().filter(|e| e.missing).count()
    }

    pub fn visible_count(&self) -> usize {
        self.entries.len() - self.hidden_count()
    }

    /// Zahl der sichtbaren Titel und Gesamtdauer für die Statusleiste. Die fragt 25-mal in der
    /// Sekunde; bei langen Listen reicht einmal zählen.
    pub fn totals(&self) -> (usize, f64) {
        let n = self.entries.len();
        match self.totals.get() {
            Some((at, len, v)) if n > 2000 && len == n && at.elapsed() < Duration::from_secs(1) => v,
            _ => {
                let v = (self.visible_count(), self.total_duration());
                self.totals.set(Some((Instant::now(), n, v)));
                v
            }
        }
    }

    /// Wie viele Titel beim Weiterschalten neu ausgeblendet wurden (setzt den Zähler zurück)
    pub fn take_hidden(&mut self) -> usize {
        std::mem::take(&mut self.hidden_now)
    }

    /// Titel ausblenden, deren Datei fehlt; die geladene spielt aus dem Speicher weiter
    fn hide_if_missing(&mut self, i: usize, check: &mut Checker) -> bool {
        if self.loaded() == Some(i) || !check.missing(&self.entries[i].path) {
            return false;
        }
        self.entries[i].missing = true;
        self.hidden_now += 1;
        self.changed.push(i);
        true
    }

    pub fn is_supported(&self, p: &Path) -> bool {
        has_ext(p, &self.exts)
    }

    /// Sucht im Hintergrund die Module in Dateien, Ordnern und ZIP-Archiven; das Ergebnis geht
    /// an `add_found`
    pub fn search(&self, paths: &[PathBuf]) -> scan::Search {
        let exts = self.exts.clone();
        scan::collect(paths, Arc::new(move |p| has_ext(p, &exts)))
    }

    /// Fügt gefundene Module hinzu; vorhandene Titel werden nicht verdoppelt. Jeder Ordner und
    /// jedes ZIP-Archiv wird ein eigener Knoten im Baum, einzelne Dateien stehen oben.
    pub fn add_found(&mut self, f: scan::Found) -> AddResult {
        for p in &f.roots {
            crate::playtree::add_root(&mut self.roots, p);
        }
        let mut res = AddResult { first: None, added: 0, found: f.files.len(), map: Vec::new() };
        let mut new = Vec::new();
        for p in f.files {
            let idx = match self.find(&p) {
                Some(existing) => existing,
                None => {
                    let e = self.new_entry(p);
                    let i = self.entries.len();
                    if let Some(index) = &mut self.index {
                        index.insert(scan::key(&e.path), i);
                    }
                    new.push((e.path.clone(), e.duration.is_some() || e.error));
                    self.entries.push(e);
                    res.added += 1;
                    i
                }
            };
            // Eben auf der Platte gefunden: ein ausgeblendeter Titel ist damit wieder da
            self.entries[idx].missing = false;
            res.first.get_or_insert(idx);
        }
        self.scan(new);
        if res.added > 0 {
            self.dirty = true;
        }
        res.map = self.regroup();
        res.first = res.first.and_then(|f| res.map.get(f).copied());
        res
    }

    /// Die Liste in Baumreihenfolge bringen, also die Titel eines Ordners zusammen
    /// (playtree.rs). So spielt sie so ab, wie der Baum sie zeigt. Gibt für jeden alten Eintrag
    /// den neuen zurück.
    pub fn regroup(&mut self) -> Vec<usize> {
        let order = {
            let paths: Vec<&Path> = self.entries.iter().map(|e| e.path.as_path()).collect();
            crate::playtree::order(&paths, &self.roots)
        };
        self.reorder(&order)
    }

    /// Titel sortieren (`code` wie `Settings::playlist_sort`): den Ordner `within` mit allen
    /// Unterordnern, mit `None` die ganze Liste. Ordner stehen vor den Titeln, Unbekanntes
    /// (fehlende Datei, noch keine Dauer, kein Songtitel) am Ende. Nur die Reihenfolge der Liste
    /// ändert sich, nie die Dateien. Gibt für jeden alten Eintrag den neuen zurück.
    pub fn sort(&mut self, within: Option<&Path>, code: &str, desc: bool) -> Vec<usize> {
        use crate::playtree::{FolderKey, SortKey};
        // Größe und Datum von der Platte, bei Titeln im ZIP aus dem Archiv (jedes nur einmal gelesen)
        let mut zips: HashMap<PathBuf, HashMap<String, (u64, Option<f64>)>> = HashMap::new();
        let mut stat = |p: &Path| -> Option<(u64, Option<f64>)> {
            match crate::archive::split(p) {
                Some((zip, name)) => zips.entry(zip).or_insert_with_key(|z| crate::archive::member_stats(z)).get(&name.to_lowercase()).copied(),
                None => {
                    let m = std::fs::metadata(p).ok()?;
                    let secs = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64());
                    Some((m.len(), secs))
                }
            }
        };
        let keys: Vec<Option<SortKey>> = self
            .entries
            .iter()
            .map(|e| match code {
                "title" => Some(e.title.trim()).filter(|t| !t.is_empty()).map(|t| SortKey::Text(t.to_string())),
                "date" => stat(&e.path).and_then(|s| s.1).map(SortKey::Num),
                "duration" => e.duration.map(SortKey::Num),
                "size" => stat(&e.path).map(|s| SortKey::Num(s.0 as f64)),
                "format" => Some(SortKey::Text(format!("{}\u{1}{}", e.ext, e.name))),
                _ => Some(SortKey::Text(e.name.clone())),
            })
            .collect();
        let folders = match code {
            "date" => FolderKey::Max,
            "duration" | "size" => FolderKey::Sum,
            _ => FolderKey::Name,
        };
        let order = {
            let paths: Vec<&Path> = self.entries.iter().map(|e| e.path.as_path()).collect();
            crate::playtree::sort(&paths, &self.roots, within, |i| keys[i].clone(), folders, desc)
        };
        self.reorder(&order)
    }

    /// Einträge in die Reihenfolge `order` bringen (`order[neu] = alt`, jeder genau einmal).
    /// Laufender Titel, gemerkte Stelle und Verlauf bleiben bei ihren Dateien. Gibt für jeden
    /// alten Eintrag den neuen zurück.
    fn reorder(&mut self, order: &[usize]) -> Vec<usize> {
        let mut map = vec![0; order.len()];
        for (new, &old) in order.iter().enumerate() {
            map[old] = new;
        }
        if order.iter().enumerate().any(|(k, &o)| k != o) {
            self.index = None;
            let mut old: Vec<Option<Entry>> = std::mem::take(&mut self.entries).into_iter().map(Some).collect();
            self.entries = order.iter().filter_map(|&o| old[o].take()).collect();
            let m = |i: usize| map.get(i).copied();
            self.current = self.current.and_then(m);
            self.settings.current = self.settings.current.and_then(m);
            self.history = self.history.iter().filter_map(|&h| m(h)).collect();
            self.changed = self.changed.iter().filter_map(|&c| m(c)).collect();
            self.dirty = true;
        }
        map
    }

    /// Titel einer gelesenen Wiedergabeliste übernehmen (`replace`: die bisherige ersetzen).
    /// Was es hier gerade nicht gibt, kommt ausgeblendet mit.
    pub fn import(&mut self, files: Vec<PathBuf>, replace: bool) -> ImportResult {
        if replace {
            self.clear();
        }
        // Wie die Liste entstand, steht nicht in der Datei: Ordner wie bei alten Listen erraten
        for r in crate::playtree::infer_roots(&files.iter().map(|p| p.as_path()).collect::<Vec<_>>()) {
            crate::playtree::add_root(&mut self.roots, &r);
        }
        let mut known: HashMap<PathBuf, usize> = self.entries.iter().enumerate().map(|(i, e)| (e.path.clone(), i)).collect();
        let loaded = self.loaded();
        let mut check = Checker::default();
        let mut res = ImportResult { total: files.len(), hidden: 0, first: None, map: Vec::new() };
        let mut new = Vec::new();
        self.index = None;
        for f in files {
            let missing = check.missing(&f);
            let i = *known.entry(f.clone()).or_insert_with(|| {
                self.entries.push(self.new_entry(f.clone()));
                self.entries.len() - 1
            });
            let e = &mut self.entries[i];
            e.missing = missing && Some(i) != loaded;
            if e.missing {
                res.hidden += 1;
            } else {
                res.first.get_or_insert(i);
                new.push((f, e.duration.is_some() || e.error));
            }
        }
        self.scan(new);
        self.dirty = true;
        res.map = self.regroup();
        res.first = res.first.and_then(|f| res.map.get(f).copied());
        res
    }

    /// Alle Titel für den Export, auch die ausgeblendeten
    pub fn export_items(&self) -> Vec<playlist::Item> {
        let item = |e: &Entry| playlist::Item { path: e.path.clone(), title: e.display_title().to_string(), secs: e.duration };
        self.entries.iter().map(item).collect()
    }

    /// Titel entfernen (Indizes aufsteigend); aktueller Titel und Verlauf bleiben bei ihren Dateien
    pub fn remove_many(&mut self, gone: &[usize]) {
        self.index = None;
        if self.current.is_some_and(|c| gone.contains(&c)) {
            self.stop();
        }
        let mut next = 0..;
        let map: Vec<Option<usize>> =
            (0..self.entries.len()).map(|i| if gone.binary_search(&i).is_ok() { None } else { next.next() }).collect();
        self.current = self.current.and_then(|c| map.get(c).copied().flatten());
        self.settings.current = self.settings.current.and_then(|c| map.get(c).copied().flatten());
        self.history = self.history.iter().filter_map(|&h| map.get(h).copied().flatten()).collect();
        let mut k = 0;
        self.entries.retain(|_| {
            k += 1;
            map[k - 1].is_some()
        });
        self.changed.clear();
        self.number_queue();
        self.dirty = true;
    }

    pub fn clear(&mut self) {
        self.stop();
        // Der Leser braucht den Rest nicht mehr zu lesen
        let _ = self.scanner.tx.send(scan::Job { paths: Vec::new(), all: true, report: false });
        self.index = None;
        self.entries.clear();
        self.roots.clear();
        self.current = None;
        self.settings.current = None;
        self.history.clear();
        self.queue.clear();
        self.queue_from = None;
        self.changed.clear();
        self.dirty = true;
    }

    /// Ergebnisse des Hintergrund-Scanners übernehmen
    pub fn poll_scan(&mut self) -> Option<Check> {
        let mut out: Option<Check> = None;
        while let Ok(result) = self.scanner.rx.try_recv() {
            let (path, info) = match result {
                scan::Reply::Info(path, info) => (path, info),
                scan::Reply::Checked { found, missing, report } => {
                    let c = self.apply_check(found, missing, report);
                    out = Some(match out {
                        Some(o) => Check { back: o.back + c.back, gone: o.gone + c.gone, report: o.report || c.report, ..c },
                        None => c,
                    });
                    continue;
                }
            };
            if let Some(i) = self.find(&path) {
                let e = &mut self.entries[i];
                e.error = info.is_err();
                if let Ok(m) = info {
                    (e.title, e.duration) = (m.title, Some(m.secs));
                }
                self.changed.push(i);
            }
        }
        out
    }

    /// Fehlende Titel ausblenden, wieder vorhandene zeigen; der geladene bleibt sichtbar
    fn apply_check(&mut self, found: HashSet<PathBuf>, missing: HashSet<PathBuf>, report: bool) -> Check {
        let loaded = self.loaded();
        let (mut back, mut gone) = (0, 0);
        for (i, e) in self.entries.iter_mut().enumerate() {
            if e.missing && found.contains(&e.path) {
                e.missing = false;
                e.error = false;
                back += 1;
            } else if !e.missing && Some(i) != loaded && missing.contains(&e.path) {
                e.missing = true;
                gone += 1;
            }
        }
        Check { back, gone, hidden: self.hidden_count(), report }
    }

    pub fn take_changed(&mut self) -> Vec<usize> {
        let mut v = std::mem::take(&mut self.changed);
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Was in diesem Takt nicht mehr angezeigt werden konnte, kommt beim nächsten dran
    pub fn keep_changed(&mut self, rest: &[usize]) {
        self.changed.extend(rest);
    }

    pub fn total_duration(&self) -> f64 {
        self.entries.iter().filter(|e| !e.missing).filter_map(|e| e.duration).sum()
    }

    // ---------- Klang ----------

    pub fn apply_settings(&self, m: &mut Module) {
        apply_module_settings(&self.settings, m);
    }

    /// Nach Änderung von Klang- oder Wiederholungseinstellungen aufrufen
    pub fn settings_changed(&mut self) {
        {
            let shared = self.shared.clone();
            let mut eng = lock(&shared);
            if let Some(m) = eng.module.as_mut() {
                self.apply_settings(m);
            }
        }
        self.request_loudness();
        self.push_dsp();
        self.dirty = true;
    }

    pub fn dsp_params(&self) -> DspParams {
        dsp_params_for(&self.settings, self.norm_db)
    }

    fn push_dsp(&self) {
        let p = self.dsp_params();
        lock(&self.shared).dsp = p;
    }

    fn measure_opts(&self) -> MeasureOpts {
        let s = &self.settings;
        MeasureOpts {
            eq: (s.bass_db, s.mid_db, s.treble_db),
            stereo_mod: s.stereo_mod,
            stereo: s.stereo_separation,
            amiga: s.amiga.clone(),
        }
    }

    /// Lautheit des aktuellen Titels aus dem Zwischenspeicher holen oder messen lassen
    fn request_loudness(&mut self) {
        let Some(path) = self.current.and_then(|c| self.entries.get(c)).map(|e| e.path.clone()) else {
            self.current_key = None;
            return;
        };
        let opts = self.measure_opts();
        let key = loudness::cache_key(&path, &opts);
        if key.is_some() && key == self.current_key && self.norm_lufs.is_some() {
            return;
        }
        self.current_key = key.clone();
        self.norm_lufs = None;
        let Some(key) = key else { return };
        match self.loud_cache.get(&key) {
            Some(&lufs) => {
                self.norm_db = norm_gain(lufs);
                self.norm_lufs = Some((lufs, true));
            }
            None if self.settings.normalize => self.send_request(key, path, opts),
            None => {}
        }
    }

    fn send_request(&mut self, key: String, path: PathBuf, opts: MeasureOpts) {
        if self.in_flight.as_deref() != Some(key.as_str()) {
            self.in_flight = Some(key.clone());
            let _ = self.loud_tx.send(Request { key, path, opts });
        }
    }

    /// Schon gemessene Lautheit eines Titels mit den jetzigen Klangeinstellungen
    pub fn known_loudness(&self, path: &Path) -> Option<f32> {
        loudness::cache_key(path, &self.measure_opts()).and_then(|k| self.loud_cache.get(&k).copied())
    }

    /// Den laufenden Titel ab einer Pattern-Zeile spielen
    pub fn play_from(&mut self, order: i32, row: i32) {
        {
            let mut eng = lock(&self.shared);
            let Some(m) = eng.module.as_mut() else { return };
            m.go_to_row(order, row);
            eng.paused = false;
            eng.ended = false;
        }
        if let Some(c) = self.current {
            self.changed.push(c);
        }
    }

    /// Den nächsten Titel der Liste schon vorab messen
    fn prefetch_next(&mut self) {
        let n = self.entries.len();
        let (Some(c), true, false) = (self.current, self.settings.normalize, self.settings.shuffle) else { return };
        if n < 2 {
            return;
        }
        let Some(path) = (1..n).map(|k| &self.entries[(c + k) % n]).find(|e| !e.missing).map(|e| e.path.clone()) else { return };
        let opts = self.measure_opts();
        if let Some(key) = loudness::cache_key(&path, &opts) {
            if !self.loud_cache.contains_key(&key) {
                self.send_request(key, path, opts);
            }
        }
    }

    /// Messergebnisse übernehmen (aus dem Zeitgeber aufrufen)
    pub fn poll_loudness(&mut self) {
        let mut update = false;
        let mut finished = false;
        let mut save = false;
        while let Ok(r) = self.loud_rx.try_recv() {
            if r.done {
                self.loud_cache.insert(r.key.clone(), r.lufs);
                save = true;
                if self.in_flight.as_deref() == Some(r.key.as_str()) {
                    self.in_flight = None;
                }
            }
            if self.current_key.as_deref() == Some(r.key.as_str()) {
                self.norm_db = norm_gain(r.lufs);
                self.norm_lufs = Some((r.lufs, r.done));
                update = true;
                finished |= r.done;
            }
        }
        if save {
            loudness::save_cache(&self.loud_cache);
        }
        if update {
            self.push_dsp();
        }
        if finished {
            self.prefetch_next();
        }
    }

    /// Kurzbeschreibung für das Infofeld
    pub fn loudness_info(&self) -> String {
        if !self.settings.normalize {
            return t("aus").into();
        }
        match self.norm_lufs {
            Some((lufs, done)) => tf!(
                "{} LUFS gemessen{}, Ausgleich {} dB",
                dec(format!("{lufs:.1}")),
                if done { "" } else { t(" (vorläufig)") },
                dec(format!("{:+.1}", self.norm_db))
            ),
            None => t("wird gemessen …").into(),
        }
    }

    pub fn set_volume(&mut self, v: f32) {
        self.settings.volume = v.clamp(0.0, 1.0);
        self.muted = false;
        self.update_gain();
        self.dirty = true;
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.update_gain();
    }

    fn update_gain(&self) {
        lock(&self.shared).gain = if self.muted { 0.0 } else { gain_of(self.settings.volume) };
    }

    // ---------- Wiedergabe ----------

    pub fn play(&mut self, i: usize) -> Result<(), String> {
        self.queue_from = None;
        self.load(i, 0, 0.0, false)
    }

    /// Beim Start: letzten Titel an der letzten Stelle bereitstellen, angehalten. Gibt den Titel
    /// zurück, wenn es geklappt hat.
    pub fn resume(&mut self) -> Option<usize> {
        let i = self.settings.current?;
        if !self.settings.resume || self.settings.resume_pos <= 0.0 || i >= self.entries.len() {
            return None;
        }
        self.load(i, self.settings.resume_subsong, self.settings.resume_pos, true).ok()?;
        Some(i)
    }

    fn load(&mut self, i: usize, subsong: i32, pos: f64, paused: bool) -> Result<(), String> {
        let Some(entry) = self.entries.get(i) else { return Err(t("Titel nicht vorhanden").into()) };
        let path = entry.path.clone();
        let loaded = crate::archive::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|d| Module::load(&d, false));
        let mut m = match loaded {
            Ok(m) => m,
            Err(e) => {
                if !self.hide_if_missing(i, &mut Checker::default()) {
                    self.entries[i].error = true;
                    self.changed.push(i);
                }
                return Err(e);
            }
        };
        self.apply_settings(&mut m);
        let subsongs = m.subsongs();
        let subsong = if subsong > 0 && subsong < subsongs && m.select_subsong(subsong) { subsong } else { 0 };
        if pos > 0.0 {
            m.seek(pos.min((m.duration() - 0.05).max(0.0)));
        }
        // Denselben Titel noch einmal: Stumm und Solo bleiben, wie sie sind
        if self.now.as_ref().is_none_or(|n| n.path != path) || self.mix.mute.len() != m.channels().max(0) as usize {
            self.mix = ChannelMix::new(m.channels().max(0) as usize);
        }
        let np = NowPlaying {
            title: m.metadata("title").trim().to_string(),
            artist: m.metadata("artist").trim().to_string(),
            format: m.metadata("type_long"),
            tracker: m.metadata("tracker"),
            message: m.metadata("message"),
            channels: m.channels(),
            orders: m.num_orders(),
            duration: m.duration(),
            path,
            subsongs,
            subsong,
            subsong_names: if subsongs > 1 { (0..subsongs).map(|k| m.subsong_name(k).trim().to_string()).collect() } else { Vec::new() },
            channel_names: (0..m.channels()).map(|c| m.channel_name(c).trim().to_string()).collect(),
        };
        {
            let e = &mut self.entries[i];
            e.error = false;
            if subsong == 0 {
                e.duration = Some(np.duration);
            }
            if e.title.is_empty() {
                e.title = np.title.clone();
            }
        }
        self.changed.push(i);
        if let Some(old) = self.current {
            self.changed.push(old);
        }
        {
            let mut eng = lock(&self.shared);
            eng.module = Some(m);
            eng.paused = paused;
            eng.ended = false;
        }
        self.now = Some(np);
        self.current = Some(i);
        self.touched = true;
        self.apply_mix();
        self.request_loudness();
        self.push_dsp();
        self.dirty = true;
        Ok(())
    }

    pub fn stop(&mut self) {
        {
            let mut eng = lock(&self.shared);
            eng.module = None;
            eng.paused = false;
            eng.ended = false;
        }
        self.now = None;
        self.touched = true;
        self.dirty = true;
        if let Some(c) = self.current {
            self.changed.push(c);
        }
    }

    pub fn is_loaded(&self) -> bool {
        lock(&self.shared).module.is_some()
    }

    pub fn is_paused(&self) -> bool {
        lock(&self.shared).paused
    }

    pub fn is_playing(&self) -> bool {
        let eng = lock(&self.shared);
        eng.module.is_some() && !eng.paused
    }

    /// Schaltet Pause um und gibt den neuen Pausenzustand zurück.
    pub fn toggle_pause(&mut self) -> bool {
        let paused = {
            let mut eng = lock(&self.shared);
            eng.paused = !eng.paused;
            eng.paused
        };
        if let Some(c) = self.current {
            self.changed.push(c);
        }
        paused
    }

    /// (Position, Dauer) in Sekunden, falls ein Modul geladen ist
    pub fn position(&self) -> Option<(f64, f64)> {
        let eng = lock(&self.shared);
        eng.module.as_ref().map(|m| (m.position(), m.duration()))
    }

    pub fn seek_to(&mut self, s: f64) {
        if let Some(m) = lock(&self.shared).module.as_mut() {
            let max = (m.duration() - 0.05).max(0.0);
            m.seek(s.clamp(0.0, max));
        }
    }

    pub fn seek_by(&mut self, delta: f64) {
        if let Some((pos, _)) = self.position() {
            self.seek_to(pos + delta);
        }
    }

    /// Wurde das aktuelle Modul zu Ende gespielt? (setzt das Signal zurück)
    pub fn take_ended(&self) -> bool {
        std::mem::take(&mut lock(&self.shared).ended)
    }

    fn rand(&mut self) -> u64 {
        // xorshift64
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    /// Kandidaten für den nächsten Titel in der Reihenfolge, in der sie versucht werden;
    /// ausgeblendete fehlen
    fn next_order(&mut self, auto: bool, from: Option<usize>) -> Vec<usize> {
        let n = self.entries.len();
        let mut order: Vec<usize> = if self.settings.shuffle && n > 1 {
            // Zufällig, den aktuellen Titel nur, wenn sonst keiner da ist
            let mut v: Vec<usize> = (0..n).filter(|&i| Some(i) != self.current).collect();
            for k in (1..v.len()).rev() {
                let j = (self.rand() % (k as u64 + 1)) as usize;
                v.swap(k, j);
            }
            v.extend(self.current);
            v
        } else {
            let start = from.map_or(0, |c| c + 1).min(n);
            let wrap = !auto || self.settings.repeat == RepeatMode::All;
            (start..n).chain(0..if wrap { start } else { 0 }).collect()
        };
        order.retain(|&i| self.playable(i));
        order
    }

    /// Spielt den nächsten abspielbaren Titel. `auto` = Titelende (respektiert „Wiederholen: aus“).
    /// Inzwischen verschwundene Titel werden dabei ausgeblendet.
    pub fn play_next(&mut self, auto: bool) -> Option<usize> {
        let prev = self.current;
        let mut check = Checker::default();
        // Zuerst die Warteschlange; danach geht es dort weiter, wo die Liste vorher war
        while let Some(i) = self.pop_queue() {
            let from = self.queue_from.take().or_else(|| prev.and_then(|c| self.entries.get(c)).map(|e| e.path.clone()));
            let ok = !self.hide_if_missing(i, &mut check) && self.load(i, 0, 0.0, false).is_ok();
            self.queue_from = from;
            if ok {
                self.history.extend(prev);
                return Some(i);
            }
        }
        let from = self.queue_from.take().and_then(|p| self.entries.iter().position(|e| e.path == p)).or(prev);
        for i in self.next_order(auto, from) {
            if self.hide_if_missing(i, &mut check) {
                continue;
            }
            if self.play(i).is_ok() {
                self.history.extend(prev);
                return Some(i);
            }
        }
        self.stop();
        // Jetzt nicht mehr geladen: fehlt die Datei des bisherigen Titels, wird er ausgeblendet
        if let Some(c) = self.current {
            self.hide_if_missing(c, &mut check);
        }
        None
    }

    pub fn play_prev(&mut self) -> Prev {
        if self.position().is_some_and(|(pos, _)| pos > 3.0) {
            self.seek_to(0.0);
            return Prev::Restarted;
        }
        // Bei zufälliger Reihenfolge der zuletzt gespielte Titel, sonst der davor in der Liste
        // (am Anfang mit „Ganze Liste wiederholen“ der letzte); ausgeblendete überspringen
        let n = self.entries.len();
        let mut order = Vec::new();
        if self.settings.shuffle {
            while let Some(h) = self.history.pop() {
                if h < n && !self.entries[h].missing {
                    order.push(h);
                    break;
                }
            }
        }
        if order.is_empty() {
            match self.current.filter(|&c| c < n) {
                Some(c) => {
                    order.extend((0..c).rev());
                    if self.settings.repeat == RepeatMode::All {
                        order.extend((c + 1..n).rev());
                    }
                    order.push(c);
                }
                None => order.extend(0..n),
            }
        }
        order.retain(|&i| self.playable(i));
        let mut check = Checker::default();
        for i in order {
            if self.hide_if_missing(i, &mut check) {
                continue;
            }
            return match self.play(i) {
                Ok(()) => Prev::Played,
                Err(e) => Prev::Failed(i, e),
            };
        }
        Prev::Nothing
    }

    // ---------- Speichern ----------

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn save(&mut self) {
        crate::playtree::prune_roots(&mut self.roots, &self.entries.iter().map(|e| e.path.as_path()).collect::<Vec<_>>());
        self.settings.playlist_roots = Some(self.roots.clone());
        self.settings.playlist = self.entries.iter().map(|e| e.path.clone()).collect();
        if self.touched {
            self.settings.current = self.current;
            (self.settings.resume_pos, self.settings.resume_subsong) = match (&self.now, self.position()) {
                (Some(np), Some((pos, _))) => (pos, np.subsong),
                _ => (0.0, 0),
            };
        }
        self.settings.favorites = self.favorites.iter().cloned().collect();
        self.settings.favorites.sort();
        self.settings.save();
        self.dirty = false;
        self.last_save = Instant::now();
    }

    /// Speichert verzögert, damit z. B. Lautstärke-Schritte nicht jedes Mal schreiben.
    pub fn autosave(&mut self) {
        // Während der Wiedergabe auch die Stelle ab und zu, falls das Programm nicht normal endet
        // (bei sehr langen Listen seltener: die Datei wird viele Megabyte groß)
        let pause = if self.entries.len() > 20_000 { 300 } else { 60 };
        let place = self.settings.resume && self.last_save.elapsed() > Duration::from_secs(pause) && self.is_playing();
        if place || self.dirty && self.last_save.elapsed() > Duration::from_secs(2) {
            self.save();
        }
    }
}

fn has_ext(p: &Path, exts: &HashSet<String>) -> bool {
    p.extension().is_some_and(|e| exts.contains(&e.to_string_lossy().to_ascii_lowercase()))
}

/// Songtitel und Dauer eines Moduls (ohne die Samples zu laden)
fn read_info(_: &Path, data: &[u8]) -> scan::Info {
    let m = Module::load(data, true)?;
    Ok(scan::Meta { title: m.metadata("title").trim().to_string(), kind: String::new(), secs: m.duration() })
}

pub fn gain_of(volume: f32) -> f32 {
    volume.clamp(0.0, 1.0).powi(2)
}

/// Ausgleich in dB, um von `lufs` auf das Ziel zu kommen (begrenzt)
pub fn norm_gain(lufs: f32) -> f32 {
    (TARGET_LUFS - lufs).clamp(-12.0, 18.0)
}

/// Parameter der Klangkette aus den Einstellungen und dem Lautheitsausgleich
pub fn dsp_params_for(s: &Settings, norm_db: f32) -> DspParams {
    DspParams {
        bass_db: s.bass_db as f32,
        mid_db: s.mid_db as f32,
        treble_db: s.treble_db as f32,
        crossfeed: s.crossfeed,
        reverb: s.reverb as f32 / 100.0,
        room: s.reverb_room as f32 / 100.0,
        gain_db: s.preamp_db as f32 + if s.normalize { norm_db } else { 0.0 },
    }
}

/// Render-Einstellungen von libopenmpt (auch für den Befehl --render).
/// Amiga-MODs haben eigene Werte für Interpolation und Stereobreite.
pub fn apply_module_settings(s: &Settings, m: &mut Module) {
    let is_mod = m.is_amiga_mod();
    let (interp, stereo) = if is_mod {
        (s.interpolation_mod, s.stereo_mod)
    } else {
        (s.interpolation, s.stereo_separation)
    };
    m.set_render_param(RENDER_INTERPOLATIONFILTER_LENGTH, interp);
    m.set_render_param(RENDER_STEREOSEPARATION_PERCENT, stereo);
    if !is_mod || s.amiga == "off" {
        m.ctl_bool("render.resampler.emulate_amiga", false);
    } else {
        m.ctl_bool("render.resampler.emulate_amiga", true);
        m.ctl_text("render.resampler.emulate_amiga_type", &s.amiga);
    }
    m.ctl_float("play.tempo_factor", s.tempo.clamp(25, 400) as f64 / 100.0);
    m.ctl_float("play.pitch_factor", 2f64.powf(s.pitch.clamp(-24, 24) as f64 / 12.0));
    m.set_repeat_count(if s.repeat == RepeatMode::One { -1 } else { 0 });
}

pub fn fmt_time(s: f64) -> String {
    let s = if s.is_finite() { s.max(0.0) as u64 } else { 0 };
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Zeit zum Vorlesen, z. B. „1 Minute 5 Sekunden“ statt „1:05“
pub fn speak_time(s: f64) -> String {
    let s = if s.is_finite() { s.max(0.0) as u64 } else { 0 };
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    let unit = |n: u64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(unit(h, t("Stunde"), t("Stunden")));
    }
    if m > 0 || h > 0 {
        parts.push(unit(m, t("Minute"), t("Minuten")));
    }
    parts.push(unit(sec, t("Sekunde"), t("Sekunden")));
    parts.join(" ")
}
