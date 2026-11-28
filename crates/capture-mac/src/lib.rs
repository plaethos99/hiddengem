#[cfg(target_os = "macos")]
mod backend {
    use hiddengem_core::{CaptureBackend, CursorSample, MonitorInfo, Point, WindowInfo};
    use std::ffi::CStr;
    use std::os::raw::c_char;

    extern "C" {
        fn hg_mac_init();
        fn hg_mac_presenter_window_id() -> u64;
        fn hg_mac_set_presenter_visible(visible: bool);
        fn hg_mac_set_stage_monitor(x: i32, y: i32, w: i32, h: i32, fullscreen: bool);
        fn hg_mac_update_frame(
            display_id: u32,
            allowed_ptr: *const u64,
            allowed_count: i32,
            mon_x: i32,
            mon_y: i32,
            mon_w: i32,
            mon_h: i32,
            cursor_x: i32,
            cursor_y: i32,
            cursor_visible: bool,
            frozen: bool,
            show_desktop: bool,
        );
        fn hg_mac_enumerate_windows_json() -> *mut c_char;
        fn hg_mac_enumerate_monitors_json() -> *mut c_char;
        fn hg_mac_focus_pid(pid: u32) -> bool;
        fn hg_mac_sample_cursor(out_x: *mut i32, out_y: *mut i32);
        fn hg_mac_free_string(ptr: *mut c_char);
    }

    pub struct MacBackend {
        last_windows: Vec<WindowInfo>,
    }

    impl MacBackend {
        pub fn new() -> Result<Self, String> {
            unsafe { hg_mac_init() };
            Ok(Self {
                last_windows: Vec::new(),
            })
        }
    }

    impl CaptureBackend for MacBackend {
        fn enumerate_windows(&self) -> Vec<WindowInfo> {
            unsafe {
                let ptr = hg_mac_enumerate_windows_json();
                if ptr.is_null() {
                    return Vec::new();
                }
                let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
                hg_mac_free_string(ptr);
                serde_json::from_str(&s).unwrap_or_default()
            }
        }

        fn enumerate_monitors(&self) -> Vec<MonitorInfo> {
            unsafe {
                let ptr = hg_mac_enumerate_monitors_json();
                if ptr.is_null() {
                    return Vec::new();
                }
                let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
                hg_mac_free_string(ptr);
                serde_json::from_str(&s).unwrap_or_default()
            }
        }

        fn foreground_window(&self) -> Option<u64> {
            self.enumerate_windows()
                .into_iter()
                .find(|w| !w.is_self)
                .map(|w| w.id)
        }

        fn focus_window(&self, window_id: u64) -> bool {
            let windows = self.enumerate_windows();
            if let Some(w) = windows.into_iter().find(|w| w.id == window_id) {
                unsafe { hg_mac_focus_pid(w.pid) }
            } else {
                false
            }
        }

        fn sample_cursor(&self) -> CursorSample {
            let mut x = 0i32;
            let mut y = 0i32;
            unsafe { hg_mac_sample_cursor(&mut x, &mut y) };
            CursorSample {
                position: Point { x, y },
                visible: true,
            }
        }

        fn sync_taskbar_hidden(&mut self, _hidden_window_ids: &[u64], _enabled: bool) {
            // macOS ScreenCaptureKit handles window exclusion natively at the compositor level.
        }

        fn restore_all_taskbar_tabs(&mut self) {}

        fn set_stage_monitor(&mut self, stage_monitor: Option<MonitorInfo>) {
            unsafe {
                match stage_monitor {
                    Some(m) => hg_mac_set_stage_monitor(
                        m.bounds.left,
                        m.bounds.top,
                        m.bounds.width(),
                        m.bounds.height(),
                        true,
                    ),
                    None => hg_mac_set_stage_monitor(120, 120, 1280, 720, false),
                }
            }
        }

        fn set_presenter_visible(&mut self, visible: bool) {
            unsafe { hg_mac_set_presenter_visible(visible) };
        }

        fn render_frame(
            &mut self,
            target_monitor: &MonitorInfo,
            visible_windows_back_to_front: &[WindowInfo],
            cursor_render: Option<Point>,
            _backdrop_rgb: [f32; 3],
            frozen: bool,
            show_desktop: bool,
            _show_taskbar: bool,
        ) {
            let ids: Vec<u64> = visible_windows_back_to_front.iter().map(|w| w.id).collect();
            let (cx, cy, cvis) = match cursor_render {
                Some(p) => (p.x, p.y, true),
                None => (0, 0, false),
            };
            unsafe {
                hg_mac_update_frame(
                    target_monitor.id as u32,
                    ids.as_ptr(),
                    ids.len() as i32,
                    target_monitor.bounds.left,
                    target_monitor.bounds.top,
                    target_monitor.bounds.width(),
                    target_monitor.bounds.height(),
                    cx,
                    cy,
                    cvis,
                    frozen,
                    show_desktop,
                );
            }
            self.last_windows = visible_windows_back_to_front.to_vec();
        }

        fn presenter_window_id(&self) -> Option<u64> {
            let id = unsafe { hg_mac_presenter_window_id() };
            if id == 0 { None } else { Some(id) }
        }
    }
}

#[cfg(target_os = "macos")]
pub use backend::MacBackend;
