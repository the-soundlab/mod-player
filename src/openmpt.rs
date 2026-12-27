//! Schlanke, sichere Hülle um die C-API von libopenmpt.

use std::ffi::{c_char, c_int, c_void, CStr, CString};

#[repr(C)]
pub struct RawModule {
    _private: [u8; 0],
}

#[repr(C)]
pub struct RawModuleExt {
    _private: [u8; 0],
}

/// Schnittstelle „interactive“ von libopenmpt_ext (libopenmpt_ext.h): 16 Funktionszeiger, von
/// denen hier nur die zum Stummschalten der Kanäle gebraucht werden
#[repr(C)]
#[derive(Clone, Copy)]
struct Interactive {
    _before: [usize; 10],
    set_channel_mute_status: Option<unsafe extern "C" fn(*mut RawModuleExt, i32, c_int) -> c_int>,
    get_channel_mute_status: Option<unsafe extern "C" fn(*mut RawModuleExt, i32) -> c_int>,
    _after: [usize; 4],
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
    fn openmpt_module_ext_create_from_memory(
        filedata: *const c_void,
        filesize: usize,
        logfunc: Option<LogFunc>,
        loguser: *mut c_void,
        errfunc: Option<ErrorFunc>,
        erruser: *mut c_void,
        error: *mut c_int,
        error_message: *mut *const c_char,
        ctls: *const InitialCtl,
    ) -> *mut RawModuleExt;
    fn openmpt_module_ext_destroy(m: *mut RawModuleExt);
    fn openmpt_module_ext_get_module(m: *mut RawModuleExt) -> *mut RawModule;
    fn openmpt_module_ext_get_interface(m: *mut RawModuleExt, id: *const c_char, iface: *mut c_void, size: usize) -> c_int;

    fn openmpt_module_get_num_subsongs(m: *mut RawModule) -> i32;
    fn openmpt_module_get_subsong_name(m: *mut RawModule, index: i32) -> *const c_char;
    fn openmpt_module_select_subsong(m: *mut RawModule, index: i32) -> c_int;
    fn openmpt_module_get_channel_name(m: *mut RawModule, index: i32) -> *const c_char;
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
    fn openmpt_module_get_order_pattern(m: *mut RawModule, order: i32) -> i32;
    fn openmpt_module_set_position_order_row(m: *mut RawModule, order: i32, row: i32) -> f64;
    fn openmpt_module_get_pattern_row_channel_command(m: *mut RawModule, pattern: i32, row: i32, channel: i32, command: c_int) -> u8;
    fn openmpt_module_format_pattern_row_channel_command(
        m: *mut RawModule,
        pattern: i32,
        row: i32,
        channel: i32,
        command: c_int,
    ) -> *const c_char;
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

/// Teile einer Pattern-Zelle (OPENMPT_MODULE_COMMAND_…)
#[derive(Clone, Copy)]
pub enum Cell {
    Note = 0,
    Instrument = 1,
    VolumeEffect = 2,
    Effect = 3,
    Volume = 4,
    Parameter = 5,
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
    /// Besitzer von `ptr`, wenn das Modul mit Samples geladen ist (dann mit `interactive`)
    ext: *mut RawModuleExt,
    interactive: Option<Interactive>,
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
        let (bytes, len) = (data.as_ptr() as *const c_void, data.len());
        let none = std::ptr::null_mut();
        let mut ext: *mut RawModuleExt = std::ptr::null_mut();
        let ptr = unsafe {
            if light {
                openmpt_module_create_from_memory2(bytes, len, Some(openmpt_log_func_silent), none, None, none, &mut err, &mut msg, ctls.as_ptr())
            } else {
                ext = openmpt_module_ext_create_from_memory(
                    bytes,
                    len,
                    Some(openmpt_log_func_silent),
                    none,
                    None,
                    none,
                    &mut err,
                    &mut msg,
                    ctls.as_ptr(),
                );
                if ext.is_null() {
                    std::ptr::null_mut()
                } else {
                    openmpt_module_ext_get_module(ext)
                }
            }
        };
        let text = unsafe { take_string(msg) };
        if ptr.is_null() {
            Err(if text.is_empty() { tf!("Fehlercode {}", err) } else { text })
        } else {
            let mut iface = Interactive { _before: [0; 10], set_channel_mute_status: None, get_channel_mute_status: None, _after: [0; 4] };
            let found = !ext.is_null()
                && unsafe {
                    openmpt_module_ext_get_interface(
                        ext,
                        c"interactive".as_ptr(),
                        &mut iface as *mut Interactive as *mut c_void,
                        std::mem::size_of::<Interactive>(),
                    )
                } != 0;
            Ok(Module { ptr, ext, interactive: found.then_some(iface) })
        }
    }

    /// Kanal stummschalten oder wieder einschalten
    pub fn mute_channel(&mut self, ch: i32, mute: bool) {
        if let Some(f) = self.interactive.and_then(|i| i.set_channel_mute_status) {
            unsafe { f(self.ext, ch, mute as c_int) };
        }
    }

    #[cfg(test)]
    fn channel_muted(&self, ch: i32) -> bool {
        self.interactive.and_then(|i| i.get_channel_mute_status).is_some_and(|f| unsafe { f(self.ext, ch) } == 1)
    }

    /// Name eines Kanals aus der Datei (oft leer)
    pub fn channel_name(&self, ch: i32) -> String {
        unsafe { take_string(openmpt_module_get_channel_name(self.ptr, ch)) }
    }

