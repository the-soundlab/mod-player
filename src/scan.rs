//! Arbeit im Hintergrund, ausgelegt auf sehr große Sammlungen (über 100.000 Dateien).
//! Dieselbe Datei liegt in MIDI Studio und im MOD Player; Änderungen in beide übernehmen.
//!
//! * `collect` sucht die Titel in Ordnern und ZIP-Archiven.
//! * `spawn` startet den Leser: Er prüft, welche Dateien es gibt, und liest Songtitel und Dauer.
//!   Ein Thread liest von der Platte (eine Festplatte mag keine gleichzeitigen Zugriffe), mehrere
//!   werten aus.
//! * `Cache` merkt sich Songtitel und Dauer über den Programmstart hinaus (titel.txt neben den
//!   Einstellungen). Neu gelesen wird nur, was neu ist oder sich geändert hat.

use crate::archive;
use crate::playlist::Checker;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Was die Liste zu einer Datei zeigt
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Meta {
    pub title: String,
    /// Art der Datei (im MOD Player leer)
    pub kind: String,
    pub secs: f64,
}

/// Angaben oder der Grund, warum die Datei nicht lesbar ist
pub type Info = Result<Meta, String>;

/// Schlüssel eines Pfads (FNV-1a). Bleibt über Programmversionen gleich, er steht in der Datei.
pub fn key(p: &Path) -> u64 {
    p.to_string_lossy().bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn lower_priority() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentThread() -> *mut std::ffi::c_void;
            fn SetThreadPriority(h: *mut std::ffi::c_void, prio: i32) -> i32;
        }
        // THREAD_PRIORITY_BELOW_NORMAL: Klang und Fenster gehen vor
        unsafe { SetThreadPriority(GetCurrentThread(), -1) };
    }
}

// ---------- Ordner durchsuchen ----------

/// Welche Dateien (nach der Endung) in die Liste dürfen
pub type Filter = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

/// Gefundene Titel und die Ordner und Archive, aus denen sie kommen
pub struct Found {
    pub files: Vec<PathBuf>,
    pub roots: Vec<PathBuf>,
}

