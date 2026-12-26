//! Schlanke, sichere Hülle um die C-API von libopenmpt.

use std::ffi::{c_char, c_int, c_void, CStr, CString};

#[repr(C)]
pub struct RawModule {
    _private: [u8; 0],
}

#[repr(C)]
pub struct InitialCtl {
    ctl: *const c_char,
    value: *const c_char,
}

type LogFunc = unsafe extern "C" fn(*const c_char, *mut c_void);
type ErrorFunc = unsafe extern "C" fn(c_int, *mut c_void) -> c_int;

#[link(name = "libopenmpt")]
extern "C" {
    fn openmpt_get_string(key: *const c_char) -> *const c_char;
    fn openmpt_free_string(s: *const c_char);
    fn openmpt_get_supported_extensions() -> *const c_char;
    fn openmpt_log_func_silent(message: *const c_char, user: *mut c_void);

    fn openmpt_module_create_from_memory2(
        filedata: *const c_void,
        filesize: usize,
        logfunc: Option<LogFunc>,
        loguser: *mut c_void,
        errfunc: Option<ErrorFunc>,
        erruser: *mut c_void,
        error: *mut c_int,
        error_message: *mut *const c_char,
        ctls: *const InitialCtl,
    ) -> *mut RawModule;
    fn openmpt_module_destroy(m: *mut RawModule);

    fn openmpt_module_set_repeat_count(m: *mut RawModule, count: i32) -> c_int;
    fn openmpt_module_get_duration_seconds(m: *mut RawModule) -> f64;
    fn openmpt_module_set_position_seconds(m: *mut RawModule, s: f64) -> f64;
    fn openmpt_module_get_position_seconds(m: *mut RawModule) -> f64;
    fn openmpt_module_set_render_param(m: *mut RawModule, param: c_int, value: i32) -> c_int;
    fn openmpt_module_read_interleaved_float_stereo(
        m: *mut RawModule,
        samplerate: i32,
        count: usize,
        buf: *mut f32,
    ) -> usize;
    fn openmpt_module_get_metadata(m: *mut RawModule, key: *const c_char) -> *const c_char;
    fn openmpt_module_get_current_speed(m: *mut RawModule) -> i32;
    fn openmpt_module_get_current_tempo2(m: *mut RawModule) -> f64;
    fn openmpt_module_get_current_order(m: *mut RawModule) -> i32;
    fn openmpt_module_get_current_pattern(m: *mut RawModule) -> i32;
    fn openmpt_module_get_current_row(m: *mut RawModule) -> i32;
    fn openmpt_module_get_current_channel_vu_mono(m: *mut RawModule, ch: i32) -> f32;
    fn openmpt_module_get_num_channels(m: *mut RawModule) -> i32;
    fn openmpt_module_get_num_orders(m: *mut RawModule) -> i32;
    fn openmpt_module_get_pattern_num_rows(m: *mut RawModule, pattern: i32) -> i32;
    fn openmpt_module_format_pattern_row_channel(
        m: *mut RawModule,
        pattern: i32,
        row: i32,
        channel: i32,
        width: usize,
        pad: c_int,
    ) -> *const c_char;
    fn openmpt_module_ctl_set_boolean(m: *mut RawModule, ctl: *const c_char, v: c_int) -> c_int;
    fn openmpt_module_ctl_set_text(m: *mut RawModule, ctl: *const c_char, v: *const c_char) -> c_int;
    fn openmpt_module_ctl_set_floatingpoint(m: *mut RawModule, ctl: *const c_char, v: f64) -> c_int;
}

pub const RENDER_STEREOSEPARATION_PERCENT: i32 = 2;
pub const RENDER_INTERPOLATIONFILTER_LENGTH: i32 = 3;

/// Übernimmt einen von libopenmpt gelieferten String und gibt ihn wieder frei.
unsafe fn take_string(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = CStr::from_ptr(p).to_string_lossy().into_owned();
    openmpt_free_string(p);
    s
}

pub fn library_version() -> String {
    let key = CString::new("library_version").unwrap();
    unsafe { take_string(openmpt_get_string(key.as_ptr())) }
}

pub fn supported_extensions() -> Vec<String> {
    let s = unsafe { take_string(openmpt_get_supported_extensions()) };
    s.split(';')
        .filter(|e| !e.is_empty())
        .map(|e| e.to_ascii_lowercase())
        .collect()
}

pub struct Module {
    ptr: *mut RawModule,
}

// libopenmpt-Module sind nicht threadsicher, dürfen aber zwischen Threads
// verschoben werden. Der Zugriff wird über einen Mutex serialisiert.
unsafe impl Send for Module {}

