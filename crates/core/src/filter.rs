use crate::config::{AppConfig, VisibilityMode};
use crate::platform::{MonitorInfo, WindowInfo};

#[derive(Debug, Clone, Default)]
pub struct FilterResult {
    /// Allowed windows ordered back-to-front (painter's order for compositing).
    pub visible_back_to_front: Vec<WindowInfo>,
    /// Allowed windows ordered front-to-back (for hit-testing).
    pub visible_front_to_back: Vec<WindowInfo>,
    /// Hidden third-party windows ordered front-to-back (for cycling & taskbar hiding).
    pub hidden_front_to_back: Vec<WindowInfo>,
}

pub struct WindowFilter;

impl WindowFilter {
    /// Normalize a process name for case-insensitive matching.
    pub fn normalize_proc(name: &str) -> String {
        name.trim().to_ascii_lowercase()
    }

    /// Returns true if the window is explicitly allowed to be shown to the client.
    pub fn is_window_visible(window: &WindowInfo, config: &AppConfig) -> bool {
        if window.is_self {
            return false;
        }
        let proc_norm = Self::normalize_proc(&window.process_name);

        match config.mode {
            VisibilityMode::Whitelist => {
                config.whitelist_windows.contains(&window.id)
                    || config.whitelist_processes.contains(&proc_norm)
            }
            VisibilityMode::Blacklist => {
                !config.blacklist_windows.contains(&window.id)
                    && !config.blacklist_processes.contains(&proc_norm)
            }
        }
    }

    /// Partition a front-to-back list of windows into visible (for compositing) and hidden.
    pub fn partition(
        windows_front_to_back: &[WindowInfo],
        config: &AppConfig,
        target_monitor: Option<&MonitorInfo>,
    ) -> FilterResult {
        let mut visible_front_to_back = Vec::new();
        let mut hidden_front_to_back = Vec::new();

        for w in windows_front_to_back {
            if w.is_self {
                continue;
            }
            if Self::is_window_visible(w, config) {
                if !w.is_minimized {
                    if let Some(mon) = target_monitor {
                        if w.bounds.intersects(&mon.bounds) {
                            visible_front_to_back.push(w.clone());
                        }
                    } else {
                        visible_front_to_back.push(w.clone());
                    }
                }
            } else {
                hidden_front_to_back.push(w.clone());
            }
        }

        let mut visible_back_to_front = visible_front_to_back.clone();
        visible_back_to_front.reverse();

        FilterResult {
            visible_back_to_front,
            visible_front_to_back,
            hidden_front_to_back,
        }
    }

    /// Toggle visibility of a single window in the current mode.
    /// Returns `true` if the window is now HIDDEN, `false` if now VISIBLE.
    pub fn toggle_window(window: &WindowInfo, config: &mut AppConfig) -> bool {
        let proc_norm = Self::normalize_proc(&window.process_name);
        let currently_visible = Self::is_window_visible(window, config);

        match config.mode {
            VisibilityMode::Whitelist => {
                if currently_visible {
                    config.whitelist_windows.remove(&window.id);
                    config.whitelist_processes.remove(&proc_norm);
                    true
                } else {
                    config.whitelist_windows.insert(window.id);
                    false
                }
            }
            VisibilityMode::Blacklist => {
                if currently_visible {
                    config.blacklist_windows.insert(window.id);
                    true
                } else {
                    config.blacklist_windows.remove(&window.id);
                    config.blacklist_processes.remove(&proc_norm);
                    false
                }
            }
        }
    }

    /// Unhide all hidden windows (switches to Blacklist with empty blocklists, or clears hides).
    pub fn unhide_all(config: &mut AppConfig, all_windows: &[WindowInfo]) {
        match config.mode {
            VisibilityMode::Blacklist => {
                config.blacklist_windows.clear();
                config.blacklist_processes.clear();
            }
            VisibilityMode::Whitelist => {
                for w in all_windows {
                    if !w.is_self {
                        config.whitelist_windows.insert(w.id);
                    }
                }
            }
        }
    }
}

