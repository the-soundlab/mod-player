//! Klangbearbeitung nach libopenmpt:
//! Equalizer (Bässe, Mitten, Höhen) → Kopfhörer-Crossfeed → Hall → Verstärkung → Limiter.
//!
//! Alles arbeitet auf verschachteltem Stereo (L, R, L, R …) in der Abtastrate des Geräts.

use std::f64::consts::PI;

pub const BASS_HZ: f64 = 120.0;
pub const MID_HZ: f64 = 2000.0;
pub const TREBLE_HZ: f64 = 5000.0;

/// Höchster Ausgangspegel nach dem Limiter (−0,45 dBFS)
const CEILING: f32 = 0.95;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DspParams {
    pub bass_db: f32,
    pub mid_db: f32,
    pub treble_db: f32,
    pub crossfeed: bool,
    /// Hallanteil 0..1
    pub reverb: f32,
    /// Raumgröße 0..1
    pub room: f32,
    /// Verstärkung vor dem Limiter (Lautheitsausgleich + Vorverstärkung)
    pub gain_db: f32,
}

impl Default for DspParams {
    fn default() -> Self {
        DspParams { bass_db: 0.0, mid_db: 0.0, treble_db: 0.0, crossfeed: false, reverb: 0.0, room: 0.5, gain_db: 0.0 }
    }
}

// ---------- Biquad (Formeln nach R. Bristow-Johnson) ----------

#[derive(Clone, Copy)]
pub struct Coefs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Coefs {
    const IDENTITY: Coefs = Coefs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    fn norm(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Coefs {
        Coefs { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }

    pub fn low_shelf(fs: f64, f0: f64, db: f64) -> Coefs {
        if db.abs() < 0.01 {
            return Self::IDENTITY;
        }
        let a = 10f64.powf(db / 40.0);
        let w = 2.0 * PI * f0 / fs;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / 2.0 * 2f64.sqrt();
        let sa = 2.0 * a.sqrt() * alpha;
        Self::norm(
            a * ((a + 1.0) - (a - 1.0) * cs + sa),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cs),
            a * ((a + 1.0) - (a - 1.0) * cs - sa),
            (a + 1.0) + (a - 1.0) * cs + sa,
            -2.0 * ((a - 1.0) + (a + 1.0) * cs),
            (a + 1.0) + (a - 1.0) * cs - sa,
        )
    }

    pub fn high_shelf(fs: f64, f0: f64, db: f64) -> Coefs {
        if db.abs() < 0.01 {
            return Self::IDENTITY;
        }
        let a = 10f64.powf(db / 40.0);
        let w = 2.0 * PI * f0 / fs;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / 2.0 * 2f64.sqrt();
        let sa = 2.0 * a.sqrt() * alpha;
        Self::norm(
            a * ((a + 1.0) + (a - 1.0) * cs + sa),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cs),
            a * ((a + 1.0) + (a - 1.0) * cs - sa),
            (a + 1.0) - (a - 1.0) * cs + sa,
            2.0 * ((a - 1.0) - (a + 1.0) * cs),
            (a + 1.0) - (a - 1.0) * cs - sa,
        )
    }

    pub fn peak(fs: f64, f0: f64, q: f64, db: f64) -> Coefs {
        if db.abs() < 0.01 {
            return Self::IDENTITY;
        }
        let a = 10f64.powf(db / 40.0);
        let w = 2.0 * PI * f0 / fs;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / (2.0 * q);
        Self::norm(1.0 + alpha * a, -2.0 * cs, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cs, 1.0 - alpha / a)
    }

    /// Direkt angegebene, bereits normierte Koeffizienten
    pub fn raw(b0: f64, b1: f64, b2: f64, a1: f64, a2: f64) -> Coefs {
        Coefs { b0, b1, b2, a1, a2 }
    }
}

/// Zustand eines Biquads (transponierte Direktform II)
#[derive(Clone, Copy, Default)]
pub struct BiquadState {
    z1: f64,
    z2: f64,
}

impl BiquadState {
    #[inline]
    pub fn run(&mut self, c: &Coefs, x: f64) -> f64 {
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        y
    }
}

/// Dreiband-Equalizer für Stereo
pub struct Eq {
    coefs: [Coefs; 3],
    state: [[BiquadState; 3]; 2],
    active: bool,
}

impl Eq {
    pub fn new(fs: f64, bass_db: f32, mid_db: f32, treble_db: f32) -> Eq {
        let mut eq = Eq { coefs: [Coefs::IDENTITY; 3], state: Default::default(), active: false };
        eq.set(fs, bass_db, mid_db, treble_db);
        eq
    }

    pub fn set(&mut self, fs: f64, bass_db: f32, mid_db: f32, treble_db: f32) {
        self.coefs = [
            Coefs::low_shelf(fs, BASS_HZ, bass_db as f64),
            Coefs::peak(fs, MID_HZ, 0.7, mid_db as f64),
            Coefs::high_shelf(fs, TREBLE_HZ, treble_db as f64),
        ];
        let was = self.active;
        self.active = bass_db.abs() >= 0.01 || mid_db.abs() >= 0.01 || treble_db.abs() >= 0.01;
        if self.active && !was {
            self.state = Default::default();
        }
    }

