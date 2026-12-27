//! Medientasten und Kopfhörertasten auch im Hintergrund, über die Mediensteuerung von Windows
//! (SystemMediaTransportControls). Windows leitet Tasten der Tastatur, von Fernbedienungen und
//! von Bluetooth-Kopfhörern an das Programm weiter, das zuletzt gespielt hat, und zeigt Titel
//! und Künstler im Schnelleinstellungsfeld. Auf anderen Systemen tut dieses Modul nichts.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    /// An eine Stelle springen (Sekunden)
    Seek(f64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Status {
    /// Abgemeldet: Windows schickt keine Tasten
    #[default]
    Off,
    Stopped,
    Playing,
    Paused,
}

#[cfg(windows)]
pub use win::Media;
#[cfg(not(windows))]
pub use other::Media;

#[cfg(windows)]
mod win {
    use super::{Command, Status};
    use std::ffi::c_void;
    use std::sync::mpsc::{channel, Receiver, Sender};
    use windows::core::{factory, Result, HSTRING};
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs, SystemMediaTransportControls,
        SystemMediaTransportControlsButton as Button, SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

    pub struct Media {
        smtc: SystemMediaTransportControls,
        tokens: (i64, i64),
        rx: Receiver<Command>,
    }

    fn span(seconds: f64) -> TimeSpan {
        TimeSpan { Duration: (seconds.max(0.0) * 1e7) as i64 }
    }

    impl Media {
        /// `None`, wenn Windows die Mediensteuerung nicht anbietet (zum Beispiel Windows N)
        pub fn new(hwnd: *mut c_void) -> Option<Media> {
            Self::create(hwnd).ok()
        }

        fn create(hwnd: *mut c_void) -> Result<Media> {
            let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
            let smtc: SystemMediaTransportControls = unsafe { interop.GetForWindow(HWND(hwnd)) }?;
            let (tx, rx) = channel();
            let seek: Sender<Command> = tx.clone();
            // Beide Rückrufe kommen aus einem anderen Thread
            let pressed = smtc.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(
                move |_, args| {
                    let command = match args.ok()?.Button()? {
                        Button::Play => Command::Play,
                        Button::Pause => Command::Pause,
                        Button::Stop => Command::Stop,
                        Button::Next => Command::Next,
                        Button::Previous => Command::Previous,
                        _ => return Ok(()),
                    };
                    let _ = tx.send(command);
                    Ok(())
                },
            ))?;
            let moved = smtc.PlaybackPositionChangeRequested(
                &TypedEventHandler::<SystemMediaTransportControls, PlaybackPositionChangeRequestedEventArgs>::new(move |_, args| {
                    let to = args.ok()?.RequestedPlaybackPosition()?;
                    let _ = seek.send(Command::Seek(to.Duration as f64 / 1e7));
                    Ok(())
                }),
            )?;
            smtc.SetIsPlayEnabled(true)?;
            smtc.SetIsPauseEnabled(true)?;
            smtc.SetIsStopEnabled(true)?;
            smtc.SetIsNextEnabled(true)?;
            smtc.SetIsPreviousEnabled(true)?;
            smtc.SetIsEnabled(false)?;
            Ok(Media { smtc, tokens: (pressed, moved), rx })
        }

        /// Seit dem letzten Aufruf gedrückte Tasten
        pub fn commands(&self) -> Vec<Command> {
            self.rx.try_iter().collect()
        }

        pub fn set_status(&self, status: Status) {
            let _ = self.smtc.SetIsEnabled(status != Status::Off);
            let _ = self.smtc.SetPlaybackStatus(match status {
                Status::Off => MediaPlaybackStatus::Closed,
                Status::Stopped => MediaPlaybackStatus::Stopped,
                Status::Playing => MediaPlaybackStatus::Playing,
                Status::Paused => MediaPlaybackStatus::Paused,
            });
        }

        pub fn set_title(&self, title: &str, artist: &str) {
            let set = || -> Result<()> {
                let d = self.smtc.DisplayUpdater()?;
                d.SetType(MediaPlaybackType::Music)?;
                let m = d.MusicProperties()?;
                m.SetTitle(&HSTRING::from(title))?;
                m.SetArtist(&HSTRING::from(artist))?;
                d.Update()
            };
            let _ = set();
        }

        pub fn set_position(&self, position: f64, duration: f64) {
            let set = || -> Result<()> {
                let p = SystemMediaTransportControlsTimelineProperties::new()?;
                p.SetStartTime(span(0.0))?;
                p.SetMinSeekTime(span(0.0))?;
                p.SetEndTime(span(duration))?;
                p.SetMaxSeekTime(span(duration))?;
                p.SetPosition(span(position.min(duration)))?;
                self.smtc.UpdateTimelineProperties(&p)
            };
            let _ = set();
        }
    }

    impl Drop for Media {
        fn drop(&mut self) {
            let _ = self.smtc.RemoveButtonPressed(self.tokens.0);
            let _ = self.smtc.RemovePlaybackPositionChangeRequested(self.tokens.1);
            let _ = self.smtc.SetIsEnabled(false);
        }
    }
}