/// Cycles cleanly through hidden windows via hotkeys (Next / Previous).
#[derive(Debug, Default)]
pub struct HiddenWindowCycler {
    last_focused_id: Option<u64>,
}

impl HiddenWindowCycler {
    pub fn cycle(
        &mut self,
        hidden_windows: &[WindowInfo],
        current_foreground: Option<u64>,
        forward: bool,
    ) -> Option<u64> {
        // Stable ordering by window ID so repeatedly pressing Next cycles deterministically
        // even as Z-order changes when a window is brought to the foreground!
        let mut ids: Vec<u64> = hidden_windows.iter().map(|w| w.id).collect();
        ids.sort_unstable();
        ids.dedup();

        if ids.is_empty() {
            self.last_focused_id = None;
            return None;
        }

        let anchor = current_foreground
            .filter(|id| ids.contains(id))
            .or_else(|| self.last_focused_id.filter(|id| ids.contains(id)));

        let next_idx = match anchor.and_then(|a| ids.iter().position(|&id| id == a)) {
            Some(idx) => {
                if forward {
                    (idx + 1) % ids.len()
                } else if idx == 0 {
                    ids.len() - 1
                } else {
                    idx - 1
                }
            }
            None => 0,
        };

        let chosen = ids[next_idx];
        self.last_focused_id = Some(chosen);
        Some(chosen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Rect;

    fn win(id: u64, proc_name: &str, z: usize) -> WindowInfo {
        WindowInfo {
            id,
            pid: id as u32,
            process_name: proc_name.to_string(),
            title: format!("{proc_name} #{id}"),
            bounds: Rect {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720,
            },
            z_order: z,
            is_minimized: false,
            is_self: false,
        }
    }

    #[test]
    fn whitelist_is_fail_closed() {
        let mut cfg = AppConfig::default();
        cfg.mode = VisibilityMode::Whitelist;
        cfg.whitelist_processes.insert("chrome.exe".into());

        let windows = vec![
            win(1, "Antigravity.exe", 0),
            win(2, "chrome.exe", 1),
            win(3, "claude.exe", 2),
        ];

        let res = WindowFilter::partition(&windows, &cfg, None);
        assert_eq!(res.visible_back_to_front.len(), 1);
        assert_eq!(res.visible_back_to_front[0].id, 2);
        assert_eq!(res.hidden_front_to_back.len(), 2);
    }

    #[test]
    fn blacklist_hides_selected_only() {
        let mut cfg = AppConfig::default();
        cfg.mode = VisibilityMode::Blacklist;

        let windows = vec![
            win(1, "Antigravity.exe", 0),
            win(2, "chrome.exe", 1),
            win(3, "notepad.exe", 2),
        ];

        let res = WindowFilter::partition(&windows, &cfg, None);
        assert_eq!(res.visible_back_to_front.len(), 2);
        // Back-to-front painter's order: notepad (z=2) first, then chrome (z=1)
        assert_eq!(res.visible_back_to_front[0].id, 3);
        assert_eq!(res.visible_back_to_front[1].id, 2);
        assert_eq!(res.hidden_front_to_back.len(), 1);
        assert_eq!(res.hidden_front_to_back[0].id, 1);
    }

    #[test]
    fn hidden_cycler_is_deterministic_across_z_order_changes() {
        let mut cycler = HiddenWindowCycler::default();
        let hidden = vec![win(30, "claude.exe", 0), win(10, "antigravity.exe", 1), win(20, "code.exe", 2)];

        assert_eq!(cycler.cycle(&hidden, None, true), Some(10));
        assert_eq!(cycler.cycle(&hidden, Some(10), true), Some(20));
        assert_eq!(cycler.cycle(&hidden, Some(20), true), Some(30));
        assert_eq!(cycler.cycle(&hidden, Some(30), true), Some(10));
        assert_eq!(cycler.cycle(&hidden, Some(10), false), Some(30));
    }
}
