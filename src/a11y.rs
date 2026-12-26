//! Ansagen für Bildschirmleser (NVDA, JAWS, Sprachausgabe) über
//! UI-Automation-Benachrichtigungen. Damit hört man z. B. „Pause“ oder den neuen
//! Titel, auch wenn sich der Tastaturfokus dabei nicht bewegt.
//!
//! `UiaRaiseNotificationEvent` gibt es erst ab Windows 10 1709, deshalb wird die
//! Funktion zur Laufzeit geladen; fehlt sie, passiert einfach nichts.

use std::ffi::c_void;
use std::sync::OnceLock;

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
