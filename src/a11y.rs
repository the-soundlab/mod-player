//! Ansagen für Bildschirmleser (NVDA, JAWS, Sprachausgabe) über
//! UI-Automation-Benachrichtigungen. Damit hört man z. B. „Pause“ oder den neuen
//! Titel, auch wenn sich der Tastaturfokus dabei nicht bewegt.
//!
//! `UiaRaiseNotificationEvent` gibt es erst ab Windows 10 1709, deshalb wird die
//! Funktion zur Laufzeit geladen; fehlt sie, passiert einfach nichts.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

type Hresult = i32;
type HostProviderFn = unsafe extern "system" fn(hwnd: *mut c_void, provider: *mut *mut c_void) -> Hresult;
type NotifyFn = unsafe extern "system" fn(
    provider: *mut c_void,
    kind: i32,
    processing: i32,
    display: *mut u16,
    activity: *mut u16,
) -> Hresult;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

#[link(name = "oleaut32")]
extern "system" {
    fn SysAllocString(s: *const u16) -> *mut u16;
    fn SysFreeString(s: *mut u16);
}

/// NotificationKind_ActionCompleted
const KIND_ACTION_COMPLETED: i32 = 2;
/// NotificationProcessing_ImportantMostRecent
const PROCESSING_IMPORTANT_MOST_RECENT: i32 = 1;

struct Api {
    host_provider: HostProviderFn,
    notify: NotifyFn,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let lib = LoadLibraryW(wide("uiautomationcore.dll").as_ptr());
        if lib.is_null() {
            return None;
        }
        let host = GetProcAddress(lib, b"UiaHostProviderFromHwnd\0".as_ptr());
        let notify = GetProcAddress(lib, b"UiaRaiseNotificationEvent\0".as_ptr());
        if host.is_null() || notify.is_null() {
            return None;
        }
        Some(Api {
            host_provider: std::mem::transmute::<*mut c_void, HostProviderFn>(host),
            notify: std::mem::transmute::<*mut c_void, NotifyFn>(notify),
        })
    })
    .as_ref()
}

#[link(name = "user32")]
extern "system" {
    fn GetForegroundWindow() -> *mut c_void;
    fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
}

/// Ist gerade ein Fenster dieses Programms vorn? NVDA verwirft Ansagen von Programmen im Hintergrund.
fn in_front() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        let mut pid = 0;
        fg.is_null() || GetWindowThreadProcessId(fg, &mut pid) == 0 || pid == std::process::id()
    }
}

/// Eine Ansage, die kurz wartet: bis der Bildschirmleser nach einem Dialog oder neuem Fokus
/// ausgeredet hat und bis das Programm wieder vorn ist. Eine neuere ersetzt sie.
#[derive(Default)]
pub struct Later(Option<(String, Instant)>);

impl Later {
    const WAIT: Duration = Duration::from_millis(1200);

    pub fn set(&mut self, text: String) {
        self.0 = Some((text, Instant::now() + Self::WAIT));
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    /// In jedem Takt fragen: der Text, sobald er an der Reihe ist
    pub fn due(&mut self) -> Option<String> {
        let (_, at) = self.0.as_mut()?;
        if !in_front() {
            *at = Instant::now() + Self::WAIT;
        }
        if Instant::now() < *at {
            return None;
        }
        self.0.take().map(|x| x.0)
    }
}

/// Lässt den Bildschirmleser `text` vorlesen. `hwnd` ist das Hauptfenster.
pub fn announce(hwnd: *mut c_void, text: &str) {
    let Some(api) = api() else { return };
    if hwnd.is_null() || text.trim().is_empty() {
        return;
    }
    unsafe {
        let mut provider: *mut c_void = std::ptr::null_mut();
        if (api.host_provider)(hwnd, &mut provider) < 0 || provider.is_null() {
            return;
        }
        let display = SysAllocString(wide(text).as_ptr());
        let activity = SysAllocString(wide("ModPlayer.Ansage").as_ptr());
        let _ = (api.notify)(provider, KIND_ACTION_COMPLETED, PROCESSING_IMPORTANT_MOST_RECENT, display, activity);
        SysFreeString(display);
        SysFreeString(activity);
        release(provider);
    }
}

/// IUnknown::Release über die vtable (Index 2).
unsafe fn release(object: *mut c_void) {
    let vtable = *(object as *const *const usize);
    let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtable.add(2));
    release(object);
}
