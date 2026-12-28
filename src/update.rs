//! Hinweis auf neue Versionen: fragt GitHub nach der neuesten Veröffentlichung. Nur auf Wunsch,
//! also über das Menü Hilfe oder beim Start, wenn das dort eingeschaltet ist. Heruntergeladen
//! wird nichts; das Programm bietet nur an, die Download-Seite im Browser zu öffnen.
//! MIDI Studio und MOD Player haben dieselbe Datei, nur `REPO` und `AGENT` sind verschieden.

use crate::i18n::t;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

const REPO: &str = "the-soundlab/mod-player";
/// GitHub verlangt einen Programmnamen; mehr wird nicht gesendet
const AGENT: &str = "ModPlayer";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const HOST: &str = "api.github.com";
/// Beim Start erst nachsehen, wenn der Bildschirmleser das Fenster vorgelesen hat
const START_DELAY: Duration = Duration::from_secs(4);

/// Neuere Version, `None`: diese ist aktuell
pub type Answer = Result<Option<String>, &'static str>;

/// Laufende Abfrage im Hintergrund
pub struct Check {
    /// Vom Nutzer verlangt: Das Ergebnis kommt immer als Fenster
    pub manual: bool,
    rx: Receiver<Answer>,
    answer: Option<Answer>,
}

impl Check {
    pub fn start(manual: bool) -> Check {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            if !manual {
                std::thread::sleep(START_DELAY);
            }
            let _ = tx.send(ask(HOST, VERSION));
        });
        Check { manual, rx, answer: None }
    }

    /// Ist die Antwort da?
    pub fn ready(&mut self) -> bool {
        if self.answer.is_none() {
            self.answer = self.rx.try_recv().ok();
        }
        self.answer.is_some()
    }

    pub fn into_answer(self) -> Option<Answer> {
        self.answer
    }
}

/// Seite mit den Downloads; feste Adresse, nichts daraus stammt aus der Antwort
pub fn page() -> String {
    format!("https://github.com/{REPO}/releases/latest")
}

fn ask(host: &str, own: &str) -> Answer {
    let (status, body) = http::get(host, &format!("/repos/{REPO}/releases/latest"), AGENT)
        .ok_or_else(|| t("GitHub ist nicht erreichbar. Besteht eine Internetverbindung?"))?;
    match status {
        200 => {
            let latest = version_in(&body).ok_or_else(|| t("Die Antwort von GitHub war nicht lesbar."))?;
            Ok(newer(&latest, &numbers(own).unwrap_or_default()).then(|| text(&latest)))
        }
        403 | 429 => Err(t("GitHub nimmt gerade keine weiteren Anfragen an. Bitte später erneut versuchen.")),
        404 => Err(t("Auf GitHub ist keine Veröffentlichung zu finden.")),
        _ => Err(t("GitHub hat mit einem Fehler geantwortet. Bitte später erneut versuchen.")),
    }
}

/// Versionsnummer aus der Antwort von GitHub
fn version_in(body: &[u8]) -> Option<Vec<u32>> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    numbers(v.get("tag_name")?.as_str()?)
}

/// „v1.10.2“ → [1, 10, 2]
fn numbers(tag: &str) -> Option<Vec<u32>> {
    tag.trim().trim_start_matches(['v', 'V']).split('.').map(|n| n.parse().ok()).collect()
}

fn text(v: &[u32]) -> String {
    v.iter().map(u32::to_string).collect::<Vec<_>>().join(".")
}

/// 1.2 und 1.2.0 sind dieselbe Version
fn newer(a: &[u32], b: &[u32]) -> bool {
    let at = |v: &[u32], i: usize| v.get(i).copied().unwrap_or(0);
    (0..a.len().max(b.len())).map(|i| at(a, i).cmp(&at(b, i))).find(|o| o.is_ne()) == Some(std::cmp::Ordering::Greater)
}

