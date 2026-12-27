//! Lautheitsmessung nach ITU-R BS.1770 / EBU R128 (LUFS) für den Lautstärkeausgleich.
//!
//! Ein Hintergrund-Thread rendert das Modul schnell vorab und misst die integrierte
//! Lautheit. Nach etwa 20 Sekunden Musik gibt es eine erste Schätzung, am Ende den
//! endgültigen Wert, der zwischengespeichert wird.

use crate::dsp::{BiquadState, Coefs, Eq};
use crate::openmpt::{Module, RENDER_INTERPOLATIONFILTER_LENGTH, RENDER_STEREOSEPARATION_PERCENT};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};

/// Ziel wie bei YouTube und Spotify
pub const TARGET_LUFS: f32 = -14.0;
const RATE: u32 = 48000;

pub struct Meter {
    k: [Coefs; 2],
    state: [[BiquadState; 2]; 2],
    sub_len: usize,
    acc: f64,
    count: usize,
    /// Mittlere Energie je 100-ms-Abschnitt
    subs: Vec<f64>,
}

impl Meter {
    pub fn new(fs: f64) -> Meter {
        // K-Filter (Kopfeffekt + Hochpass), Formeln wie in libebur128
        let f0 = 1681.974450955533;
        let g = 3.999843853973347;
        let q = 0.7071752369554196;
        let k = (std::f64::consts::PI * f0 / fs).tan();
        let vh = 10f64.powf(g / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        let shelf = Coefs::raw(
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
            2.0 * (k * k - 1.0) / a0,
            (1.0 - k / q + k * k) / a0,
        );
        let f0 = 38.13547087602444;
        let q = 0.5003270373238773;
        let k = (std::f64::consts::PI * f0 / fs).tan();
        let d = 1.0 + k / q + k * k;
        let highpass = Coefs::raw(1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / d, (1.0 - k / q + k * k) / d);
        Meter {
            k: [shelf, highpass],
            state: Default::default(),
            sub_len: (fs * 0.1).round() as usize,
            acc: 0.0,
            count: 0,
            subs: Vec::new(),
        }
    }

    #[inline]
    pub fn push(&mut self, l: f64, r: f64) {
        let mut e = 0.0;
        for (ch, x) in [l, r].into_iter().enumerate() {
            let shelved = self.state[ch][0].run(&self.k[0], x);
            let y = self.state[ch][1].run(&self.k[1], shelved);
            e += y * y;
        }
        self.acc += e;
        self.count += 1;
        if self.count == self.sub_len {
            self.subs.push(self.acc / self.sub_len as f64);
            self.acc = 0.0;
            self.count = 0;
        }
    }

    pub fn seconds(&self) -> f64 {
        self.subs.len() as f64 * 0.1
    }

    /// Integrierte Lautheit mit absolutem (−70 LUFS) und relativem (−10 LU) Gate
    pub fn integrated(&self) -> Option<f32> {
        if self.subs.len() < 4 {
            return None;
        }
        let blocks: Vec<f64> = self.subs.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect();
        let lufs = |z: f64| -0.691 + 10.0 * z.log10();
        let above: Vec<f64> = blocks.iter().copied().filter(|&z| z > 0.0 && lufs(z) > -70.0).collect();
        if above.is_empty() {
            return None;
        }
        let gate = lufs(above.iter().sum::<f64>() / above.len() as f64) - 10.0;
        let kept: Vec<f64> = above.into_iter().filter(|&z| lufs(z) > gate).collect();
        if kept.is_empty() {
            return None;
        }
        Some(lufs(kept.iter().sum::<f64>() / kept.len() as f64) as f32)
    }
}

/// Equalizer-Einstellung, mit der gemessen wurde (Bässe, Mitten, Höhen in dB)
pub type EqKey = (i32, i32, i32);

/// Alles, was die Lautheit merklich beeinflusst
#[derive(Clone, PartialEq, Debug)]
pub struct MeasureOpts {
    pub eq: EqKey,
    /// Stereobreite für MOD-Dateien und für alle anderen
    pub stereo_mod: i32,
    pub stereo: i32,
    pub amiga: String,
}

/// Eindeutiger Schlüssel: Pfad, Größe, Änderungszeit und Messeinstellungen
pub fn cache_key(path: &Path, o: &MeasureOpts) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some(format!(
        "{}|{}|{}|{},{},{}|{},{}|{}",
        path.display(),
        meta.len(),
        mtime,
        o.eq.0,
        o.eq.1,
        o.eq.2,
        o.stereo_mod,
        o.stereo,
        o.amiga
    ))
}

pub struct Request {
    pub key: String,
    pub path: PathBuf,
    pub opts: MeasureOpts,
}

pub struct Reply {
    pub key: String,
    pub lufs: f32,
    pub done: bool,
}