impl Module {
    /// Lädt ein Modul aus dem Speicher. `light` überspringt Samples (für schnelle Metadaten).
    pub fn load(data: &[u8], light: bool) -> Result<Module, String> {
        let keep: Vec<(CString, CString)> = if light {
            vec![
                (CString::new("load.skip_samples").unwrap(), CString::new("1").unwrap()),
                (CString::new("load.skip_plugins").unwrap(), CString::new("1").unwrap()),
            ]
        } else {
            Vec::new()
        };
        let mut ctls: Vec<InitialCtl> = keep
            .iter()
            .map(|(k, v)| InitialCtl { ctl: k.as_ptr(), value: v.as_ptr() })
            .collect();
        ctls.push(InitialCtl { ctl: std::ptr::null(), value: std::ptr::null() });

        let mut err: c_int = 0;
        let mut msg: *const c_char = std::ptr::null();
        let ptr = unsafe {
            openmpt_module_create_from_memory2(
                data.as_ptr() as *const c_void,
                data.len(),
                Some(openmpt_log_func_silent),
                std::ptr::null_mut(),
                None,
                std::ptr::null_mut(),
                &mut err,
                &mut msg,
                ctls.as_ptr(),
            )
        };
        let text = unsafe { take_string(msg) };
        if ptr.is_null() {
            Err(if text.is_empty() { format!("Fehlercode {err}") } else { text })
        } else {
            Ok(Module { ptr })
        }
    }

    pub fn read_stereo(&mut self, rate: u32, buf: &mut [f32]) -> usize {
        unsafe {
            openmpt_module_read_interleaved_float_stereo(self.ptr, rate as i32, buf.len() / 2, buf.as_mut_ptr())
        }
    }

    pub fn set_repeat_count(&mut self, n: i32) {
        unsafe { openmpt_module_set_repeat_count(self.ptr, n) };
    }
    pub fn duration(&self) -> f64 {
        unsafe { openmpt_module_get_duration_seconds(self.ptr) }
    }
    pub fn position(&self) -> f64 {
        unsafe { openmpt_module_get_position_seconds(self.ptr) }
    }
    pub fn seek(&mut self, s: f64) {
        unsafe { openmpt_module_set_position_seconds(self.ptr, s) };
    }
    pub fn set_render_param(&mut self, param: i32, value: i32) {
        unsafe { openmpt_module_set_render_param(self.ptr, param, value) };
    }
    pub fn ctl_bool(&mut self, key: &str, v: bool) {
        let k = CString::new(key).unwrap();
        unsafe { openmpt_module_ctl_set_boolean(self.ptr, k.as_ptr(), v as c_int) };
    }
    pub fn ctl_float(&mut self, key: &str, v: f64) {
        let k = CString::new(key).unwrap();
        unsafe { openmpt_module_ctl_set_floatingpoint(self.ptr, k.as_ptr(), v) };
    }
    pub fn ctl_text(&mut self, key: &str, v: &str) {
        let k = CString::new(key).unwrap();
        let v = CString::new(v).unwrap();
        unsafe { openmpt_module_ctl_set_text(self.ptr, k.as_ptr(), v.as_ptr()) };
    }
    pub fn metadata(&self, key: &str) -> String {
        let k = CString::new(key).unwrap();
        unsafe { take_string(openmpt_module_get_metadata(self.ptr, k.as_ptr())) }
    }
    /// Amiga-MOD (ProTracker, NoiseTracker, Soundtracker und Verwandte)
    pub fn is_amiga_mod(&self) -> bool {
        matches!(self.metadata("type").to_ascii_lowercase().as_str(), "mod" | "stk" | "m15")
    }
    pub fn channels(&self) -> i32 {
        unsafe { openmpt_module_get_num_channels(self.ptr) }
    }
    pub fn num_orders(&self) -> i32 {
        unsafe { openmpt_module_get_num_orders(self.ptr) }
    }
    pub fn speed(&self) -> i32 {
        unsafe { openmpt_module_get_current_speed(self.ptr) }
    }
    pub fn tempo(&self) -> f64 {
        unsafe { openmpt_module_get_current_tempo2(self.ptr) }
    }
    pub fn order(&self) -> i32 {
        unsafe { openmpt_module_get_current_order(self.ptr) }
    }
    pub fn pattern(&self) -> i32 {
        unsafe { openmpt_module_get_current_pattern(self.ptr) }
    }
    pub fn row(&self) -> i32 {
        unsafe { openmpt_module_get_current_row(self.ptr) }
    }
    pub fn channel_vu(&self, ch: i32) -> f32 {
        unsafe { openmpt_module_get_current_channel_vu_mono(self.ptr, ch) }
    }
    pub fn pattern_rows(&self, pattern: i32) -> i32 {
        unsafe { openmpt_module_get_pattern_num_rows(self.ptr, pattern) }
    }
    pub fn format_cell(&self, pattern: i32, row: i32, ch: i32, width: usize) -> String {
        unsafe { take_string(openmpt_module_format_pattern_row_channel(self.ptr, pattern, row, ch, width, 1)) }
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        unsafe { openmpt_module_destroy(self.ptr) };
    }
}