/// HTTPS über WinHTTP: Zertifikate, Proxy und TLS regelt Windows
#[cfg(windows)]
mod http {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    #[link(name = "winhttp")]
    extern "system" {
        fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> *mut c_void;
        fn WinHttpSetTimeouts(h: *mut c_void, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
        fn WinHttpConnect(h: *mut c_void, server: *const u16, port: u16, reserved: u32) -> *mut c_void;
        fn WinHttpOpenRequest(
            h: *mut c_void,
            verb: *const u16,
            path: *const u16,
            version: *const u16,
            referrer: *const u16,
            accept: *const *const u16,
            flags: u32,
        ) -> *mut c_void;
        fn WinHttpSendRequest(h: *mut c_void, headers: *const u16, len: u32, data: *const c_void, data_len: u32, total: u32, ctx: usize) -> i32;
        fn WinHttpReceiveResponse(h: *mut c_void, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(h: *mut c_void, info: u32, name: *const u16, buf: *mut c_void, len: *mut u32, index: *mut u32) -> i32;
        fn WinHttpReadData(h: *mut c_void, buf: *mut c_void, len: u32, read: *mut u32) -> i32;
        fn WinHttpCloseHandle(h: *mut c_void) -> i32;
    }

    const AUTOMATIC_PROXY: u32 = 4;
    const HTTPS_PORT: u16 = 443;
    const FLAG_SECURE: u32 = 0x0080_0000;
    const STATUS_AS_NUMBER: u32 = 19 | 0x2000_0000;
    /// Mehr liest das Programm nicht ein
    const MAX_BODY: usize = 1 << 20;

    struct Handle(*mut c_void);

    impl Handle {
        fn new(h: *mut c_void) -> Option<Handle> {
            (!h.is_null()).then_some(Handle(h))
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// Status und Inhalt; `None`: keine Verbindung
    pub fn get(host: &str, path: &str, agent: &str) -> Option<(u32, Vec<u8>)> {
        let (agent, host, verb, path) = (wide(agent), wide(host), wide("GET"), wide(path));
        // Alle Zeiger bleiben bis zum Ende der Funktion gültig; die Handles schließen sich in
        // umgekehrter Reihenfolge
        unsafe {
            let session = Handle::new(WinHttpOpen(agent.as_ptr(), AUTOMATIC_PROXY, null(), null(), 0))?;
            WinHttpSetTimeouts(session.0, 8000, 8000, 8000, 8000);
            let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), HTTPS_PORT, 0))?;
            let request =
                Handle::new(WinHttpOpenRequest(connection.0, verb.as_ptr(), path.as_ptr(), null(), null(), null(), FLAG_SECURE))?;
            if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(request.0, null_mut()) == 0 {
                return None;
            }
            let (mut status, mut len) = (0u32, 4u32);
            if WinHttpQueryHeaders(request.0, STATUS_AS_NUMBER, null(), (&mut status as *mut u32).cast(), &mut len, null_mut()) == 0 {
                return None;
            }
            let (mut body, mut part) = (Vec::new(), [0u8; 8192]);
            while body.len() < MAX_BODY {
                let mut n = 0u32;
                if WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut n) == 0 {
                    return None;
                }
                if n == 0 {
                    break;
                }
                body.extend_from_slice(&part[..n as usize]);
            }
            Some((status, body))
        }
    }
}

#[cfg(not(windows))]
mod http {
    pub fn get(_host: &str, _path: &str, _agent: &str) -> Option<(u32, Vec<u8>)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        let n = |a: &str, b: &str| newer(&numbers(a).unwrap(), &numbers(b).unwrap());
        assert!(n("v1.10.0", "1.9.9") && n("2.0", "1.9.9") && n("v1.1.2", "1.1.1"));
        assert!(!n("v1.1.1", "1.1.1") && !n("1.2", "1.2.0") && !n("1.1.0", "1.1.1"));
    }

    #[test]
    fn only_plain_version_numbers_are_accepted() {
        assert_eq!(version_in(br#"{"tag_name":"v2.7.0","name":"x"}"#), Some(vec![2, 7, 0]));
        for bad in [&b"<html>"[..], b"{}", br#"{"tag_name":7}"#, br#"{"tag_name":"beta"}"#, br#"{"tag_name":""}"#] {
            assert_eq!(version_in(bad), None);
        }
        assert!(numbers(VERSION).is_some(), "eigene Versionsnummer");
    }

    #[test]
    fn no_connection_is_an_error() {
        // Auf dem eigenen Rechner antwortet an Port 443 kein gültiger GitHub-Server
        assert!(ask("127.0.0.1", VERSION).is_err());
    }

    /// Fragt wirklich GitHub: `cargo test -- --ignored asks_github`
    #[test]
    #[ignore]
    fn asks_github() {
        assert!(matches!(ask(HOST, "0.0.1"), Ok(Some(_))));
        assert_eq!(ask(HOST, "999.0.0"), Ok(None));
    }
}
