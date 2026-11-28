use crate::config::{AppConfig, CursorMode};
use crate::filter::WindowFilter;
use crate::platform::{CursorSample, Point, WindowInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorRenderState {
    /// Do not render the cursor on the Presenter surface.
    Hidden,
    /// Render the cursor at this screen coordinate (either live or frozen).
    At(Point),
}

#[derive(Debug, Default)]
pub struct SmartCursorEngine {
    last_visible_pos: Option<Point>,
}

impl SmartCursorEngine {
    /// Determine where (and whether) the cursor should be rendered on the Presenter surface.
    ///
    /// `all_windows_front_to_back`: all top-level visible non-minimized windows ordered front-to-back.
    pub fn resolve(
        &mut self,
        sample: CursorSample,
        all_windows_front_to_back: &[WindowInfo],
        config: &AppConfig,
    ) -> CursorRenderState {
        if !sample.visible {
            return CursorRenderState::Hidden;
        }

        match config.cursor_mode {
            CursorMode::AlwaysHide => CursorRenderState::Hidden,
            CursorMode::AlwaysShow => {
                self.last_visible_pos = Some(sample.position);
                CursorRenderState::At(sample.position)
            }
            CursorMode::SmartFreeze | CursorMode::SmartHide => {
                let over_allowed = Self::is_cursor_over_visible_area(
                    sample.position,
                    all_windows_front_to_back,
                    config,
                );

                if over_allowed {
                    self.last_visible_pos = Some(sample.position);
                    CursorRenderState::At(sample.position)
                } else if config.cursor_mode == CursorMode::SmartFreeze {
                    match self.last_visible_pos {
                        Some(frozen_pos) => CursorRenderState::At(frozen_pos),
                        None => CursorRenderState::Hidden,
                    }
                } else {
                    CursorRenderState::Hidden
                }
            }
        }
    }

    /// Hit-test the cursor against the topmost non-self window under `pos`.
    /// - If topmost window under cursor is HIDDEN -> returns false.
    /// - If topmost window under cursor is VISIBLE -> returns true.
    /// - If cursor is over bare desktop (no window) -> allowed in Blacklist mode, hidden in Whitelist mode.
    fn is_cursor_over_visible_area(
        pos: Point,
        all_windows_front_to_back: &[WindowInfo],
        config: &AppConfig,
    ) -> bool {
        for w in all_windows_front_to_back {
            if w.is_self || w.is_minimized {
                continue;
            }
            if w.bounds.contains(pos) {
                return WindowFilter::is_window_visible(w, config);
            }
        }

        // Bare desktop (no window under cursor): show cursor if desktop is visible or in Blacklist mode
        config.show_desktop || matches!(config.mode, crate::config::VisibilityMode::Blacklist)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::VisibilityMode;
    use crate::platform::Rect;

    fn win(id: u64, proc_name: &str, z: usize, rect: Rect) -> WindowInfo {
        WindowInfo {
            id,
            pid: id as u32,
            process_name: proc_name.to_string(),
            title: proc_name.to_string(),
            bounds: rect,
            z_order: z,
            is_minimized: false,
            is_self: false,
        }
    }

    #[test]
    fn smart_freeze_holds_last_visible_position_over_hidden_app() {
        let mut cfg = AppConfig::default();
        cfg.mode = VisibilityMode::Whitelist;
        cfg.cursor_mode = CursorMode::SmartFreeze;
        cfg.whitelist_processes.insert("chrome.exe".into());

        let windows = vec![
            // Hidden Antigravity floating on top-right
            win(1, "antigravity.exe", 0, Rect { left: 800, top: 0, right: 1600, bottom: 900 }),
            // Allowed Chrome covering full screen underneath
            win(2, "chrome.exe", 1, Rect { left: 0, top: 0, right: 1920, bottom: 1080 }),
        ];

        let mut engine = SmartCursorEngine::default();

        // Cursor over visible Chrome region (left side)
        let r1 = engine.resolve(
            CursorSample { position: Point { x: 300, y: 400 }, visible: true },
            &windows,
            &cfg,
        );
        assert_eq!(r1, CursorRenderState::At(Point { x: 300, y: 400 }));

        // Cursor moves over hidden Antigravity window -> freezes at (300, 400)
        let r2 = engine.resolve(
            CursorSample { position: Point { x: 1000, y: 400 }, visible: true },
            &windows,
            &cfg,
        );
        assert_eq!(r2, CursorRenderState::At(Point { x: 300, y: 400 }));

        // Switch to SmartHide -> disappears completely over hidden window
        cfg.cursor_mode = CursorMode::SmartHide;
        let r3 = engine.resolve(
            CursorSample { position: Point { x: 1000, y: 400 }, visible: true },
            &windows,
            &cfg,
        );
        assert_eq!(r3, CursorRenderState::Hidden);
    }
}
