//! Export: rendert Module mit der Klangkette des Players und speichert sie als WAV, FLAC oder
//! MP3, einzeln oder als Stapel. (Dateiformate wie in MIDI Studio.)

use crate::dsp::Dsp;
use crate::loudness;
use crate::openmpt::{Module, RENDER_INTERPOLATIONFILTER_LENGTH};
use crate::player;
use crate::settings::{RepeatMode, Settings};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Fehlertext eines abgebrochenen Exports (wird nicht angezeigt)
pub const CANCELLED: &str = "Abgebrochen";
/// Länger wird kein Modul exportiert (Schutz vor Stücken, die nie enden)
const MAX_SECONDS: u64 = 4 * 3600;
/// So lange darf der Hall am Ende höchstens ausklingen
const MAX_TAIL_SECONDS: u64 = 8;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Format {
    #[default]
    Wav16,
    Wav24,
    WavFloat,
    Flac16,
    Flac24,
    Mp3_128,
    Mp3_192,
    Mp3_256,
    Mp3_320,
}

impl Format {
    pub const ALL: [Format; 9] = [
        Format::Wav16,
        Format::Wav24,
        Format::WavFloat,
        Format::Flac16,
        Format::Flac24,
        Format::Mp3_128,
        Format::Mp3_192,
        Format::Mp3_256,
        Format::Mp3_320,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Format::Wav16 => tl!("WAV, 16 Bit (CD-Qualität)"),
            Format::Wav24 => tl!("WAV, 24 Bit"),
            Format::WavFloat => tl!("WAV, 32 Bit Gleitkomma"),
            Format::Flac16 => tl!("FLAC, 16 Bit (verlustfrei gepackt)"),
            Format::Flac24 => tl!("FLAC, 24 Bit (verlustfrei gepackt)"),
            Format::Mp3_128 => tl!("MP3, 128 kBit/s"),
            Format::Mp3_192 => tl!("MP3, 192 kBit/s"),
            Format::Mp3_256 => tl!("MP3, 256 kBit/s"),
            Format::Mp3_320 => tl!("MP3, 320 kBit/s"),
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Format::Wav16 | Format::Wav24 | Format::WavFloat => "wav",
            Format::Flac16 | Format::Flac24 => "flac",
            _ => "mp3",
        }
    }

    fn mp3_bitrate(self) -> Option<mp3lame_encoder::Bitrate> {
        use mp3lame_encoder::Bitrate::*;
        match self {
            Format::Mp3_128 => Some(Kbps128),
            Format::Mp3_192 => Some(Kbps192),
            Format::Mp3_256 => Some(Kbps256),
            Format::Mp3_320 => Some(Kbps320),
            _ => None,
        }
    }

    /// MP3 kennt höchstens 48 kHz
    pub fn max_rate(self) -> u32 {
        if self.mp3_bitrate().is_some() {
            48000
        } else {
            192_000
        }
    }
}

/// Zuletzt gewählte Werte des Exportdialogs
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct ExportSettings {
    pub format: Format,
    pub sample_rate: u32,
    /// Klangeinstellungen des Players anwenden (sonst libopenmpt unbearbeitet)
    pub sound: bool,
    /// Jedes Unterlied als eigene Datei
    pub subsongs: bool,
    /// Unterordner wie in der Titelliste anlegen
    pub folders: bool,
    pub overwrite: bool,
    pub folder: Option<PathBuf>,
}

impl Default for ExportSettings {
    fn default() -> Self {
        ExportSettings { format: Format::Wav16, sample_rate: 44100, sound: true, subsongs: true, folders: true, overwrite: false, folder: None }
    }
}

/// Ein Titel des Stapels
pub struct Job {
    pub path: PathBuf,
    pub out_dir: PathBuf,
    /// Name der Ausgabedatei ohne Endung
    pub stem: String,
    /// Schon gemessene Lautheit; sonst wird bei Bedarf vor dem Rendern gemessen
    pub lufs: Option<f32>,
}

#[derive(Clone)]
pub struct Options {
    pub format: Format,
    pub sample_rate: u32,
    pub subsongs: bool,
    pub overwrite: bool,
    /// Klangeinstellungen; Wiederholung und Lautstärke des Players gelten nicht
    pub sound: Settings,
}

// ---------------------------------------------------------------------------
// Rendern
// ---------------------------------------------------------------------------

