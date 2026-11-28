use hiddengem_core::MonitorInfo;
use std::cell::Cell;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
    RegisterClassExW, SetWindowLongW, SetWindowPos, ShowWindow, TranslateMessage, CW_USEDEFAULT,
    GWL_STYLE, HWND_TOP, MSG, PM_REMOVE, SWP_FRAMECHANGED, SWP_NOZORDER, SW_HIDE, SW_SHOW,
    WM_CLOSE, WM_SIZE, WNDCLASSEXW, WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};

thread_local! {
    static PENDING_RESIZE: Cell<Option<(u32, u32)>> = const { Cell::new(None) };
}

pub struct PresenterWindow {
    hwnd: HWND,
    windowed_size: (i32, i32),
}

impl PresenterWindow {
    pub fn new(title: &str, width: i32, height: i32) -> Result<Self, String> {
        unsafe {
            let hinstance = GetModuleHandleW(None)
                .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;

            let class_name = to_wide("HiddenGemPresenterWindow");
            let title_wide = to_wide(title);

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(presenter_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title_wide.as_ptr()),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                width,
                height,
                None,
                None,
                hinstance,
                None,
            )
            .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

            Ok(Self {
                hwnd,
                windowed_size: (width, height),
            })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn hwnd_u64(&self) -> u64 {
        self.hwnd.0 as isize as u64
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
    }

    /// Snap the Presenter Window borderless full-screen onto a 2nd monitor ("Stage Mode"),
    /// or restore it to a normal resizable window when `stage` is `None`.
    pub fn set_stage_monitor(&self, stage: Option<&MonitorInfo>) {
        unsafe {
            match stage {
                Some(mon) => {
                    SetWindowLongW(self.hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as i32);
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOP,
                        mon.bounds.left,
                        mon.bounds.top,
                        mon.bounds.width(),
                        mon.bounds.height(),
                        SWP_FRAMECHANGED,
                    );
                }
                None => {
                    SetWindowLongW(
                        self.hwnd,
                        GWL_STYLE,
                        (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 as i32,
                    );
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOP,
                        120,
                        120,
                        self.windowed_size.0,
                        self.windowed_size.1,
                        SWP_FRAMECHANGED | SWP_NOZORDER,
                    );
                }
            }
        }
    }

    pub fn pump_messages(&self) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, self.hwnd, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    pub fn take_pending_resize(&self) -> Option<(u32, u32)> {
        PENDING_RESIZE.with(|c| c.take())
    }
}

impl Drop for PresenterWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn presenter_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as u32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
            if w > 0 && h > 0 {
                PENDING_RESIZE.with(|c| c.set(Some((w, h))));
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // Hide instead of destroying so user doesn't accidentally kill active share
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}