/// Misst ein Modul vollständig (für den Befehl --render).
pub fn measure_module(m: &mut Module, eq: EqKey) -> Option<f32> {
    let mut meter = Meter::new(RATE as f64);
    let mut eqf = Eq::new(RATE as f64, eq.0 as f32, eq.1 as f32, eq.2 as f32);
    let mut buf = vec![0f32; 4800 * 2];
    loop {
        let n = m.read_stereo(RATE, &mut buf);
        if n == 0 || meter.seconds() > 1800.0 {
            break;
        }
        for f in buf[..n * 2].chunks_exact(2) {
            let (l, r) = eqf.process(f[0] as f64, f[1] as f64);
            meter.push(l, r);
        }
    }
    meter.integrated()
}

pub fn lower_thread_priority() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentThread() -> *mut std::ffi::c_void;
            fn SetThreadPriority(h: *mut std::ffi::c_void, prio: i32) -> i32;
        }
        // THREAD_PRIORITY_BELOW_NORMAL
        unsafe { SetThreadPriority(GetCurrentThread(), -1) };
    }
}

/// Startet den Mess-Thread. Neue Aufträge brechen eine laufende Messung ab.
pub fn spawn() -> (Sender<Request>, Receiver<Reply>) {
    let (req_tx, req_rx) = channel::<Request>();
    let (rep_tx, rep_rx) = channel::<Reply>();
    let _ = std::thread::Builder::new().name("lautheit".into()).spawn(move || {
        lower_thread_priority();
        let mut pending: Option<Request> = None;
        loop {
            let mut req = match pending.take() {
                Some(r) => r,
                None => match req_rx.recv() {
                    Ok(r) => r,
                    Err(_) => break,
                },
            };
            while let Ok(r) = req_rx.try_recv() {
                req = r;
            }
            match analyse(&req, &rep_tx, &req_rx) {
                Ok(next) => pending = next,
                Err(()) => break,
            }
        }
    });
    (req_tx, rep_rx)
}

/// Ok(Some(neuer Auftrag)) bei Abbruch, Err bei geschlossenem Kanal
fn analyse(req: &Request, tx: &Sender<Reply>, rx: &Receiver<Request>) -> Result<Option<Request>, ()> {
    let Some(mut m) = crate::archive::read(&req.path).ok().and_then(|d| Module::load(&d, false).ok()) else {
        return Ok(None);
    };
    // Linear reicht für die Lautheit und ist deutlich schneller
    m.set_render_param(RENDER_INTERPOLATIONFILTER_LENGTH, 2);
    let is_mod = m.is_amiga_mod();
    m.set_render_param(RENDER_STEREOSEPARATION_PERCENT, if is_mod { req.opts.stereo_mod } else { req.opts.stereo });
    if is_mod && req.opts.amiga != "off" {
        m.ctl_bool("render.resampler.emulate_amiga", true);
        m.ctl_text("render.resampler.emulate_amiga_type", &req.opts.amiga);
    } else {
        m.ctl_bool("render.resampler.emulate_amiga", false);
    }
    m.set_repeat_count(0);
    let mut meter = Meter::new(RATE as f64);
    let e = req.opts.eq;
    let mut eq = Eq::new(RATE as f64, e.0 as f32, e.1 as f32, e.2 as f32);
    let mut buf = vec![0f32; 4800 * 2];
    let mut estimated = false;
    loop {
        match rx.try_recv() {
            Ok(newer) => return Ok(Some(newer)),
            Err(TryRecvError::Disconnected) => return Err(()),
            Err(TryRecvError::Empty) => {}
        }
        let n = m.read_stereo(RATE, &mut buf);
        if n == 0 || meter.seconds() > 1800.0 {
            break;
        }
        for f in buf[..n * 2].chunks_exact(2) {
            let (l, r) = eq.process(f[0] as f64, f[1] as f64);
            meter.push(l, r);
        }
        if !estimated && meter.seconds() >= 20.0 {
            estimated = true;
            if let Some(lufs) = meter.integrated() {
                if tx.send(Reply { key: req.key.clone(), lufs, done: false }).is_err() {
                    return Err(());
                }
            }
        }
    }
    if let Some(lufs) = meter.integrated() {
        if tx.send(Reply { key: req.key.clone(), lufs, done: true }).is_err() {
            return Err(());
        }
    }
    Ok(None)
}

fn cache_file() -> PathBuf {
    crate::settings::data_dir().join("lautheit.json")
}

pub fn load_cache() -> HashMap<String, f32> {
    std::fs::read_to_string(cache_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_cache(cache: &HashMap<String, f32>) {
    let _ = std::fs::create_dir_all(crate::settings::data_dir());
    if let Ok(json) = serde_json::to_string(cache) {
        let tmp = cache_file().with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, cache_file());
        }
    }
}