/// Bekommt den Fortschritt (0..1) und gibt `false` zurück, wenn abgebrochen werden soll
type Progress<'a> = &'a mut dyn FnMut(f64) -> bool;

/// Liefert das Modul mit Klangkette blockweise
struct Source<'a> {
    m: Module,
    dsp: Dsp,
    rate: u32,
    total: f64,
    /// Frames aus dem Modul
    frames: u64,
    /// Anfang verwerfen, der nur aus der Verzögerung des Limiters besteht
    skip: usize,
    ended: bool,
    /// Nach dem Ende noch nachzuschieben, damit die Verzögerung herauskommt
    flush: usize,
    /// Mit Hall: Frames, die er höchstens noch ausklingt (0 = ohne Hall oder fertig)
    tail: usize,
    progress: Progress<'a>,
}

impl<'a> Source<'a> {
    fn new(m: Module, sound: &Settings, norm_db: f32, rate: u32, progress: Progress<'a>) -> Source<'a> {
        let mut dsp = Dsp::new(rate);
        let params = player::dsp_params_for(sound, norm_db);
        dsp.set_params(params);
        dsp.jump_gain();
        let look = dsp.latency();
        let tail = if params.reverb > 0.001 { (MAX_TAIL_SECONDS * rate as u64) as usize } else { 0 };
        let total = m.duration().max(0.001);
        Source { m, dsp, rate, total, frames: 0, skip: look, ended: false, flush: look, tail, progress }
    }

    /// Füllt `dst` (verschachtelt L/R) ganz, nur am Ende weniger; gibt die Zahl der Frames
    /// zurück (0 = fertig)
    fn read(&mut self, dst: &mut [f32]) -> Result<usize, String> {
        let want = dst.len() / 2;
        let mut filled = 0;
        while filled < want {
            let part = &mut dst[filled * 2..want * 2];
            let mut got = 0;
            if !self.ended {
                got = self.m.read_stereo(self.rate, part);
                self.frames += got as u64;
                self.ended = got == 0 || self.frames > MAX_SECONDS * self.rate as u64;
            }
            let from_tail = got == 0;
            if from_tail {
                got = if self.tail > 0 { self.tail } else { self.flush }.min(want - filled);
                if got == 0 {
                    break;
                }
                part[..got * 2].fill(0.0);
            }
            self.dsp.process(&mut part[..got * 2]);
            if from_tail {
                if self.tail > 0 {
                    self.tail -= got;
                    // Verklungen: der Limiter hat dann auch nichts mehr zurückgehalten
                    if self.tail == 0 || part[..got * 2].iter().all(|x| x.abs() < 1e-4) {
                        (self.tail, self.flush) = (0, 0);
                    }
                } else {
                    self.flush -= got;
                }
            }
            let drop = self.skip.min(got);
            if drop > 0 {
                part.copy_within(drop * 2..got * 2, 0);
                self.skip -= drop;
                got -= drop;
            }
            filled += got;
        }
        let done = (self.frames as f64 / self.rate as f64 / self.total).min(1.0);
        if !(self.progress)(done) {
            return Err(CANCELLED.into());
        }
        Ok(filled)
    }
}

// ---------------------------------------------------------------------------
// Dateiformate
// ---------------------------------------------------------------------------

fn io(e: std::io::Error) -> String {
    e.to_string()
}

/// Dreiecksverteiltes Rauschen (TPDF) gegen Quantisierungsverzerrung bei 16 Bit
struct Dither(u32);

impl Dither {
    fn next(&mut self) -> f32 {
        let mut u = || {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0 as f32 / u32::MAX as f32
        };
        u() - u()
    }
}

fn to_i16(x: f32, d: &mut Dither) -> i32 {
    (x * 32767.0 + d.next()).round().clamp(-32768.0, 32767.0) as i32
}

fn to_i24(x: f32) -> i32 {
    (x * 8_388_607.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32
}

fn encode(src: &mut Source, out: &Path, fmt: Format, title: &str, artist: &str) -> Result<(), String> {
    match fmt {
        Format::Wav16 | Format::Wav24 | Format::WavFloat => write_wav(src, out, fmt),
        Format::Flac16 => write_flac(src, out, 16),
        Format::Flac24 => write_flac(src, out, 24),
        _ => write_mp3(src, out, fmt, title, artist),
    }
}

fn write_wav(src: &mut Source, out: &Path, fmt: Format) -> Result<(), String> {
    let (bits, sample_format) = match fmt {
        Format::Wav16 => (16, hound::SampleFormat::Int),
        Format::Wav24 => (24, hound::SampleFormat::Int),
        _ => (32, hound::SampleFormat::Float),
    };
    let spec = hound::WavSpec { channels: 2, sample_rate: src.rate, bits_per_sample: bits, sample_format };
    let mut w = hound::WavWriter::create(out, spec).map_err(|e| e.to_string())?;
    let mut buf = vec![0f32; 8192];
    let mut d = Dither(0x9E37_79B9);
    loop {
        let n = src.read(&mut buf)?;
        if n == 0 {
            break;
        }
        for &x in &buf[..n * 2] {
            let r = match fmt {
                Format::Wav16 => w.write_sample(to_i16(x, &mut d) as i16),
                Format::Wav24 => w.write_sample(to_i24(x)),
                _ => w.write_sample(x),
            };
            r.map_err(|e| e.to_string())?;
        }
    }
    w.finalize().map_err(|e| e.to_string())
}

fn write_flac(src: &mut Source, out: &Path, bits: usize) -> Result<(), String> {
    use flacenc::component::{BitRepr, Stream};
    use flacenc::error::Verify;
    use flacenc::source::{Context, Fill, FrameBuf};
    let fe = |e: &dyn std::fmt::Debug| format!("FLAC: {e:?}");
    let cfg = flacenc::config::Encoder::default().into_verified().map_err(|e| fe(&e))?;
    let bs = cfg.block_size;
    let mut stream = Stream::new(src.rate as usize, 2, bits).map_err(|e| fe(&e))?;
    stream.stream_info_mut().set_block_sizes(bs, bs).map_err(|e| fe(&e))?;
    // Kopf vorab; Länge, Prüfsumme und Rahmengrößen werden am Ende nachgetragen (gleiche Länge)
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).map_err(|e| fe(&e))?;
    let mut f = BufWriter::with_capacity(1 << 20, File::create(out).map_err(io)?);
    f.write_all(sink.as_slice()).map_err(io)?;
    let mut fb = FrameBuf::with_size(2, bs).map_err(|e| fe(&e))?;
    let mut ctx = Context::new(bits, 2);
    let mut fl = vec![0f32; bs * 2];
    let mut ints = vec![0i32; bs * 2];
    let mut d = Dither(0x2545_F491);
    loop {
        let n = src.read(&mut fl)?;
        if n == 0 {
            break;
        }
        for i in 0..n * 2 {
            ints[i] = if bits == 16 { to_i16(fl[i], &mut d) } else { to_i24(fl[i]) };
        }
        fb.fill_interleaved(&ints[..n * 2]).map_err(|e| fe(&e))?;
        ctx.fill_interleaved(&ints[..n * 2]).map_err(|e| fe(&e))?;
        let frame = flacenc::encode_fixed_size_frame(&cfg, &fb, ctx.current_frame_number().unwrap_or(0), stream.stream_info())
            .map_err(|e| fe(&e))?;
        stream.stream_info_mut().update_frame_info(&frame);
        sink.clear();
        frame.write(&mut sink).map_err(|e| fe(&e))?;
        f.write_all(sink.as_slice()).map_err(io)?;
    }
    let info = stream.stream_info_mut();
    info.set_md5_digest(&ctx.md5_digest());
    info.set_total_samples(ctx.total_samples());
    // Feste Blockgröße (nur der letzte Block darf kürzer sein, zählt laut FLAC aber nicht mit)
    info.set_block_sizes(bs, bs).map_err(|e| fe(&e))?;
    sink.clear();
    stream.write(&mut sink).map_err(|e| fe(&e))?;
    let mut file = f.into_inner().map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(0)).map_err(io)?;
    file.write_all(sink.as_slice()).map_err(io)
}