    #[inline]
    pub fn process(&mut self, l: f64, r: f64) -> (f64, f64) {
        if !self.active {
            return (l, r);
        }
        let mut out = [l, r];
        for (ch, x) in out.iter_mut().enumerate() {
            for (band, c) in self.coefs.iter().enumerate() {
                *x = self.state[ch][band].run(c, *x);
            }
        }
        (out[0], out[1])
    }
}

// ---------- Kopfhörer-Crossfeed (nach Bauer / libbs2b, 700 Hz, 4,5 dB) ----------

struct Crossfeed {
    a0_lo: f64,
    b1_lo: f64,
    a0_hi: f64,
    a1_hi: f64,
    b1_hi: f64,
    gain: f64,
    lo: [f64; 2],
    hi: [f64; 2],
    asis: [f64; 2],
}

impl Crossfeed {
    fn new(fs: f64) -> Crossfeed {
        let fc_lo = 700.0;
        let level = 4.5;
        let gb_lo = level * -5.0 / 6.0 - 3.0;
        let gb_hi = level / 6.0 - 3.0;
        let g_lo = 10f64.powf(gb_lo / 20.0);
        let g_hi = 1.0 - 10f64.powf(gb_hi / 20.0);
        let fc_hi = fc_lo * 2f64.powf((gb_lo - 20.0 * g_hi.log10()) / 12.0);
        let x_lo = (-2.0 * PI * fc_lo / fs).exp();
        let x_hi = (-2.0 * PI * fc_hi / fs).exp();
        Crossfeed {
            a0_lo: g_lo * (1.0 - x_lo),
            b1_lo: x_lo,
            a0_hi: 1.0 - g_hi * (1.0 - x_hi),
            a1_hi: -x_hi,
            b1_hi: x_hi,
            gain: 1.0 / (1.0 - g_hi + g_lo),
            lo: [0.0; 2],
            hi: [0.0; 2],
            asis: [0.0; 2],
        }
    }

    #[inline]
    fn process(&mut self, l: f64, r: f64) -> (f64, f64) {
        let x = [l, r];
        for c in 0..2 {
            self.lo[c] = self.a0_lo * x[c] + self.b1_lo * self.lo[c];
            self.hi[c] = self.a0_hi * x[c] + self.a1_hi * self.asis[c] + self.b1_hi * self.hi[c];
            self.asis[c] = x[c];
        }
        ((self.hi[0] + self.lo[1]) * self.gain, (self.hi[1] + self.lo[0]) * self.gain)
    }
}

// ---------- Hall (Freeverb nach Jezar at Dreampoint, gemeinfrei) ----------

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    store: f32,
}

impl Comb {
    #[inline]
    fn process(&mut self, x: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.idx];
        self.store = out * (1.0 - damp) + self.store * damp;
        if self.store.abs() < 1e-20 {
            self.store = 0.0;
        }
        self.buf[self.idx] = x + self.store * feedback;
        self.idx += 1;
        if self.idx == self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let b = self.buf[self.idx];
        let mut nb = x + b * 0.5;
        if nb.abs() < 1e-20 {
            nb = 0.0;
        }
        self.buf[self.idx] = nb;
        self.idx += 1;
        if self.idx == self.buf.len() {
            self.idx = 0;
        }
        b - x
    }
}

struct Reverb {
    combs: [Vec<Comb>; 2],
    allpasses: [Vec<Allpass>; 2],
}

impl Reverb {
    fn new(fs: f64) -> Reverb {
        const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
        const SPREAD: usize = 23;
        let scale = fs / 44100.0;
        let len = |n: usize, ch: usize| (((n + ch * SPREAD) as f64 * scale).round() as usize).max(1);
        let combs = [0, 1].map(|ch| {
            COMBS.iter().map(|&n| Comb { buf: vec![0.0; len(n, ch)], idx: 0, store: 0.0 }).collect()
        });
        let allpasses = [0, 1].map(|ch| ALLPASSES.iter().map(|&n| Allpass { buf: vec![0.0; len(n, ch)], idx: 0 }).collect());
        Reverb { combs, allpasses }
    }

    fn clear(&mut self) {
        for ch in 0..2 {
            for c in &mut self.combs[ch] {
                c.buf.fill(0.0);
                c.store = 0.0;
            }
            for a in &mut self.allpasses[ch] {
                a.buf.fill(0.0);
            }
        }
    }