/// Eine laufende Suche; wird sie verworfen, bricht sie ab
pub struct Search {
    pub rx: Receiver<Found>,
    begun: Instant,
    count: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl Search {
    /// Dauert sie schon so lange, dass inzwischen etwas anderes laufen kann?
    pub fn is_long(&self) -> bool {
        self.begun.elapsed() > Duration::from_secs(10)
    }

    /// Zahl der bisher gefundenen Titel
    pub fn count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Walk {
    wanted: Filter,
    files: Vec<PathBuf>,
    count: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

/// Sucht Titel in Dateien, Ordnern (mit Unterordnern) und ZIP-Archiven
pub fn collect(paths: &[PathBuf], wanted: Filter) -> Search {
    // Volle Pfade, damit Titel und ihr Ordner zusammenpassen (auch bei Angaben wie „Musik\“)
    let paths: Vec<PathBuf> = paths.iter().map(|p| std::path::absolute(p).unwrap_or_else(|_| p.clone())).collect();
    let (tx, rx) = channel();
    let search = Search { rx, begun: Instant::now(), count: Default::default(), stop: Default::default() };
    let mut w = Walk { wanted, files: Vec::new(), count: search.count.clone(), stop: search.stop.clone() };
    std::thread::spawn(move || {
        for p in &paths {
            w.walk(p, p.is_dir(), 0);
        }
        let roots = if w.files.is_empty() { Vec::new() } else { paths.into_iter().filter(|p| p.is_dir() || archive::is_archive(p)).collect() };
        let _ = tx.send(Found { files: w.files, roots });
    });
    search
}

impl Walk {
    fn walk(&mut self, p: &Path, dir: bool, depth: u32) {
        if self.stop.load(Ordering::Relaxed) {
            return;
        }
        if dir {
            if depth > 16 {
                return;
            }
            let Ok(rd) = std::fs::read_dir(p) else { return };
            let mut items: Vec<(PathBuf, bool)> = rd
                .flatten()
                .map(|e| {
                    let path = e.path();
                    // Die Art steht schon im Verzeichnis; nur bei Verknüpfungen ist nachzusehen
                    let dir = match e.file_type() {
                        Ok(t) if !t.is_symlink() => t.is_dir(),
                        _ => path.is_dir(),
                    };
                    (path, dir)
                })
                .collect();
            items.sort_by_cached_key(|a| a.0.to_string_lossy().to_lowercase());
            for (it, d) in items {
                self.walk(&it, d, depth + 1);
            }
        } else if archive::is_archive(p) {
            self.files.extend(archive::members(p, |m| (self.wanted)(m)));
        } else if (self.wanted)(p) {
            self.files.push(p.to_path_buf());
        }
        self.count.store(self.files.len(), Ordering::Relaxed);
    }
}

// ---------- Gemerkte Titel ----------

/// Größe und Änderungszeit (ms seit 1970): daran ist zu erkennen, dass eine Datei noch dieselbe ist
type Stamp = (u64, u64);

fn stamp_of(m: &std::fs::Metadata) -> Stamp {
    let ms = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
    (m.len(), ms)
}

fn stamp(p: &Path) -> Option<Stamp> {
    match std::fs::metadata(p) {
        Ok(m) => Some(stamp_of(&m)),
        // Titel in einem ZIP-Archiv: es gilt das Archiv
        Err(_) => archive::split(p).and_then(|(zip, _)| std::fs::metadata(zip).ok()).map(|m| stamp_of(&m)),
    }
}

struct Rec {
    stamp: Stamp,
    info: Info,
}

#[derive(Default)]
pub struct Cache {
    /// Wofür die Angaben gelten (Version der Bibliothek, Sprache); steht in der ersten Zeile
    head: String,
    map: HashMap<u64, Rec>,
    changed: bool,
}

/// Mehr merkt sich die Datei nicht; darüber fängt sie neu an
const MAX_CACHED: usize = 1_000_000;
const FORMAT: &str = "titel 1 ";

impl Cache {
    fn file() -> PathBuf {
        crate::settings::data_dir().join("titel.txt")
    }

    /// `head`: siehe `Cache::head`. Passt es nicht mehr, zählen Fehler nicht und mit `strict`
    /// gar nichts.
    pub fn load(head: &str, strict: bool) -> Cache {
        Self::parse(&std::fs::read_to_string(Self::file()).unwrap_or_default(), head, strict)
    }

    /// Eine Zeile je Datei: Schlüssel, Größe, Zeit, Dauer, Art, Songtitel; bei nicht lesbaren
    /// „-“ statt der Dauer und der Grund statt des Titels
    fn parse(text: &str, head: &str, strict: bool) -> Cache {
        let mut c = Cache { head: head.to_string(), ..Default::default() };
        let mut lines = text.lines();
        let Some(old) = lines.next().and_then(|l| l.strip_prefix(FORMAT)) else { return c };
        let same = old == head;
        if strict && !same {
            return c;
        }
        for l in lines {
            let f: Vec<&str> = l.splitn(6, '\t').collect();
            let &[k, size, ms, secs, kind, title] = f.as_slice() else { continue };
            let (Ok(k), Ok(size), Ok(ms)) = (u64::from_str_radix(k, 16), size.parse(), ms.parse()) else { continue };
            let info = match secs.parse::<f64>() {
                Ok(secs) if secs.is_finite() => Ok(Meta { title: title.into(), kind: kind.into(), secs }),
                _ if secs == "-" && same => Err(title.into()),
                _ => continue,
            };
            c.map.insert(k, Rec { stamp: (size, ms), info });
        }
        c
    }

    fn text(&self) -> String {
        // Eine Zeile je Datei: Zeilenumbrüche und Tabulatoren dürfen nicht hinein
        let clean = |s: &str| s.replace(|c: char| c.is_control(), " ");
        let mut s = String::with_capacity(self.map.len() * 72 + 64);
        let _ = writeln!(s, "{FORMAT}{}", self.head);
        for (k, r) in &self.map {
            let (size, ms) = r.stamp;
            let _ = match &r.info {
                Ok(m) => writeln!(s, "{k:016x}\t{size}\t{ms}\t{}\t{}\t{}", m.secs, clean(&m.kind), clean(&m.title)),
                Err(e) => writeln!(s, "{k:016x}\t{size}\t{ms}\t-\t\t{}", clean(e)),
            };
        }
        s
    }

    pub fn save(&mut self) {
        if !self.changed {
            return;
        }
        self.changed = false;
        let _ = std::fs::create_dir_all(crate::settings::data_dir());
        let tmp = Self::file().with_extension("txt.tmp");
        if std::fs::write(&tmp, self.text()).is_ok() {
            let _ = std::fs::rename(&tmp, Self::file());
        }
    }

    /// Was zuletzt bekannt war, ohne zu prüfen, ob sich die Datei geändert hat
    pub fn get(&self, p: &Path) -> Option<&Info> {
        self.map.get(&key(p)).map(|r| &r.info)
    }

    fn put(&mut self, p: &Path, stamp: Stamp, info: &Info) {
        if self.map.len() >= MAX_CACHED {
            self.map.clear();
        }
        self.map.insert(key(p), Rec { stamp, info: info.clone() });
        self.changed = true;
    }
}

pub fn lock(c: &Mutex<Cache>) -> MutexGuard<'_, Cache> {
    c.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------- Leser ----------

/// Auftrag an den Leser: bei neuen und geänderten Dateien Songtitel und Dauer lesen
pub struct Job {
    /// Mit `true`, wenn die Liste die Angaben schon zeigt
    pub paths: Vec<(PathBuf, bool)>,
    /// Die ganze Liste: ersetzt alles, was noch wartet, und prüft erst, welche Dateien es gibt
    pub all: bool,
    /// Das Ergebnis dieser Prüfung ansagen
    pub report: bool,
}

pub enum Reply {
    /// Welche Dateien es gerade gibt und welche nicht
    Checked { found: HashSet<PathBuf>, missing: HashSet<PathBuf>, report: bool },
    Info(PathBuf, Info),
}

pub struct Scanner {
    pub tx: Sender<Job>,
    pub rx: Receiver<Reply>,
    waiting: Arc<AtomicUsize>,
}

impl Scanner {
    /// So viele Dateien sind noch zu lesen
    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::Relaxed)
    }
}

/// Wertet den Inhalt einer Datei aus
pub type Parse = fn(&Path, &[u8]) -> Info;

/// Begrenzt, wie viel zugleich im Speicher liegt. Eine sehr große Datei (Black MIDI) kommt erst
/// dran, wenn alles andere fertig ist.
#[derive(Default)]
struct Room {
    used: Mutex<u64>,
    free: Condvar,
}

const MAX_LOADED: u64 = 32 << 20;

impl Room {
    fn enter(&self, size: u64) {
        let mut used = self.used.lock().unwrap_or_else(|e| e.into_inner());
        while *used > 0 && *used + size > MAX_LOADED {
            used = self.free.wait(used).unwrap_or_else(|e| e.into_inner());
        }
        *used += size;
    }

