use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisibilityMode {
    /// Fail-closed: ONLY explicitly allowed apps/windows are shown.
    Whitelist,
    /// Show all desktop windows EXCEPT explicitly hidden apps/windows.
    Blacklist,
}

impl Default for VisibilityMode {
    fn default() -> Self {
        Self::Whitelist
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorMode {
    /// Show live cursor over visible windows; freeze at last visible spot over hidden windows.
    SmartFreeze,
    /// Show live cursor over visible windows; hide cursor over hidden windows.
    SmartHide,
    /// Always render live cursor.
    AlwaysShow,
    /// Never render cursor.
    AlwaysHide,
}

impl Default for CursorMode {
    fn default() -> Self {
        Self::SmartFreeze
    }
}

impl CursorMode {
    pub fn next(self) -> Self {
        match self {
            Self::SmartFreeze => Self::SmartHide,
            Self::SmartHide => Self::AlwaysShow,
            Self::AlwaysShow => Self::AlwaysHide,
            Self::AlwaysHide => Self::SmartFreeze,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SmartFreeze => "Smart (Freeze)",
            Self::SmartHide => "Smart (Hide)",
            Self::AlwaysShow => "Always Show",
            Self::AlwaysHide => "Always Hide",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub mode: VisibilityMode,
    pub cursor_mode: CursorMode,
    /// Remembered cursor mode before quick "Force Show Mouse" toggle.
    pub previous_cursor_mode: CursorMode,
    /// Process names (lowercase, e.g. "chrome.exe" or "Google Chrome") allowed in Whitelist mode.
    pub whitelist_processes: HashSet<String>,
    /// Specific window IDs allowed in Whitelist mode.
    pub whitelist_windows: HashSet<u64>,
    /// Process names hidden in Blacklist mode (e.g. "antigravity.exe", "claude.exe", "code.exe").
    pub blacklist_processes: HashSet<String>,
    /// Specific window IDs hidden in Blacklist mode.
    pub blacklist_windows: HashSet<u64>,
    /// Freeze the Presenter frame (panic mode).
    pub frozen: bool,
    /// Selected monitor ID to mirror (None = primary monitor).
    pub target_monitor_id: Option<u64>,
    /// Optional 2nd monitor ID for Borderless Full-Screen Stage mode (None = normal window).
    pub stage_monitor_id: Option<u64>,
    /// Hide hidden third-party apps from the Windows taskbar via ITaskbarList.
    pub hide_hidden_from_taskbar: bool,
    /// Protect our own Control Bar from screen capture (WDA_EXCLUDEFROMCAPTURE / sharingType = .none).
    pub protect_control_bar: bool,
    /// Show the real OS desktop (wallpaper + desktop icons) underneath allowed windows.
    pub show_desktop: bool,
    /// Optionally composite the Windows Taskbar on the Presenter canvas.
    pub show_taskbar: bool,
    /// Background clear color [R, G, B] in 0.0..=1.0 for the Presenter canvas.
    pub backdrop_rgb: [f32; 3],
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut blacklist_processes = HashSet::new();
        for name in [
            "antigravity.exe",
            "antigravity",
            "claude.exe",
            "claude",
            "code.exe",
            "cursor.exe",
            "obsidian.exe",
        ] {
            blacklist_processes.insert(name.to_string());
        }

        Self {
            mode: VisibilityMode::Whitelist,
            cursor_mode: CursorMode::SmartFreeze,
            previous_cursor_mode: CursorMode::SmartFreeze,
            whitelist_processes: HashSet::new(),
            whitelist_windows: HashSet::new(),
            blacklist_processes,
            blacklist_windows: HashSet::new(),
            frozen: false,
            target_monitor_id: None,
            stage_monitor_id: None,
            hide_hidden_from_taskbar: true,
            protect_control_bar: true,
            show_desktop: true,
            show_taskbar: false,
            backdrop_rgb: [0.09, 0.10, 0.12],
        }
    }
}
