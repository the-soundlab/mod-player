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

pub fn spawn(shared: Shared, info: Arc<Mutex<AudioInfo>>) {
    std::thread::Builder::new()
        .name("audio-output".into())
        .spawn(move || {
            let failed = Arc::new(AtomicBool::new(false));
            let mut current: Option<(cpal::Stream, String)> = None;
            loop {
                let host = cpal::default_host();
                let default_name = host.default_output_device().and_then(|d| d.name().ok());
                let need_reopen = match (&current, &default_name) {
                    (None, _) => true,
                    (Some((_, name)), Some(def)) => name != def,
                    (Some(_), None) => false,
                } || failed.swap(false, Ordering::SeqCst);

                if need_reopen {
                    drop(current.take());
                    let mut i = info.lock().unwrap_or_else(|e| e.into_inner());
                    match open(&host, shared.clone(), failed.clone()) {
                        Ok((stream, new_info)) => {
                            current = Some((stream, new_info.device.clone()));
                            *i = new_info;
                        }
                        Err(e) => {
                            i.error = Some(e);
                        }
                    }
                    drop(i);
                }
                std::thread::sleep(Duration::from_millis(1000));
            }
        })
        .expect("Audio-Thread konnte nicht gestartet werden");
}

fn open(host: &cpal::Host, shared: Shared, failed: Arc<AtomicBool>) -> Result<(cpal::Stream, AudioInfo), String> {
    let device = host.default_output_device().ok_or(t("Kein Audioausgabegerät gefunden"))?;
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