    /// Zahl der Unterlieder (mindestens 1)
    pub fn subsongs(&self) -> i32 {
        unsafe { openmpt_module_get_num_subsongs(self.ptr) }.max(1)
    }

    pub fn subsong_name(&self, i: i32) -> String {
        unsafe { take_string(openmpt_module_get_subsong_name(self.ptr, i)) }
    }

    /// Unterlied wählen und an seinen Anfang gehen; Dauer und Position gelten dann dafür
    pub fn select_subsong(&mut self, i: i32) -> bool {
        unsafe { openmpt_module_select_subsong(self.ptr, i) != 0 }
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
    /// Pattern an einer Stelle der Abfolge; `None` bei Trennzeichen („+++“, „---“)
    pub fn order_pattern(&self, order: i32) -> Option<i32> {
        let p = unsafe { openmpt_module_get_order_pattern(self.ptr, order) };
        (p >= 0 && self.pattern_rows(p) > 0).then_some(p)
    }
    pub fn go_to_row(&mut self, order: i32, row: i32) {
        unsafe { openmpt_module_set_position_order_row(self.ptr, order, row) };
    }
    pub fn cell_value(&self, pattern: i32, row: i32, ch: i32, cell: Cell) -> u8 {
        unsafe { openmpt_module_get_pattern_row_channel_command(self.ptr, pattern, row, ch, cell as c_int) }
    }
    pub fn cell_text(&self, pattern: i32, row: i32, ch: i32, cell: Cell) -> String {
        unsafe { take_string(openmpt_module_format_pattern_row_channel_command(self.ptr, pattern, row, ch, cell as c_int)) }
    }
    pub fn format_cell(&self, pattern: i32, row: i32, ch: i32, width: usize) -> String {
        unsafe { take_string(openmpt_module_format_pattern_row_channel(self.ptr, pattern, row, ch, width, 1)) }
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            if self.ext.is_null() {
                openmpt_module_destroy(self.ptr);
            } else {
                // Gibt auch `ptr` frei
                openmpt_module_ext_destroy(self.ext);
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Kleines MOD mit vier Kanälen: Kanal 1 und 2 spielen je einen Ton (Rechteck). `orders`
    /// nennt die Pattern; Pattern 1 springt mit B01 auf sich selbst zurück.
    pub fn test_mod(orders: &[u8]) -> Vec<u8> {
        let mut m = b"Test".to_vec();
        m.resize(20, 0);
        // Sample 1: 64 Bytes, Schleife über das ganze Sample, volle Lautstärke
        let mut head = b"Rechteck".to_vec();
        head.resize(22, 0);
        head.extend([0, 32, 0, 64, 0, 0, 0, 32]);
        m.extend(&head);
        for _ in 0..30 {
            m.extend([0u8; 22]);
            m.extend([0, 0, 0, 0, 0, 0, 0, 1]);
        }
        m.extend([orders.len() as u8, 127]);
        let mut o = orders.to_vec();
        o.resize(128, 0);
        m.extend(&o);
        m.extend(b"M.K.");
        for p in 0..=orders.iter().copied().max().unwrap_or(0) {
            let mut pat = vec![0u8; 64 * 16];
            // Zelle: Periode 428 (C) und 214, Sample 1
            pat[..4].copy_from_slice(&[0x01, 0xAC, 0x10, 0]);
            pat[4..8].copy_from_slice(&[0x00, 0xD6, 0x10, 0]);
            if p == 0 {
                // Pattern 0 endet mit einem Sprung zum Anfang (B00): was danach steht, ist ein Unterlied
                pat[63 * 16 + 12..].copy_from_slice(&[0, 0, 0x0B, 0]);
            }
            m.extend(&pat);
        }
        m.extend((0..64).map(|i| if i < 32 { 100u8 } else { 156 }));
        m
    }

    fn peak(m: &mut Module) -> f32 {
        let mut buf = vec![0f32; 4800 * 2];
        let n = m.read_stereo(48000, &mut buf);
        buf[..n * 2].iter().fold(0.0, |a, b| a.max(b.abs()))
    }

    #[test]
    fn channels_can_be_muted() {
        let mut m = Module::load(&test_mod(&[0]), false).unwrap();
        assert_eq!(m.channels(), 4);
        assert!(peak(&mut m) > 0.05);
        m.mute_channel(0, true);
        assert!(m.channel_muted(0) && !m.channel_muted(1));
        m.mute_channel(1, true);
        peak(&mut m);
        assert!(peak(&mut m) < 0.001, "beide Kanäle stumm");
        // Bleibt nach dem Springen erhalten
        m.seek(0.0);
        assert!(m.channel_muted(0) && m.channel_muted(1));
        peak(&mut m);
        assert!(peak(&mut m) < 0.001);
        m.mute_channel(0, false);
        m.seek(0.0);
        assert!(peak(&mut m) > 0.02);
    }

    #[test]
    fn subsongs_are_found_and_selected() {
        let mut m = Module::load(&test_mod(&[0, 1, 1]), false).unwrap();
        assert_eq!(m.subsongs(), 2);
        let first = m.duration();
        assert!(m.select_subsong(1));
        assert!(m.duration() > first * 1.5, "{} und {first}", m.duration());
        assert!(!m.select_subsong(7));
        assert_eq!(Module::load(&test_mod(&[0]), true).unwrap().subsongs(), 1);
    }
}