    fn leave(&self, size: u64) {
        *self.used.lock().unwrap_or_else(|e| e.into_inner()) -= size;
        self.free.notify_all();
    }
}

struct Work {
    path: PathBuf,
    stamp: Option<Stamp>,
    /// In `Room` angemeldete Größe
    size: u64,
    data: std::io::Result<Vec<u8>>,
}

pub fn spawn(cache: Arc<Mutex<Cache>>, parse: Parse) -> Scanner {
    let (tx, jobs) = channel::<Job>();
    let (out, rx) = channel::<Reply>();
    let waiting = Arc::new(AtomicUsize::new(0));
    let left = waiting.clone();
    let _ = std::thread::Builder::new().name("titel".into()).spawn(move || run(jobs, out, cache, parse, left));
    Scanner { tx, rx, waiting }
}

/// Welche Dateien gibt es? Liefert die vorhandenen mit ihrem Stand und die fehlenden. Liegen
/// mehrere im selben Ordner, reicht dessen Verzeichnis; einzeln nachzusehen dauert auf einer
/// Festplatte viel länger.
fn check(paths: Vec<(PathBuf, bool)>) -> (Vec<(PathBuf, bool, Option<Stamp>)>, HashSet<PathBuf>) {
    let mut single = Checker::default();
    let (mut found, mut missing) = (Vec::with_capacity(paths.len()), HashSet::new());
    let mut rest = paths.into_iter().peekable();
    while let Some(first) = rest.next() {
        let parent = first.0.parent().map(Path::to_path_buf);
        let mut group = vec![first];
        while let Some(next) = rest.next_if(|x| x.0.parent() == parent.as_deref()) {
            group.push(next);
        }
        let mut names: HashMap<String, Stamp> = HashMap::new();
        // Fehlt schon die erste Datei, ist vielleicht das ganze Laufwerk weg: dann nicht auflisten
        if let Some(dir) = parent.filter(|_| group.len() >= 4 && !single.missing(&group[0].0)) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if let Ok(m) = e.metadata() {
                    if m.is_file() {
                        names.insert(e.file_name().to_string_lossy().to_lowercase(), stamp_of(&m));
                    }
                }
            }
        }
        for (path, shown) in group {
            let listed = path.file_name().and_then(|n| names.get(&n.to_string_lossy().to_lowercase())).copied();
            if listed.is_some() || !single.missing(&path) {
                found.push((path, shown, listed));
            } else {
                missing.insert(path);
            }
        }
    }
    (found, missing)
}

