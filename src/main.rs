#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod i18n;

mod a11y;
mod archive;
mod audio;
mod dsp;
mod export;
mod ipc;
mod loudness;
mod media;
mod openmpt;
mod patterntext;
mod player;
mod playlist;
mod playtree;
mod scan;
mod settings;
mod ui;
mod update;

use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    if args.first().is_some_and(|a| a.as_os_str() == "--selftest") && args.len() >= 3 {
        selftest(&args[1], &args[2]);
        return;
    }
    // ModPlayer --render <modul> <ausgabe.wav> [video|original|aktuell] [sekunden]
    if args.first().is_some_and(|a| a.as_os_str() == "--render") && args.len() >= 3 {
        let profile = args.get(3).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let seconds = args.get(4).and_then(|s| s.to_string_lossy().parse().ok()).unwrap_or(90.0);
        let report = match render(&args[1], &args[2], &profile, seconds) {
            Ok(r) => r,
            Err(e) => format!("FEHLER: {e}\n"),
        };
        let _ = std::fs::write(args[2].with_extension("txt"), report);
        return;
    }

    // Läuft schon ein Fenster? Dann Dateien dorthin weiterreichen.
    if ipc::try_forward(&args) {
        return;
    }

    ui::run(args);
}

/// Rendert ein Modul samt Klangkette in eine WAV-Datei (32 Bit Gleitkomma, 48 kHz).
fn render(file: &Path, out: &Path, profile: &str, seconds: f64) -> Result<String, String> {
    use settings::{Profile, RepeatMode, Settings};
    const RATE: u32 = 48000;
    let mut s = Settings::load();
    match profile {
        "video" => s.apply_profile(Profile::Video),
        "original" => s.apply_profile(Profile::Original),
        _ => {}
    }
    s.repeat = RepeatMode::Off;
    let data = archive::read(file).map_err(|e| e.to_string())?;
    let mut report = String::new();
    let mut norm = 0.0;
    if s.normalize {
        let mut m = openmpt::Module::load(&data, false)?;
        player::apply_module_settings(&s, &mut m);
        m.set_render_param(openmpt::RENDER_INTERPOLATIONFILTER_LENGTH, 2);
        if let Some(lufs) = loudness::measure_module(&mut m, (s.bass_db, s.mid_db, s.treble_db)) {
            norm = player::norm_gain(lufs);
            report += &format!("Lautheit: {lufs:.1} LUFS, Ausgleich {norm:+.1} dB\n");
        }
    }
    let mut m = openmpt::Module::load(&data, false)?;
    player::apply_module_settings(&s, &mut m);
    let mut dsp = dsp::Dsp::new(RATE);
    dsp.set_params(player::dsp_params_for(&s, norm));
    dsp.jump_gain();
    let total = (seconds * RATE as f64) as usize;
    let mut samples: Vec<f32> = Vec::with_capacity(total * 2);
    let mut buf = vec![0f32; 4800 * 2];
    while samples.len() < total * 2 {
        let n = m.read_stereo(RATE, &mut buf);
        if n == 0 {
            break;
        }
        dsp.process(&mut buf[..n * 2]);
        samples.extend_from_slice(&buf[..n * 2]);
    }
    samples.truncate(total * 2);
    let bytes = (samples.len() * 4) as u32;
    let mut wav = Vec::with_capacity(bytes as usize + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&3u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 8).to_le_bytes());
    wav.extend_from_slice(&8u16.to_le_bytes());
    wav.extend_from_slice(&32u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&bytes.to_le_bytes());
    for v in &samples {
        wav.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(out, wav).map_err(|e| e.to_string())?;
    report += &format!("Frames: {}\n", samples.len() / 2);
    Ok(report)
}

/// Prüft Laden, Rendern und Audiogerät ohne Oberfläche und schreibt einen Bericht.
fn selftest(file: &Path, out: &Path) {
    use cpal::traits::{DeviceTrait, HostTrait};
    let mut log = format!("libopenmpt {}\n", openmpt::library_version());
    log += &format!("Formate: {}\n", openmpt::supported_extensions().len());
    match archive::read(file)
        .map_err(|e| e.to_string())
        .and_then(|d| openmpt::Module::load(&d, false))
    {
        Ok(mut m) => {
            log += &format!(
                "Titel: {}\nTyp: {}\nTracker: {}\nKanäle: {}\nDauer: {:.1} s\n",
                m.metadata("title"),
                m.metadata("type_long"),
                m.metadata("tracker"),
                m.channels(),
                m.duration()
            );
            let mut buf = vec![0f32; 48000 * 2];
            let (mut frames, mut peak, mut sq) = (0usize, 0f32, 0f64);
            for _ in 0..10 {
                let n = m.read_stereo(48000, &mut buf);
                frames += n;
                for s in &buf[..n * 2] {
                    peak = peak.max(s.abs());
                    sq += (*s as f64) * (*s as f64);
                }
            }
            let rms = (sq / (frames.max(1) * 2) as f64).sqrt();
            let vus: Vec<String> = (0..m.channels()).map(|c| format!("{:.3}", m.channel_vu(c))).collect();
            log += &format!("VU: {}\n", vus.join(" "));
            log += &format!("Gerendert: {frames} Frames, Spitze {peak:.3}, RMS {rms:.4}\n");
            log += &format!(
                "Position: {:.2} s, Pattern {}, Zeile {}, Zelle: '{}'\n",
                m.position(),
                m.pattern(),
                m.row(),
                m.format_cell(m.pattern(), m.row(), 0, 0)
            );
        }
        Err(e) => log += &format!("FEHLER beim Laden: {e}\n"),
    }
    let host = cpal::default_host();
    match host.default_output_device() {
        Some(d) => {
            log += &format!("Gerät: {}\n", d.name().unwrap_or_default());
            if let Ok(c) = d.default_output_config() {
                log += &format!(
                    "Konfiguration: {} Hz, {} Kanäle, {:?}\n",
                    c.sample_rate().0,
                    c.channels(),
                    c.sample_format()
                );
            }
        }
        None => log += "Kein Ausgabegerät\n",
    }
    let _ = std::fs::write(out, log);
}
