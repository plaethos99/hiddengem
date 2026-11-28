#[cfg(windows)]
mod compositor;
#[cfg(windows)]
mod enumerate;
#[cfg(windows)]
mod presenter;
#[cfg(windows)]
mod taskbar;
#[cfg(windows)]
mod wgc;

#[cfg(windows)]
mod backend {
    use crate::compositor::D3D11Compositor;
    use crate::enumerate::{
        enumerate_monitors_win, enumerate_windows_win, find_desktop_window_win,
        find_taskbar_window_win, focus_window_win, foreground_window_win, sample_cursor_win,
    };
    use crate::presenter::PresenterWindow;
    use crate::taskbar::TaskbarManager;
    use crate::wgc::WgcSessionPool;
    use hiddengem_core::{CaptureBackend, CursorSample, MonitorInfo, Point, WindowInfo};
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    pub struct WindowsBackend {
        presenter: PresenterWindow,
        compositor: D3D11Compositor,
        wgc_pool: WgcSessionPool,
        taskbar: TaskbarManager,
        self_pid: u32,
        last_stage_monitor: Option<u64>,
    }

    impl WindowsBackend {
        pub fn new() -> Result<Self, String> {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            let self_pid = std::process::id();
            let presenter = PresenterWindow::new("Display Presenter", 1280, 720)?;
            let compositor = D3D11Compositor::new(presenter.hwnd(), 1280, 720)?;
            let wgc_pool = WgcSessionPool::new(compositor.device(), compositor.context())?;
            let taskbar = TaskbarManager::new();

            Ok(Self {
                presenter,
                compositor,
                wgc_pool,
                taskbar,
                self_pid,
                last_stage_monitor: None,
            })
        }
    }

    impl CaptureBackend for WindowsBackend {
        fn enumerate_windows(&self) -> Vec<WindowInfo> {
            enumerate_windows_win(self.self_pid, Some(self.presenter.hwnd_u64()))
        }

        fn enumerate_monitors(&self) -> Vec<MonitorInfo> {
            enumerate_monitors_win()
        }

        fn foreground_window(&self) -> Option<u64> {
            foreground_window_win()
        }

        fn focus_window(&self, window_id: u64) -> bool {
            focus_window_win(window_id)
        }

        fn sample_cursor(&self) -> CursorSample {
            sample_cursor_win()
        }

        fn sync_taskbar_hidden(&mut self, hidden_window_ids: &[u64], enabled: bool) {
            self.taskbar.sync_hidden(hidden_window_ids, enabled);
        }

        fn restore_all_taskbar_tabs(&mut self) {
            self.taskbar.restore_all();
        }

        fn set_stage_monitor(&mut self, stage_monitor: Option<MonitorInfo>) {
            let new_id = stage_monitor.as_ref().map(|m| m.id);
            if new_id != self.last_stage_monitor {
                self.last_stage_monitor = new_id;
                self.presenter.set_stage_monitor(stage_monitor.as_ref());
            }
        }

        fn set_presenter_visible(&mut self, visible: bool) {
            self.presenter.set_visible(visible);
        }

        fn render_frame(
            &mut self,
            target_monitor: &MonitorInfo,
            visible_windows_back_to_front: &[WindowInfo],
            cursor_render: Option<Point>,
            backdrop_rgb: [f32; 3],
            frozen: bool,
            show_desktop: bool,
            show_taskbar: bool,
        ) {
            self.presenter.pump_messages();

            if let Some((w, h)) = self.presenter.take_pending_resize() {
                let _ = self.compositor.resize(w, h);
            }

            if frozen {
                self.compositor.present_existing();
                return;
            }

            let desktop_win = if show_desktop {
                find_desktop_window_win()
            } else {
                None
            };
            let taskbar_win = if show_taskbar {
                find_taskbar_window_win()
            } else {
                None
            };

            let mut active_ids: Vec<u64> = Vec::with_capacity(visible_windows_back_to_front.len() + 2);
            if let Some((id, _)) = desktop_win {
                active_ids.push(id);
            }
            for w in visible_windows_back_to_front {
                active_ids.push(w.id);
            }
            if let Some((id, _)) = taskbar_win {
                active_ids.push(id);
            }

            self.wgc_pool.sync_sessions(&active_ids);
            self.wgc_pool.poll_frames();

            self.compositor.begin_frame(backdrop_rgb);

            // 1. Desktop wallpaper + desktop icons (bottom-most layer)
            if let Some((desk_id, desk_bounds)) = desktop_win {
                if let Some(srv) = self.wgc_pool.get_srv(desk_id) {
                    self.compositor
                        .draw_window_texture(srv, &desk_bounds, &target_monitor.bounds);
                }
            }

            // 2. Allowed application windows in back-to-front Z-order
            for win in visible_windows_back_to_front {
                if let Some(srv) = self.wgc_pool.get_srv(win.id) {
                    self.compositor
                        .draw_window_texture(srv, &win.bounds, &target_monitor.bounds);
                }
            }

            // 3. Optional Windows Taskbar layer
            if let Some((tb_id, tb_bounds)) = taskbar_win {
                if let Some(srv) = self.wgc_pool.get_srv(tb_id) {
                    self.compositor
                        .draw_window_texture(srv, &tb_bounds, &target_monitor.bounds);
                }
            }

            // 4. Smart cursor overlay
            if let Some(cursor_pos) = cursor_render {
                self.compositor
                    .draw_cursor(cursor_pos, &target_monitor.bounds);
            }

            self.compositor.end_frame();
        }

        fn presenter_window_id(&self) -> Option<u64> {
            Some(self.presenter.hwnd_u64())
        }
    }

    impl Drop for WindowsBackend {
        fn drop(&mut self) {
            self.taskbar.restore_all();
        }
    }
}

#[cfg(windows)]
pub use backend::WindowsBackend;
