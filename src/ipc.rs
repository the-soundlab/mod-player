//! Einzelinstanz: Ein zweiter Start (z. B. Doppelklick auf eine Datei) reicht die
//! Dateien über eine lokale Loopback-Verbindung an das laufende Fenster weiter.

use crate::settings::data_dir;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

const ACK: &[u8] = b"MODPLAYER-OK\n";

fn instance_file() -> PathBuf {
    data_dir().join("instance")
}

pub fn rand64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    if let Ok(t) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        h.write_u128(t.as_nanos());
    }
    h.write_u32(std::process::id());
    h.finish()
}

/// Gibt `true` zurück, wenn eine laufende Instanz die Dateien übernommen hat.
pub fn try_forward(paths: &[PathBuf]) -> bool {
    let Ok(s) = std::fs::read_to_string(instance_file()) else { return false };
    let mut parts = s.split_whitespace();
    let (Some(port), Some(token)) = (parts.next().and_then(|p| p.parse::<u16>().ok()), parts.next()) else {
        return false;
    };
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut st) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else { return false };
    // Das laufende Fenster darf sich danach in den Vordergrund holen.
    allow_foreground();
    let _ = st.set_read_timeout(Some(Duration::from_millis(1500)));
    let _ = st.set_write_timeout(Some(Duration::from_millis(1500)));
    let mut msg = format!("{token}\n");
    for p in paths {
        let abs = std::path::absolute(p).unwrap_or_else(|_| p.clone());
        msg.push_str(&abs.to_string_lossy());
        msg.push('\n');
    }
    if st.write_all(msg.as_bytes()).is_err() {
        return false;
    }
    let _ = st.shutdown(Shutdown::Write);
    let mut buf = [0u8; ACK.len()];
    st.read_exact(&mut buf).is_ok() && buf == ACK
}

pub fn serve(tx: Sender<Vec<PathBuf>>) {
    let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else { return };
    let Ok(addr) = listener.local_addr() else { return };
    let token = format!("{:016x}{:016x}", rand64(), rand64());
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(instance_file(), format!("{} {}", addr.port(), token));
    let _ = std::thread::Builder::new().name("single-instance".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut text = String::new();
            if (&mut s).take(1 << 20).read_to_string(&mut text).is_err() {
                continue;
            }
            let mut lines = text.lines();
            if lines.next() != Some(token.as_str()) {
                continue;
            }
            let paths: Vec<PathBuf> = lines.filter(|l| !l.is_empty()).map(PathBuf::from).collect();
            let _ = s.write_all(ACK);
            if tx.send(paths).is_err() {
                break;
            }
        }
    });
}

#[cfg(windows)]
fn allow_foreground() {
    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(process_id: u32) -> i32;
    }
    const ASFW_ANY: u32 = u32::MAX;
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
}

#[cfg(not(windows))]
fn allow_foreground() {}

pub fn cleanup() {
    let _ = std::fs::remove_file(instance_file());
}
