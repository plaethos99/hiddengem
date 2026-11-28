use hiddengem_core::{CursorSample, MonitorInfo, Point, Rect, WindowInfo};
use std::ffi::c_void;
use std::mem::size_of;
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, FALSE, HWND, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, FindWindowExW, FindWindowW, GetCursorInfo, GetForegroundWindow,
    GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow, CURSORINFO, CURSOR_SHOWING,
    GWL_EXSTYLE, SW_RESTORE, WS_EX_TOOLWINDOW,
};

struct EnumState {
    self_pid: u32,
    presenter_hwnd: Option<u64>,
    windows: Vec<WindowInfo>,
}

pub fn enumerate_windows_win(self_pid: u32, presenter_hwnd: Option<u64>) -> Vec<WindowInfo> {
    let mut state = EnumState {
        self_pid,
        presenter_hwnd,
        windows: Vec::new(),
    };

    unsafe {
        let _ = EnumWindows(
            Some(enum_window_proc),
            LPARAM(&mut state as *mut EnumState as isize),
        );
    }

    state.windows
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam.0 as *mut EnumState);

    if !IsWindowVisible(hwnd).as_bool() {
        return TRUE;
    }

    // Skip invisible tool windows (floating tooltips, IME windows, etc.)
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return TRUE;
    }

    // Skip DWM-cloaked UWP / virtual desktop windows
    let mut cloaked: u32 = 0;
    let _ = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        size_of::<u32>() as u32,
    );
    if cloaked != 0 {
        return TRUE;
    }

    let title_len = GetWindowTextLengthW(hwnd);
    if title_len <= 0 {
        return TRUE;
    }

    let mut title_buf = vec![0u16; (title_len + 1) as usize];
    let copied = GetWindowTextW(hwnd, &mut title_buf);
    let title = String::from_utf16_lossy(&title_buf[..copied as usize]);
    if title.trim().is_empty() {
        return TRUE;
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let id = hwnd.0 as isize as u64;
    let is_self = pid == state.self_pid || state.presenter_hwnd == Some(id);

    let process_name = get_process_name(pid).unwrap_or_else(|| "unknown.exe".to_string());

    // Skip Windows Shell Program Manager & Taskbar shell chrome
    let proc_lower = process_name.to_ascii_lowercase();
    if proc_lower == "explorer.exe" && (title == "Program Manager" || title == "Task Switching") {
        return TRUE;
    }

    let is_minimized = IsIconic(hwnd).as_bool();

    let mut rect = RECT::default();
    let dwm_ok = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut rect as *mut RECT as *mut c_void,
        size_of::<RECT>() as u32,
    )
    .is_ok();
    if !dwm_ok {
        let _ = GetWindowRect(hwnd, &mut rect);
    }

    let bounds = Rect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    };

    if !is_minimized && (bounds.width() < 20 || bounds.height() < 20) {
        return TRUE;
    }

    let z_order = state.windows.len();
    state.windows.push(WindowInfo {
        id,
        pid,
        process_name,
        title,
        bounds,
        z_order,
        is_minimized,
        is_self,
    });

    TRUE
}

fn get_process_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid).ok()?;
        let mut buf = vec![0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);

        if !ok {
            return None;
        }
        let full_path = String::from_utf16_lossy(&buf[..len as usize]);
        full_path
            .rsplit(['\\', '/'])
            .next()
            .map(|s| s.to_string())
    }
}

pub fn enumerate_monitors_win() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_monitor_proc),
            LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize),
        );
    }
    monitors
}

unsafe extern "system" fn enum_monitor_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let monitors = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;

    if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _).as_bool() {
        let r = info.monitorInfo.rcMonitor;
        let is_primary = (info.monitorInfo.dwFlags & 1) != 0;
        let idx = monitors.len() + 1;
        let name = if is_primary {
            format!("Display {} (Primary) {}x{}", idx, r.right - r.left, r.bottom - r.top)
        } else {
            format!("Display {} ({}x{})", idx, r.right - r.left, r.bottom - r.top)
        };
        monitors.push(MonitorInfo {
            id: hmon.0 as isize as u64,
            name,
            bounds: Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
            is_primary,
        });
    }
    TRUE
}

pub fn foreground_window_win() -> Option<u64> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            None
        } else {
            Some(hwnd.0 as isize as u64)
        }
    }
}

pub fn focus_window_win(window_id: u64) -> bool {
    let hwnd = HWND(window_id as isize as *mut c_void);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd).as_bool()
    }
}

pub fn sample_cursor_win() -> CursorSample {
    unsafe {
        let mut info = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        if GetCursorInfo(&mut info).is_ok() {
            CursorSample {
                position: Point {
                    x: info.ptScreenPos.x,
                    y: info.ptScreenPos.y,
                },
                visible: (info.flags.0 & CURSOR_SHOWING.0) != 0,
            }
        } else {
            CursorSample::default()
        }
    }
}

/// Locate the Windows desktop shell window (wallpaper + desktop icons).
/// Checks `WorkerW` hosting `SHELLDLL_DefView` first, falling back to `Progman`.
pub fn find_desktop_window_win() -> Option<(u64, Rect)> {
    unsafe {
        let mut found: HWND = HWND::default();
        let _ = EnumWindows(
            Some(find_workerw_proc),
            LPARAM(&mut found as *mut HWND as isize),
        );
        if found.0.is_null() {
            if let Ok(progman) = FindWindowW(w!("Progman"), None) {
                found = progman;
            }
        }
        if found.0.is_null() {
            return None;
        }
        let mut r = RECT::default();
        if GetWindowRect(found, &mut r).is_ok() {
            Some((
                found.0 as isize as u64,
                Rect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                },
            ))
        } else {
            None
        }
    }
}

unsafe extern "system" fn find_workerw_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if let Ok(def_view) = FindWindowExW(hwnd, None, w!("SHELLDLL_DefView"), None) {
        if !def_view.0.is_null() {
            let out = &mut *(lparam.0 as *mut HWND);
            *out = hwnd;
            return FALSE;
        }
    }
    TRUE
}

/// Locate the primary Windows Taskbar window (`Shell_TrayWnd`).
pub fn find_taskbar_window_win() -> Option<(u64, Rect)> {
    unsafe {
        let hwnd = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        if hwnd.0.is_null() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        Some((
            hwnd.0 as isize as u64,
            Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
        ))
    }
}