fn run(jobs: Receiver<Job>, out: Sender<Reply>, cache: Arc<Mutex<Cache>>, parse: Parse, waiting: Arc<AtomicUsize>) {
    lower_priority();
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4);
    let (work, take) = sync_channel::<Work>(workers * 2);
    let take = Arc::new(Mutex::new(take));
    let room = Arc::new(Room::default());
    for _ in 0..workers {
        let (take, out, cache, room) = (take.clone(), out.clone(), cache.clone(), room.clone());
        std::thread::spawn(move || {
            lower_priority();
            loop {
                let next = take.lock().unwrap_or_else(|e| e.into_inner()).recv();
                let Ok(w) = next else { return };
                // Ein Fehler beim Auswerten einer Datei darf den Leser nicht anhalten
                let info = match &w.data {
                    Ok(d) => std::panic::catch_unwind(|| parse(&w.path, d)).unwrap_or_else(|_| Err(String::new())),
                    Err(e) => Err(e.to_string()),
                };
                // Ein Lesefehler der Platte ist morgen vielleicht weg: nicht merken
                if let (true, Some(s)) = (w.data.is_ok(), w.stamp) {
                    lock(&cache).put(&w.path, s, &info);
                }
                drop(w.data);
                room.leave(w.size);
                if out.send(Reply::Info(w.path, info)).is_err() {
                    return;
                }
            }
        });
    }

    let mut queue: VecDeque<(PathBuf, bool, Option<Stamp>)> = VecDeque::new();
    let mut saved = Instant::now();
    loop {
        waiting.store(queue.len(), Ordering::Relaxed);
        // Neue Aufträge gehen vor: F5 soll nicht warten, bis alles gelesen ist
        let job = match jobs.try_recv() {
            Ok(j) => Some(j),
            Err(TryRecvError::Disconnected) => return,
            Err(TryRecvError::Empty) if !queue.is_empty() => None,
            Err(TryRecvError::Empty) => match jobs.recv_timeout(Duration::from_secs(3)) {
                Ok(j) => Some(j),
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {
                    lock(&cache).save();
                    let Ok(j) = jobs.recv() else { return };
                    Some(j)
                }
            },
        };
        match job {
            Some(job) if job.all => {
                queue.clear();
                let (found, missing) = check(job.paths);
                let checked = Reply::Checked { found: found.iter().map(|f| f.0.clone()).collect(), missing, report: job.report };
                if out.send(checked).is_err() {
                    return;
                }
                queue.extend(found);
            }
            Some(job) => queue.extend(job.paths.into_iter().map(|(p, shown)| (p, shown, None))),
            None => {}
        }
        // Bekanntes ist schnell erledigt, gelesen wird je Runde nur eine Datei
        while let Some((path, shown, listed)) = queue.pop_front() {
            let now = listed.or_else(|| stamp(&path));
            let known = lock(&cache).map.get(&key(&path)).filter(|r| Some(r.stamp) == now).map(|r| (!shown).then(|| r.info.clone()));
            match known {
                Some(None) => {}
                Some(Some(info)) => {
                    if out.send(Reply::Info(path, info)).is_err() {
                        return;
                    }
                }
                None => {
                    let size = now.map_or(0, |s| s.0);
                    room.enter(size);
                    let data = archive::read(&path);
                    if work.send(Work { path, stamp: now, size, data }).is_err() {
                        return;
                    }
                    break;
                }
            }
        }
        if saved.elapsed() > Duration::from_secs(120) {
            lock(&cache).save();
            saved = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("{}-{name}-{}", env!("CARGO_PKG_NAME"), std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn meta(title: &str, secs: f64) -> Info {
        Ok(Meta { title: title.into(), kind: "Art".into(), secs })
    }

    #[test]
    fn folders_are_searched_in_order() {
        let d = temp("suche");
        std::fs::create_dir_all(d.join("b").join("Tief")).unwrap();
        for f in ["Z.aa", "a.AA", "notiz.txt", "b/Tief/c.bb", "b/A.aa", "b/ohne"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let wanted: Filter = Arc::new(|p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("aa") || e == "bb"));
        let s = collect(&[d.clone(), d.join("Z.aa")], wanted.clone());
        let f = s.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let want = [d.join("a.AA"), d.join("b").join("A.aa"), d.join("b").join("Tief").join("c.bb"), d.join("Z.aa"), d.join("Z.aa")];
        assert_eq!(f.files, want);
        assert_eq!(f.roots, std::slice::from_ref(&d), "nur der Ordner, nicht die einzelne Datei");
        assert_eq!(s.count(), 5);
        let none = collect(&[d.join("b").join("ohne"), d.join("fehlt")], wanted);
        let f = none.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(f.files.is_empty() && f.roots.is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn titles_survive_the_file() {
        let mut c = Cache { head: "0.8".into(), ..Default::default() };
        let (a, b) = (Path::new(r"C:\M\Grüße.aa"), Path::new(r"C:\M\kaputt.aa"));
        c.put(a, (12, 345), &meta("Ein – Titel\nmit\tUmbruch", 61.25));
        c.put(b, (1, 2), &Err("kaputt".into()));
        let text = c.text();
        let back = Cache::parse(&text, "0.8", true);
        assert_eq!(back.get(a), Some(&meta("Ein – Titel mit Umbruch", 61.25)));
        assert_eq!(back.get(b), Some(&Err("kaputt".into())));
        assert_eq!(back.map[&key(a)].stamp, (12, 345));
        assert!(!back.changed);
        // Neue Bibliothek: Unlesbares noch einmal versuchen, Bekanntes behalten
        let newer = Cache::parse(&text, "0.9", false);
        assert!(newer.get(a).is_some() && newer.get(b).is_none());
        assert!(Cache::parse(&text, "0.9", true).map.is_empty());
        // Beschädigte Zeilen und fremde Dateien stören nicht
        let cut = &text[..text.len() - 3];
        assert!(Cache::parse(&format!("{cut}\nquatsch\n1\t2\n"), "0.8", false).map.len() <= 2);
        assert!(Cache::parse("{\"a\": 1}", "x", false).map.is_empty());
    }

    #[test]
    fn missing_files_are_noticed_in_every_way() {
        let d = temp("pruefung");
        let name = |i: usize| d.join(format!("{i}.AA"));
        for i in 0..6 {
            std::fs::write(name(i), vec![b'x'; i + 1]).unwrap();
        }
        // Sechs aus einem Ordner (über das Verzeichnis, Groß- und Kleinschreibung egal), dazu
        // eine fehlende, ein ganzer Ordner ohne Dateien und ein fehlendes Laufwerk
        let mut list: Vec<(PathBuf, bool)> = (0..6).map(|i| (d.join(format!("{i}.aa")), false)).collect();
        list.push((d.join("weg.aa"), false));
        let gone: Vec<PathBuf> = (0..5).map(|i| d.join("fehlt").join(format!("{i}.aa"))).chain([PathBuf::from(r"\\?\Q:\weg\1.aa")]).collect();
        list.extend(gone.iter().map(|p| (p.clone(), true)));
        let (found, missing) = check(list);
        assert_eq!(found.iter().map(|f| f.2.map(|s| s.0)).collect::<Vec<_>>(), (1..=6).map(Some).collect::<Vec<_>>());
        assert_eq!(found[3].2, stamp(&name(3)), "Verzeichnis und Datei nennen denselben Stand");
        assert_eq!(missing.len(), 7);
        assert!(gone.iter().all(|p| missing.contains(p)));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Wartet auf die Antworten zu einem Auftrag: (vorhanden, fehlend, Angaben)
    fn answers(s: &Scanner, infos: usize) -> (usize, usize, Vec<(PathBuf, Info)>) {
        let (mut there, mut gone, mut list) = (0, 0, Vec::new());
        let mut checked = false;
        while !checked || list.len() < infos {
            match s.rx.recv_timeout(Duration::from_secs(20)).expect("Antwort") {
                Reply::Checked { found, missing, .. } => (there, gone, checked) = (found.len(), missing.len(), true),
                Reply::Info(p, i) => list.push((p, i)),
            }
        }
        // Mehr darf nicht kommen
        assert!(s.rx.recv_timeout(Duration::from_millis(300)).is_err());
        (there, gone, list)
    }

    #[test]
    fn unchanged_files_are_read_only_once() {
        fn parse(_: &Path, d: &[u8]) -> Info {
            match d {
                b"Absturz" => panic!("beim Auswerten"),
                _ if d.starts_with(b"gut") => meta(&String::from_utf8_lossy(d), d.len() as f64),
                _ => Err("schlecht".into()),
            }
        }
        let d = temp("leser");
        let (good, bad, crash) = (d.join("gut.aa"), d.join("schlecht.aa"), d.join("absturz.aa"));
        std::fs::write(&good, b"gut").unwrap();
        std::fs::write(&bad, b"nichts").unwrap();
        std::fs::write(&crash, b"Absturz").unwrap();
        let cache = Arc::new(Mutex::new(Cache::default()));
        let s = spawn(cache.clone(), parse);
        let job = |shown| Job {
            paths: vec![(good.clone(), shown), (bad.clone(), shown), (crash.clone(), shown), (d.join("weg.aa"), false)],
            report: false,
            all: true,
        };
        s.tx.send(job(false)).unwrap();
        let (there, gone, list) = answers(&s, 3);
        assert_eq!((there, gone), (3, 1));
        let of = |l: &[(PathBuf, Info)], p: &Path| l.iter().find(|x| x.0 == p).unwrap().1.clone();
        assert_eq!(of(&list, &good), meta("gut", 3.0));
        assert_eq!(of(&list, &bad), Err("schlecht".into()));
        assert!(of(&list, &crash).is_err());
        // Bekannt und schon angezeigt: nichts zu melden; nicht angezeigt: aus dem Speicher
        s.tx.send(job(true)).unwrap();
        assert!(answers(&s, 0).2.is_empty());
        lock(&cache).map.get_mut(&key(&good)).unwrap().info = meta("gemerkt", 5.0);
        s.tx.send(job(false)).unwrap();
        assert_eq!(of(&answers(&s, 3).2, &good), meta("gemerkt", 5.0));
        // Datei geändert: neu lesen, obwohl schon etwas angezeigt wird
        std::fs::write(&bad, b"gut geworden").unwrap();
        s.tx.send(job(true)).unwrap();
        assert_eq!(answers(&s, 1).2, [(bad.clone(), meta("gut geworden", 12.0))]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn big_files_wait_for_the_others() {
        let room = Arc::new(Room::default());
        room.enter(MAX_LOADED * 4);
        let (tx, rx) = channel();
        let r = room.clone();
        std::thread::spawn(move || {
            r.enter(1);
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        room.leave(MAX_LOADED * 4);
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
    }
}