fn write_mp3(src: &mut Source, out: &Path, fmt: Format, title: &str, artist: &str) -> Result<(), String> {
    use mp3lame_encoder::{Builder, FlushNoGap, Id3Tag, InterleavedPcm, Mode, Quality};
    let mut b = Builder::new().ok_or(crate::i18n::t("Der MP3-Kodierer konnte nicht starten"))?;
    let be = |e: mp3lame_encoder::BuildError| format!("MP3: {e}");
    b.set_num_channels(2).map_err(be)?;
    b.set_sample_rate(src.rate).map_err(be)?;
    b.set_brate(fmt.mp3_bitrate().unwrap_or(mp3lame_encoder::Bitrate::Kbps192)).map_err(be)?;
    b.set_mode(Mode::JointStereo).map_err(be)?;
    b.set_quality(Quality::NearBest).map_err(be)?;
    // LAME erwartet Latin-1
    let latin1 = |s: &str| -> Vec<u8> { s.chars().map(|c| if (c as u32) < 256 { c as u32 as u8 } else { b'?' }).collect() };
    let (title, artist) = (latin1(title), latin1(artist));
    b.set_id3_tag(Id3Tag { title: &title, artist: &artist, album: b"", album_art: b"", year: b"", comment: b"MOD Player" })
        .map_err(|e| format!("MP3: {e:?}"))?;
    let mut enc = b.build().map_err(be)?;
    let ee = |e: mp3lame_encoder::EncodeError| format!("MP3: {e}");
    let mut f = BufWriter::with_capacity(1 << 20, File::create(out).map_err(io)?);
    let mut pcm = vec![0f32; 8192];
    let mut mp3 = Vec::new();
    loop {
        let n = src.read(&mut pcm)?;
        if n == 0 {
            break;
        }
        mp3.clear();
        mp3.reserve(n * 5 / 4 + 7200);
        enc.encode_to_vec(InterleavedPcm(&pcm[..n * 2]), &mut mp3).map_err(ee)?;
        f.write_all(&mp3).map_err(io)?;
    }
    mp3.clear();
    mp3.reserve(7200);
    enc.flush_to_vec::<FlushNoGap>(&mut mp3).map_err(ee)?;
    f.write_all(&mp3).map_err(io)?;
    let mut file = f.into_inner().map_err(|e| e.to_string())?;
    // LAME-Info-Rahmen (Länge, Verzögerung) an den Anfang der Audiodaten
    if enc.is_lame_tag_written() {
        let mut tag = Vec::with_capacity(enc.lame_tag_size());
        if enc.lame_tag_encode_to_vec(&mut tag).is_some() {
            file.seek(SeekFrom::Start(enc.id3v2_tag_size() as u64)).map_err(io)?;
            file.write_all(&tag).map_err(io)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Namen und Ordner
// ---------------------------------------------------------------------------

/// Freier Dateiname: „Name.wav“, sonst „Name (2).wav“ usw.
fn target_path(dir: &Path, name: &str, ext: &str, overwrite: bool) -> PathBuf {
    let first = dir.join(format!("{name}.{ext}"));
    if overwrite || !first.exists() {
        return first;
    }
    (2..).map(|i| dir.join(format!("{name} ({i}).{ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Zeichen, die Windows in Dateinamen nicht erlaubt, ersetzen
pub fn safe_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    let t = t.trim().trim_end_matches('.').to_string();
    if t.is_empty() {
        "Export".into()
    } else {
        t
    }
}

/// Unterordner je Titel wie im Baum: ab dem hinzugefügten Ordner (oder ZIP-Archiv), ohne den
/// Anfang, den alle gemeinsam haben
pub fn sub_dirs(paths: &[PathBuf], roots: &[PathBuf]) -> Vec<PathBuf> {
    let part = |c: &std::ffi::OsStr| {
        let s = c.to_string_lossy();
        let zip = s.len() > 4 && s.to_ascii_lowercase().ends_with(".zip");
        safe_name(if zip { &s[..s.len() - 4] } else { &s })
    };
    let mut dirs: Vec<Vec<String>> = paths
        .iter()
        .map(|p| {
            let Some(root) = roots.iter().filter(|r| p.starts_with(r)).max_by_key(|r| r.components().count()) else { return Vec::new() };
            let below = p.strip_prefix(root).ok().and_then(|r| r.parent()).unwrap_or(Path::new(""));
            let names = below.components().filter_map(|c| if let Component::Normal(n) = c { Some(part(n)) } else { None });
            root.file_name().map(part).into_iter().chain(names).collect()
        })
        .collect();
    let common = match dirs.split_first() {
        Some((first, rest)) => rest.iter().fold(first.len(), |n, d| first.iter().zip(d).take(n).take_while(|(a, b)| a == b).count()),
        None => 0,
    };
    dirs.iter_mut().map(|d| d.drain(common..).collect()).collect()
}

/// Jobs für eine Titelauswahl; gleichnamige Titel im selben Ordner werden unterschieden
pub fn jobs(paths: &[PathBuf], roots: &[PathBuf], es: &ExportSettings, folder: &Path, lufs: impl Fn(&Path) -> Option<f32>) -> Vec<Job> {
    let subs = if es.folders { sub_dirs(paths, roots) } else { vec![PathBuf::new(); paths.len()] };
    let mut used = std::collections::HashSet::new();
    paths
        .iter()
        .zip(subs)
        .map(|(p, sub)| {
            let out_dir = if sub.as_os_str().is_empty() { folder.to_path_buf() } else { folder.join(sub) };
            let base = safe_name(&p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
            let mut stem = base.clone();
            let mut k = 2;
            while !used.insert((out_dir.clone(), stem.to_lowercase())) {
                stem = format!("{base} ({k})");
                k += 1;
            }
            Job { path: p.clone(), out_dir, stem, lufs: lufs(p) }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Ein Titel, ein Stapel
// ---------------------------------------------------------------------------

/// Exportiert einen Titel, auf Wunsch jedes Unterlied als eigene Datei
pub fn export_one(job: &Job, opts: &Options, progress: Progress) -> Result<Vec<PathBuf>, String> {
    let fmt = opts.format;
    let rate = opts.sample_rate.clamp(8000, fmt.max_rate());
    let mut sound = opts.sound.clone();
    sound.repeat = RepeatMode::Off;
    let data = crate::archive::read(&job.path).map_err(io)?;
    let load = |sub: i32| -> Result<Module, String> {
        let mut m = Module::load(&data, false)?;
        player::apply_module_settings(&sound, &mut m);
        if sub > 0 {
            m.select_subsong(sub);
        }
        Ok(m)
    };
    let mut norm = 0.0;
    if sound.normalize {
        let lufs = match job.lufs {
            Some(l) => Some(l),
            None => {
                let mut m = load(0)?;
                m.set_render_param(RENDER_INTERPOLATIONFILTER_LENGTH, 2);
                loudness::measure_module(&mut m, (sound.bass_db, sound.mid_db, sound.treble_db))
            }
        };
        norm = lufs.map_or(0.0, player::norm_gain);
    }
    std::fs::create_dir_all(&job.out_dir).map_err(|e| tf!("Ordner {}: {}", job.out_dir.display(), e))?;
    let count = if opts.subsongs { Module::load(&data, true)?.subsongs() } else { 1 };
    let mut files = Vec::new();
    for sub in 0..count {
        let m = load(sub)?;
        let name = if count > 1 { format!("{} - {}", job.stem, tf!("Unterlied {}", sub + 1)) } else { job.stem.clone() };
        let title = match m.metadata("title").trim() {
            "" => name.clone(),
            s if count > 1 => format!("{s} - {}", sub + 1),
            s => s.to_string(),
        };
        let artist = m.metadata("artist").trim().to_string();
        let out = target_path(&job.out_dir, &name, fmt.ext(), opts.overwrite);
        // Erst unter vorläufigem Namen schreiben: kein halbfertiges Ergebnis bei Fehler oder Abbruch
        let part = out.with_file_name(format!("{name}.{}.part", fmt.ext()));
        let mut step = |p: f64| progress((sub as f64 + p) / count as f64);
        let mut src = Source::new(m, &sound, norm, rate, &mut step);
        let written = encode(&mut src, &part, fmt, &title, &artist).and_then(|()| std::fs::rename(&part, &out).map_err(|e| format!("{}: {e}", out.display())));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        files.push(out);
    }
    Ok(files)
}

pub enum BatchMsg {
    /// Gesamtfortschritt 0..1 und wie viele Titel fertig sind
    Progress(f64, usize),
    /// Titel Nummer `index` ist fertig
    Done(usize, Result<Vec<PathBuf>, String>),
    Finished,
}

/// Exportiert alle Titel, mehrere gleichzeitig; die halbe Kernzahl bleibt für Wiedergabe und
/// Oberfläche frei. Blockiert bis zum Ende (in einem eigenen Thread aufrufen).
pub fn run_batch(jobs: Vec<Job>, opts: Options, cancel: Arc<AtomicBool>, send: impl Fn(BatchMsg) + Sync) {
    let n = jobs.len();
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let workers = n.min((cores / 2).clamp(1, 6));
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let parts = Mutex::new(vec![0f64; n]);
    let report = |i: usize, p: f64| {
        let total = {
            let Ok(mut v) = parts.lock() else { return };
            v[i] = p;
            v.iter().sum::<f64>() / n.max(1) as f64
        };
        send(BatchMsg::Progress(total, done.load(Ordering::Relaxed)));
    };
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loudness::lower_thread_priority();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= n || cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    // Nicht jeden Block melden, das hielte nur die Oberfläche auf
                    let mut shown = -1.0;
                    let r = export_one(&jobs[i], &opts, &mut |p| {
                        if p - shown > 0.01 {
                            shown = p;
                            report(i, p);
                        }
                        !cancel.load(Ordering::Relaxed)
                    });
                    done.fetch_add(1, Ordering::Relaxed);
                    report(i, 1.0);
                    send(BatchMsg::Done(i, r));
                }
            });
        }
    });
    send(BatchMsg::Finished);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openmpt::tests::test_mod;
    use crate::settings::Profile;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("modplayer-export-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn opts(format: Format, profile: Profile) -> Options {
        let mut sound = Settings::default();
        sound.apply_profile(profile);
        Options { format, sample_rate: 44100, subsongs: false, overwrite: false, sound }
    }

    fn job(d: &Path, file: &str, orders: &[u8]) -> Job {
        std::fs::write(d.join(file), test_mod(orders)).unwrap();
        Job { path: d.join(file), out_dir: d.join("aus"), stem: file.trim_end_matches(".mod").into(), lufs: None }
    }

    #[test]
    fn all_formats_are_readable_and_have_the_right_length() {
        let d = dir("formate");
        let j = job(&d, "a.mod", &[0]);
        let want = (Module::load(&test_mod(&[0]), true).unwrap().duration() * 44100.0) as i64;
        for fmt in [Format::Wav16, Format::Wav24, Format::WavFloat, Format::Flac16, Format::Flac24, Format::Mp3_192] {
            let files = export_one(&j, &opts(fmt, Profile::Video), &mut |_| true).unwrap();
            assert_eq!(files.len(), 1);
            let f = &files[0];
            let (frames, peak) = match fmt.ext() {
                "wav" => {
                    let mut r = hound::WavReader::open(f).unwrap();
                    let s = r.spec();
                    assert_eq!((s.channels, s.sample_rate), (2, 44100));
                    let peak = if fmt == Format::WavFloat {
                        r.samples::<f32>().map(|x| x.unwrap().abs()).fold(0.0, f32::max)
                    } else {
                        r.samples::<i32>().map(|x| x.unwrap().unsigned_abs()).max().unwrap() as f32 / (1u32 << (s.bits_per_sample - 1)) as f32
                    };
                    (r.duration() as i64, peak)
                }
                "flac" => {
                    let mut r = claxon::FlacReader::open(f).unwrap();
                    let i = r.streaminfo();
                    assert_eq!((i.channels, i.sample_rate), (2, 44100));
                    let v: Vec<i32> = r.samples().map(|x| x.unwrap()).collect();
                    assert_eq!(Some(v.len() as u64), i.samples.map(|n| n * 2));
                    let peak = v.iter().map(|x| x.unsigned_abs()).max().unwrap() as f32 / (1u32 << (i.bits_per_sample - 1)) as f32;
                    ((v.len() / 2) as i64, peak)
                }
                _ => {
                    let data = std::fs::read(f).unwrap();
                    assert!(data.starts_with(b"ID3") && data.windows(4).any(|w| w == b"Info" || w == b"Xing"));
                    assert!(data.len() as f64 > want as f64 / 44100.0 * 20_000.0, "{} Bytes", data.len());
                    continue;
                }
            };
            // libopenmpt spielt am Ende bis zu 0,1 s länger, als es als Dauer nennt
            assert!((-100..=4510).contains(&(frames - want)), "{fmt:?}: {frames} statt {want}");
            assert!((0.05..1.0).contains(&peak), "{fmt:?}: Spitze {peak}");
        }
        assert!(std::fs::read_dir(d.join("aus")).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".part")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Ohne Klangeinstellungen kommt genau das heraus, was libopenmpt liefert
    #[test]
    fn unprocessed_export_matches_libopenmpt() {
        let d = dir("genau");
        let mut o = opts(Format::WavFloat, Profile::Original);
        o.sound.interpolation_mod = 1;
        let f = export_one(&job(&d, "a.mod", &[0]), &o, &mut |_| true).unwrap().remove(0);
        let got: Vec<f32> = hound::WavReader::open(f).unwrap().samples::<f32>().map(|x| x.unwrap()).collect();
        let mut m = Module::load(&test_mod(&[0]), false).unwrap();
        player::apply_module_settings(&o.sound, &mut m);
        let mut want = vec![0f32; got.len() + 20_000];
        let mut n = 0;
        while let k @ 1.. = m.read_stereo(44100, &mut want[n * 2..]) {
            n += k;
        }
        assert_eq!(got.len(), n * 2);
        let diff = got.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(diff < 1e-3, "Abweichung {diff}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn subsongs_reverb_names_and_cancel() {
        let d = dir("teile");
        let j = job(&d, "a.mod", &[0, 1, 1]);
        let mut o = opts(Format::Wav16, Profile::Original);
        o.subsongs = true;
        let files = export_one(&j, &o, &mut |_| true).unwrap();
        assert_eq!(files.len(), 2);
        let len = |p: &Path| hound::WavReader::open(p).unwrap().duration();
        assert!(len(&files[1]) > len(&files[0]) * 3 / 2);
        // Nichts überschreiben
        assert!(export_one(&j, &o, &mut |_| true).unwrap()[0].to_string_lossy().ends_with(" (2).wav"));
        // Mit Hall klingt das Ende aus
        o.subsongs = false;
        let dry = len(&export_one(&j, &o, &mut |_| true).unwrap()[0]);
        o.sound.reverb = 60;
        let wet = len(&export_one(&j, &o, &mut |_| true).unwrap()[0]);
        assert!(wet > dry + 4410, "{wet} und {dry}");
        // Abbruch hinterlässt keine halbe Datei
        let before = std::fs::read_dir(d.join("aus")).unwrap().count();
        assert_eq!(export_one(&j, &o, &mut |p| p < 0.3).unwrap_err(), CANCELLED);
        assert_eq!(std::fs::read_dir(d.join("aus")).unwrap().count(), before);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn batch_reports_every_title() {
        let d = dir("stapel");
        let mut jobs: Vec<Job> = (0..4).map(|i| job(&d, &format!("{i}.mod"), &[0])).collect();
        std::fs::write(d.join("kaputt.mod"), b"nichts").unwrap();
        jobs.push(Job { path: d.join("kaputt.mod"), out_dir: d.join("aus"), stem: "kaputt".into(), lufs: None });
        let seen = Mutex::new((Vec::new(), false));
        run_batch(jobs, opts(Format::Flac16, Profile::Video), Arc::new(AtomicBool::new(false)), |m| match m {
            BatchMsg::Done(i, r) => seen.lock().unwrap().0.push((i, r.is_ok())),
            BatchMsg::Finished => seen.lock().unwrap().1 = true,
            BatchMsg::Progress(p, _) => assert!((0.0..=1.0001).contains(&p)),
        });
        let (mut r, finished) = seen.into_inner().unwrap();
        r.sort();
        assert_eq!(r, [(0, true), (1, true), (2, true), (3, true), (4, false)]);
        assert!(finished);
        assert_eq!(std::fs::read_dir(d.join("aus")).unwrap().count(), 4);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn folders_follow_the_tree() {
        let p = |s: &str| PathBuf::from(s);
        let roots = [p(r"C:\M\Mods"), p(r"C:\M\Pack.zip")];
        let all = [p(r"C:\M\Mods\a.mod"), p(r"C:\M\Mods\X\b.mod"), p(r"C:\M\Pack.zip\c.mod"), p(r"D:\d.mod")];
        assert_eq!(sub_dirs(&all, &roots), [p("Mods"), p(r"Mods\X"), p("Pack"), p("")]);
        // Nur ein Ordner: seine Titel liegen direkt im Zielordner
        assert_eq!(sub_dirs(&all[..2], &roots), [p(""), p("X")]);
        assert_eq!(sub_dirs(&all[1..2], &roots), [p("")]);
        let es = ExportSettings { folders: false, ..Default::default() };
        let same = [p(r"C:\M\Mods\a.mod"), p(r"C:\M\Mods\X\A.xm")];
        let j = jobs(&same, &roots, &es, Path::new(r"E:\Ziel"), |_| None);
        assert_eq!((j[0].stem.as_str(), j[1].stem.as_str()), ("a", "A (2)"));
        assert_eq!(j[1].out_dir, p(r"E:\Ziel"));
        assert_eq!(safe_name("a:b?."), "a_b_");
    }
}
