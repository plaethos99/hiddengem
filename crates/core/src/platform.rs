use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.left < other.right
            && self.right > other.left
            && self.top < other.bottom
            && self.bottom > other.top
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    /// Platform-native window handle (`HWND` on Windows, `CGWindowID` on macOS).
    pub id: u64,
    pub pid: u32,
    pub process_name: String,
    pub title: String,
    pub bounds: Rect,
    /// Z-order index: 0 is topmost (closest to user), larger numbers are further back.
    pub z_order: usize,
    pub is_minimized: bool,
    pub is_self: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub id: u64,
    pub name: String,
    pub bounds: Rect,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CursorSample {
    pub position: Point,
    pub visible: bool,
}

/// Platform-specific capture & presenter abstraction.
/// Constructed and owned on the dedicated capture thread.
pub trait CaptureBackend {
    /// Enumerate all eligible top-level windows ordered front-to-back (`z_order = 0` is topmost).
    fn enumerate_windows(&self) -> Vec<WindowInfo>;

    /// Enumerate connected displays.
    fn enumerate_monitors(&self) -> Vec<MonitorInfo>;

    /// Return the currently focused foreground window ID, if any.
    fn foreground_window(&self) -> Option<u64>;

    /// Bring a specific window to the foreground (used when cycling hidden apps).
    fn focus_window(&self, window_id: u64) -> bool;

    /// Sample the current OS cursor position and visibility.
    fn sample_cursor(&self) -> CursorSample;

    /// Synchronize taskbar visibility for hidden windows (Windows `ITaskbarList`; no-op on macOS).
    fn sync_taskbar_hidden(&mut self, hidden_window_ids: &[u64], enabled: bool);

    /// Restore all taskbar buttons that were hidden by this app.
    fn restore_all_taskbar_tabs(&mut self);

    /// Show or move the native Presenter Window (windowed or borderless fullscreen on a stage monitor).
    fn set_stage_monitor(&mut self, stage_monitor: Option<MonitorInfo>);

    /// Toggle whether the Presenter Window itself is shown.
    fn set_presenter_visible(&mut self, visible: bool);

    /// Render one frame of the Presenter Window.
    /// `visible_windows_back_to_front`: windows to composite in painter's order (bottom -> top).
    #[allow(clippy::too_many_arguments)]
    fn render_frame(
        &mut self,
        target_monitor: &MonitorInfo,
        visible_windows_back_to_front: &[WindowInfo],
        cursor_render: Option<Point>,
        backdrop_rgb: [f32; 3],
        frozen: bool,
        show_desktop: bool,
        show_taskbar: bool,
    );

    /// Return the native window ID of the Presenter Window so it is always excluded from capture.
    fn presenter_window_id(&self) -> Option<u64>;
}