#[cfg(not(windows))]
mod other {
    use super::{Command, Status};

    pub struct Media;

    impl Media {
        pub fn new(_hwnd: *mut std::ffi::c_void) -> Option<Media> {
            None
        }
        pub fn commands(&self) -> Vec<Command> {
            Vec::new()
        }
        pub fn set_status(&self, _status: Status) {}
        pub fn set_title(&self, _title: &str, _artist: &str) {}
        pub fn set_position(&self, _position: f64, _duration: f64) {}
    }
}

/// Mit verstecktem Fenster ohne Fokus. Von Hand zu starten; ein zweites Programm drückt dabei
/// die Tasten über die Sitzungsverwaltung von Windows, die Datei nennt die angekommenen Befehle:
/// `cargo test live_session -- --ignored` mit `MEDIA_TEST_LOG=<Datei>`
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    #[link(name = "user32")]
    extern "system" {
        fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: *mut c_void, menu: *mut c_void, inst: *mut c_void, param: *mut c_void) -> *mut c_void;
        fn PeekMessageW(msg: *mut [u64; 6], hwnd: *mut c_void, min: u32, max: u32, remove: u32) -> i32;
        fn DispatchMessageW(msg: *const [u64; 6]) -> isize;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn OleInitialize(reserved: *mut c_void) -> i32;
    }

    #[test]
    #[ignore]
    fn live_session() {
        let log = std::env::var("MEDIA_TEST_LOG").unwrap();
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let none = std::ptr::null_mut();
        let hwnd = unsafe {
            OleInitialize(none);
            CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 10, 10, none, none, none, none)
        };
        let m = Media::new(hwnd).expect("Mediensteuerung");
        m.set_status(Status::Playing);
        m.set_title("Testtitel", "Testkünstler");
        m.set_position(3.0, 60.0);
        let (start, mut seen) = (Instant::now(), String::new());
        while start.elapsed() < Duration::from_secs(14) {
            let mut msg = [0u64; 6];
            while unsafe { PeekMessageW(&mut msg, none, 0, 0, 1) } != 0 {
                unsafe { DispatchMessageW(&msg) };
            }
            for c in m.commands() {
                match c {
                    Command::Pause => m.set_status(Status::Paused),
                    Command::Play => m.set_status(Status::Playing),
                    _ => {}
                }
                seen += &format!("{c:?}\n");
                std::fs::write(&log, &seen).unwrap();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Ist das eigene Fenster aktiv, kann dieselbe Taste zweimal ankommen: als Tastendruck (`own`)
/// und über die Mediensteuerung von Windows. Dann zählt nur die erste Meldung.
#[derive(Default)]
pub struct Echo(Option<(i32, bool, std::time::Instant)>);

impl Echo {
    /// Soll die Taste `id` ausgeführt werden?
    pub fn accept(&mut self, id: i32, own: bool, now: std::time::Instant) -> bool {
        let twice = self.0.is_some_and(|(last, o, t)| last == id && o != own && now.duration_since(t).as_millis() < 500);
        self.0 = if twice { None } else { Some((id, own, now)) };
        !twice
    }
}

#[cfg(test)]
mod echo_tests {
    use super::Echo;
    use std::time::{Duration, Instant};

    #[test]
    fn a_key_reported_twice_counts_once() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        // Beide Reihenfolgen: nur die erste Meldung zählt, der nächste Druck wieder
        for first in [true, false] {
            let mut e = Echo::default();
            assert!(e.accept(1, first, at(0)));
            assert!(!e.accept(1, !first, at(80)));
            assert!(e.accept(1, first, at(200)));
            assert!(!e.accept(1, !first, at(260)));
        }
        // Schnelles mehrfaches Drücken aus derselben Quelle zählt jedes Mal
        let mut e = Echo::default();
        assert!((0..4).all(|k| e.accept(1, false, at(k * 100))));
        // Andere Taste oder zu lange her: kein Echo
        let mut e = Echo::default();
        assert!(e.accept(1, true, at(0)) && e.accept(2, false, at(50)));
        assert!(e.accept(2, true, at(600)));
    }
}