    /// Liefert nur den Hallanteil.
    #[inline]
    fn process(&mut self, l: f32, r: f32, room: f32) -> (f32, f32) {
        let input = (l + r) * 0.015;
        let feedback = 0.7 + 0.28 * room.clamp(0.0, 1.0);
        let damp = 0.2;
        let mut out = [0.0f32; 2];
        for ch in 0..2 {
            let mut acc = 0.0;
            for c in &mut self.combs[ch] {
                acc += c.process(input, feedback, damp);
            }
            for a in &mut self.allpasses[ch] {
                acc = a.process(acc);
            }
            out[ch] = acc;
        }
        (out[0], out[1])
    }
}

// ---------- Limiter mit kurzer Vorausschau ----------

struct Limiter {
    delay: Vec<[f32; 2]>,
    pos: usize,
    /// Monotone Warteschlange (Index, Zielverstärkung) für das gleitende Minimum
    window: std::collections::VecDeque<(u64, f32)>,
    n: u64,
    env: f32,
    attack: f32,
    release: f32,
}

impl Limiter {
    fn new(fs: f64) -> Limiter {
        let look = ((fs * 0.0015).round() as usize).max(1);
        Limiter {
            delay: vec![[0.0; 2]; look],
            pos: 0,
            window: std::collections::VecDeque::with_capacity(look + 2),
            n: 0,
            env: 1.0,
            attack: 1.0 - (-4.6 / look as f64).exp() as f32,
            release: 1.0 - (-1.0 / (fs * 0.2)).exp() as f32,
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let peak = l.abs().max(r.abs());
        let target = if peak > CEILING { CEILING / peak } else { 1.0 };
        let look = self.delay.len() as u64;
        while self.window.back().is_some_and(|&(_, g)| g >= target) {
            self.window.pop_back();
        }
        self.window.push_back((self.n, target));
        while self.window.front().is_some_and(|&(i, _)| i + look < self.n) {
            self.window.pop_front();
        }
        self.n += 1;
        let want = self.window.front().map(|&(_, g)| g).unwrap_or(1.0);
        let coef = if want < self.env { self.attack } else { self.release };
        self.env += (want - self.env) * coef;

        let [dl, dr] = std::mem::replace(&mut self.delay[self.pos], [l, r]);
        self.pos = (self.pos + 1) % self.delay.len();
        let g = self.env;
        ((dl * g).clamp(-CEILING, CEILING), (dr * g).clamp(-CEILING, CEILING))
    }
}

// ---------- Gesamte Kette ----------

pub struct Dsp {
    fs: f64,
    params: DspParams,
    eq: Eq,
    crossfeed: Crossfeed,
    reverb: Reverb,
    reverb_on: bool,
    gain: f32,
    gain_target: f32,
    gain_coef: f32,
    limiter: Limiter,
}

impl Dsp {
    pub fn new(sample_rate: u32) -> Dsp {
        let fs = sample_rate.max(8000) as f64;
        let p = DspParams::default();
        Dsp {
            fs,
            params: p,
            eq: Eq::new(fs, 0.0, 0.0, 0.0),
            crossfeed: Crossfeed::new(fs),
            reverb: Reverb::new(fs),
            reverb_on: false,
            gain: 1.0,
            gain_target: 1.0,
            // Verstärkungsänderungen über etwa eine Sekunde einblenden
            gain_coef: 1.0 - (-1.0 / (fs * 0.35)).exp() as f32,
            limiter: Limiter::new(fs),
        }
    }

    pub fn set_params(&mut self, p: DspParams) {
        if p == self.params {
            return;
        }
        if (p.bass_db, p.mid_db, p.treble_db) != (self.params.bass_db, self.params.mid_db, self.params.treble_db) {
            self.eq.set(self.fs, p.bass_db, p.mid_db, p.treble_db);
        }
        if p.crossfeed && !self.params.crossfeed {
            self.crossfeed = Crossfeed::new(self.fs);
        }
        let on = p.reverb > 0.001;
        if on && !self.reverb_on {
            self.reverb.clear();
        }
        self.reverb_on = on;
        self.gain_target = 10f32.powf(p.gain_db / 20.0);
        self.params = p;
    }

    /// Verzögerung des Limiters in Frames
    pub fn latency(&self) -> usize {
        self.limiter.delay.len()
    }

    /// Verstärkung sofort setzen (z. B. beim Rendern in eine Datei)
    pub fn jump_gain(&mut self) {
        self.gain = self.gain_target;
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        let wet = self.params.reverb.clamp(0.0, 1.0) * 0.9;
        let room = self.params.room;
        for frame in buf.chunks_exact_mut(2) {
            let (mut l, mut r) = self.eq.process(frame[0] as f64, frame[1] as f64);
            if self.params.crossfeed {
                (l, r) = self.crossfeed.process(l, r);
            }
            let (mut l, mut r) = (l as f32, r as f32);
            if self.reverb_on {
                let (wl, wr) = self.reverb.process(l, r, room);
                l += wl * wet;
                r += wr * wet;
            }
            self.gain += (self.gain_target - self.gain) * self.gain_coef;
            let (ol, or) = self.limiter.process(l * self.gain, r * self.gain);
            frame[0] = ol;
            frame[1] = or;
        }
    }
}
