use std::collections::HashSet;
use std::ffi::c_void;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};

/// Manages hiding and restoring third-party application buttons on the Windows Taskbar
/// using the standard documented `ITaskbarList` Shell COM interface (no DLL injection, no admin).
pub struct TaskbarManager {
    taskbar: Option<ITaskbarList>,
    hidden_hwnds: HashSet<u64>,
}

impl TaskbarManager {
    pub fn new() -> Self {
        let taskbar = unsafe {
            CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
                .ok()
                .and_then(|tb| tb.HrInit().ok().map(|_| tb))
        };
        Self {
            taskbar,
            hidden_hwnds: HashSet::new(),
        }
    }

    /// Synchronize the set of windows whose taskbar tabs should currently be hidden.
    pub fn sync_hidden(&mut self, desired_hidden: &[u64], enabled: bool) {
        if !enabled {
            self.restore_all();
            return;
        }
        let Some(ref tb) = self.taskbar else {
            return;
        };

        let desired_set: HashSet<u64> = desired_hidden.iter().copied().collect();

        // Restore any windows that are no longer hidden
        let to_restore: Vec<u64> = self
            .hidden_hwnds
            .difference(&desired_set)
            .copied()
            .collect();
        for id in to_restore {
            let hwnd = HWND(id as isize as *mut c_void);
            unsafe {
                let _ = tb.AddTab(hwnd);
            }
            self.hidden_hwnds.remove(&id);
        }

        // Hide newly hidden windows from taskbar
        for &id in &desired_set {
            if !self.hidden_hwnds.contains(&id) {
                let hwnd = HWND(id as isize as *mut c_void);
                unsafe {
                    if tb.DeleteTab(hwnd).is_ok() {
                        self.hidden_hwnds.insert(id);
                    }
                }
            }
        }
    }

    /// Restore every taskbar button hidden by this manager.
    pub fn restore_all(&mut self) {
        if let Some(ref tb) = self.taskbar {
            for id in self.hidden_hwnds.drain() {
                let hwnd = HWND(id as isize as *mut c_void);
                unsafe {
                    let _ = tb.AddTab(hwnd);
                }
            }
        } else {
            self.hidden_hwnds.clear();
        }
    }
}

impl Drop for TaskbarManager {
    fn drop(&mut self) {
        self.restore_all();
    }
}
