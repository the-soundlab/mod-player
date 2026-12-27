//! Audioausgabe über WASAPI (cpal). Läuft in einem eigenen Thread, damit die
//! COM-Initialisierung von cpal nicht mit Drag & Drop im UI-Thread kollidiert.

use crate::dsp::{Dsp, DspParams};
use crate::i18n::t;
use crate::openmpt::Module;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

#[derive(Default)]
pub struct Engine {
    pub module: Option<Module>,
    pub paused: bool,
    /// Lineare Verstärkung (0..1)
    pub gain: f32,
    /// Wird gesetzt, wenn das Modul zu Ende gespielt ist
    pub ended: bool,
    /// Klangkette (Equalizer, Hall, Lautheitsausgleich …)
    pub dsp: DspParams,
}

pub type Shared = Arc<Mutex<Engine>>;

pub fn lock(shared: &Shared) -> MutexGuard<'_, Engine> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default, Clone)]
pub struct AudioInfo {
    pub device: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub format: String,
    pub error: Option<String>,
}

/// Gewünschtes Ausgabegerät (leer = Windows-Standard)
#[derive(Default)]
pub struct AudioCtl {
    wanted: Mutex<String>,
    reopen: AtomicBool,
}

impl AudioCtl {
    pub fn new(device: &str) -> Arc<AudioCtl> {
        Arc::new(AudioCtl { wanted: Mutex::new(device.to_string()), ..Default::default() })
    }

    pub fn set_device(&self, device: &str) {
        *self.wanted.lock().unwrap_or_else(|e| e.into_inner()) = device.to_string();
        self.reopen.store(true, Ordering::SeqCst);
    }
}

/// Namen aller Ausgabegeräte. In einem eigenen Thread, siehe oben.
pub fn output_devices() -> Vec<String> {
    let list = || cpal::default_host().output_devices().map(|d| d.filter_map(|d| d.name().ok()).collect()).unwrap_or_default();
    std::thread::spawn(list).join().unwrap_or_default()
}

/// So oft (in Sekunden) wird nachgesehen, ob ein fehlendes Wunschgerät wieder da ist
const RETRY: u32 = 5;

pub fn spawn(shared: Shared, info: Arc<Mutex<AudioInfo>>, ctl: Arc<AudioCtl>) {
    std::thread::Builder::new()
        .name("audio-output".into())
        .spawn(move || {
            let failed = Arc::new(AtomicBool::new(false));
            // Strom, Gerätename und ob es das Standardgerät ist
            let mut current: Option<(cpal::Stream, String, bool)> = None;
            let mut waited = 0;
            loop {
                let host = cpal::default_host();
                let wanted = ctl.wanted.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let default_name = host.default_output_device().and_then(|d| d.name().ok());
                let mut need_reopen = match (&current, &default_name) {
                    (None, _) => true,
                    // Windows-Standard gewechselt?
                    (Some((_, name, true)), Some(def)) => name != def,
                    _ => false,
                } | failed.swap(false, Ordering::SeqCst)
                    | ctl.reopen.swap(false, Ordering::SeqCst);
                // Spielt ersatzweise über das Standardgerät: ist das gewünschte wieder da?
                waited += 1;
                if !need_reopen && waited >= RETRY && !wanted.is_empty() && matches!(&current, Some((_, name, true)) if *name != wanted) {
                    waited = 0;
                    need_reopen = find(&host, &wanted).is_some();
                }

                if need_reopen {
                    drop(current.take());
                    let mut i = info.lock().unwrap_or_else(|e| e.into_inner());
                    match open(&host, &wanted, shared.clone(), failed.clone()) {
                        Ok((stream, new_info, is_default)) => {
                            current = Some((stream, new_info.device.clone(), is_default));
                            *i = new_info;
                        }
                        Err(e) => {
                            i.error = Some(e);
                        }
                    }
                    drop(i);
                }
                // Eine Änderung der Einstellung wirkt gleich, alles andere im Sekundentakt
                for _ in 0..10 {
                    if ctl.reopen.load(Ordering::SeqCst) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        })
        .expect("Audio-Thread konnte nicht gestartet werden");
}

fn find(host: &cpal::Host, name: &str) -> Option<cpal::Device> {
    host.output_devices().ok()?.find(|d| d.name().is_ok_and(|n| n == name))
}

fn open(host: &cpal::Host, wanted: &str, shared: Shared, failed: Arc<AtomicBool>) -> Result<(cpal::Stream, AudioInfo, bool), String> {
    let chosen = if wanted.is_empty() { None } else { find(host, wanted) };
    let is_default = chosen.is_none();
    let device = chosen.or_else(|| host.default_output_device()).ok_or(t("Kein Audioausgabegerät gefunden"))?;
    let name = device.name().unwrap_or_else(|_| t("Unbekanntes Gerät").into());
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let fmt = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let stream = match fmt {
        cpal::SampleFormat::F32 => build::<f32>(&device, &config, shared, failed),
        cpal::SampleFormat::I16 => build::<i16>(&device, &config, shared, failed),
        cpal::SampleFormat::I32 => build::<i32>(&device, &config, shared, failed),
        cpal::SampleFormat::U16 => build::<u16>(&device, &config, shared, failed),
        other => return Err(tf!("Nicht unterstütztes Sampleformat: {}", format!("{other:?}"))),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((
        stream,
        AudioInfo {
            device: name,
            sample_rate: config.sample_rate.0,
            channels: config.channels,
            format: format!("{fmt:?}").to_uppercase(),
            error: None,
        },
        is_default,
    ))
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    shared: Shared,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let rate = config.sample_rate.0;
    let mut scratch: Vec<f32> = Vec::new();
    let mut dsp = Dsp::new(rate);
    let mut first = true;

    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                let frames = data.len() / channels.max(1);
                if scratch.len() < frames * 2 {
                    scratch.resize(frames * 2, 0.0);
                }
                let buf = &mut scratch[..frames * 2];
                let mut rendered = 0usize;
                let gain;
                {
                    let mut guard = lock(&shared);
                    let eng = &mut *guard;
                    gain = eng.gain;
                    dsp.set_params(eng.dsp);
                    if first {
                        dsp.jump_gain();
                        first = false;
                    }
                    if !eng.paused {
                        if let Some(m) = eng.module.as_mut() {
                            while rendered < frames {
                                let n = m.read_stereo(rate, &mut buf[rendered * 2..]);
                                if n == 0 {
                                    eng.ended = true;
                                    break;
                                }
                                rendered += n;
                            }
                        }
                    }
                }
                for s in &mut buf[rendered * 2..] {
                    *s = 0.0;
                }
                dsp.process(buf);
                for (i, frame) in data.chunks_mut(channels).enumerate() {
                    let l = buf[i * 2] * gain;
                    let r = buf[i * 2 + 1] * gain;
                    match frame.len() {
                        0 => {}
                        1 => frame[0] = T::from_sample((l + r) * 0.5),
                        _ => {
                            frame[0] = T::from_sample(l);
                            frame[1] = T::from_sample(r);
                            for s in &mut frame[2..] {
                                *s = T::from_sample(0.0f32);
                            }
                        }
                    }
                }
            },
            move |_err| {
                failed.store(true, Ordering::SeqCst);
            },
            None,
        )
        .map_err(|e| e.to_string())
}
