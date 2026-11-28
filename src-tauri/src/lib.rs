use hiddengem_core::{
    AppConfig, CaptureBackend, CursorMode, CursorRenderState, HiddenWindowCycler, MonitorInfo,
    SmartCursorEngine, VisibilityMode, WindowFilter, WindowInfo,
};
use serde::Serialize;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[derive(Debug, Clone, Serialize)]
pub struct UiWindowItem {
    pub id: u64,
    pub pid: u32,
    pub process_name: String,
    pub title: String,
    pub is_visible: bool,
    pub is_minimized: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppSnapshot {
    pub config: AppConfig,
    pub windows: Vec<UiWindowItem>,
    pub monitors: Vec<MonitorInfo>,
    pub visible_count: usize,
    pub hidden_count: usize,
    pub presenter_visible: bool,
    pub last_toast: Option<String>,
}

enum EngineCommand {
    ToggleActiveWindow,
    UnhideAll,
    CycleHidden { forward: bool },
    CycleCursorMode,
    ToggleForceShowCursor,
    ToggleFreeze,
    ToggleMode,
    SetPresenterVisible(bool),
    ApplyStageMonitor,
    Shutdown,
}

struct SharedState {
    config: AppConfig,
    windows: Vec<WindowInfo>,
    monitors: Vec<MonitorInfo>,
    visible_count: usize,
    hidden_count: usize,
    presenter_visible: bool,
    last_toast: Option<String>,
}

struct ManagedApp {
    shared: Arc<Mutex<SharedState>>,
    tx: mpsc::Sender<EngineCommand>,
}

impl SharedState {
    fn snapshot(&self) -> AppSnapshot {
        let windows = self
            .windows
            .iter()
            .filter(|w| !w.is_self)
            .map(|w| UiWindowItem {
                id: w.id,
                pid: w.pid,
                process_name: w.process_name.clone(),
                title: w.title.clone(),
                is_visible: WindowFilter::is_window_visible(w, &self.config),
                is_minimized: w.is_minimized,
            })
            .collect();

        AppSnapshot {
            config: self.config.clone(),
            windows,
            monitors: self.monitors.clone(),
            visible_count: self.visible_count,
            hidden_count: self.hidden_count,
            presenter_visible: self.presenter_visible,
            last_toast: self.last_toast.clone(),
        }
    }
}

fn create_platform_backend() -> Result<Box<dyn CaptureBackend>, String> {
    #[cfg(windows)]
    {
        return Ok(Box::new(hiddengem_capture_win::WindowsBackend::new()?));
    }
    #[cfg(target_os = "macos")]
    {
        return Ok(Box::new(hiddengem_capture_mac::MacBackend::new()?));
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Err("Unsupported platform".to_string())
    }
}

fn spawn_capture_engine(
    app_handle: AppHandle,
    shared: Arc<Mutex<SharedState>>,
    rx: mpsc::Receiver<EngineCommand>,
) {
    std::thread::spawn(move || {
        let mut backend = match create_platform_backend() {
            Ok(b) => b,
            Err(err) => {
                eprintln!("HiddenGem capture backend init failed: {err}");
                return;
            }
        };

        let mut cursor_engine = SmartCursorEngine::default();
        let mut hidden_cycler = HiddenWindowCycler::default();
        let mut last_enum = Instant::now() - Duration::from_secs(1);
        let mut cached_windows: Vec<WindowInfo> = Vec::new();
        let mut cached_monitors: Vec<MonitorInfo> = backend.enumerate_monitors();

        loop {
            let frame_start = Instant::now();
            let mut should_emit = false;

            while let Ok(cmd) = rx.try_recv() {
                match cmd {
                    EngineCommand::Shutdown => {
                        backend.restore_all_taskbar_tabs();
                        return;
                    }
                    EngineCommand::ToggleActiveWindow => {
                        cached_windows = backend.enumerate_windows();
                        if let Some(fg) = backend.foreground_window() {
                            if let Some(win) = cached_windows.iter().find(|w| w.id == fg && !w.is_self) {
                                let mut guard = shared.lock().unwrap();
                                let now_hidden = WindowFilter::toggle_window(win, &mut guard.config);
                                guard.last_toast = Some(if now_hidden {
                                    format!("Hidden: {}", win.process_name)
                                } else {
                                    format!("Visible: {}", win.process_name)
                                });
                                should_emit = true;
                            }
                        }
                    }
                    EngineCommand::UnhideAll => {
                        cached_windows = backend.enumerate_windows();
                        let mut guard = shared.lock().unwrap();
                        WindowFilter::unhide_all(&mut guard.config, &cached_windows);
                        backend.restore_all_taskbar_tabs();
                        guard.last_toast = Some("All apps unhidden".into());
                        should_emit = true;
                    }
                    EngineCommand::CycleHidden { forward } => {
                        cached_windows = backend.enumerate_windows();
                        let cfg = shared.lock().unwrap().config.clone();
                        let part = WindowFilter::partition(&cached_windows, &cfg, None);
                        let fg = backend.foreground_window();
                        if let Some(next_id) =
                            hidden_cycler.cycle(&part.hidden_front_to_back, fg, forward)
                        {
                            backend.focus_window(next_id);
                            if let Some(w) = part.hidden_front_to_back.iter().find(|w| w.id == next_id) {
                                let mut guard = shared.lock().unwrap();
                                guard.last_toast = Some(format!("Switched hidden: {}", w.process_name));
                                should_emit = true;
                            }
                        }
                    }
                    EngineCommand::CycleCursorMode => {
                        let mut guard = shared.lock().unwrap();
                        guard.config.cursor_mode = guard.config.cursor_mode.next();
                        guard.last_toast = Some(format!("Cursor: {}", guard.config.cursor_mode.label()));
                        should_emit = true;
                    }
                    EngineCommand::ToggleForceShowCursor => {
                        let mut guard = shared.lock().unwrap();
                        if guard.config.cursor_mode == CursorMode::AlwaysShow {
                            guard.config.cursor_mode = guard.config.previous_cursor_mode;
                        } else {
                            guard.config.previous_cursor_mode = guard.config.cursor_mode;
                            guard.config.cursor_mode = CursorMode::AlwaysShow;
                        }
                        guard.last_toast = Some(format!("Cursor: {}", guard.config.cursor_mode.label()));
                        should_emit = true;
                    }
                    EngineCommand::ToggleFreeze => {
                        let mut guard = shared.lock().unwrap();
                        guard.config.frozen = !guard.config.frozen;
                        guard.last_toast = Some(if guard.config.frozen {
                            "Presenter FROZEN".into()
                        } else {
                            "Presenter LIVE".into()
                        });
                        should_emit = true;
                    }
                    EngineCommand::ToggleMode => {
                        let mut guard = shared.lock().unwrap();
                        guard.config.mode = match guard.config.mode {
                            VisibilityMode::Whitelist => VisibilityMode::Blacklist,
                            VisibilityMode::Blacklist => VisibilityMode::Whitelist,
                        };
                        guard.last_toast = Some(format!("Mode: {:?}", guard.config.mode));
                        should_emit = true;
                    }
                    EngineCommand::SetPresenterVisible(vis) => {
                        backend.set_presenter_visible(vis);
                        let mut guard = shared.lock().unwrap();
                        guard.presenter_visible = vis;
                        should_emit = true;
                    }
                    EngineCommand::ApplyStageMonitor => {
                        let stage_id = shared.lock().unwrap().config.stage_monitor_id;
                        let stage_mon = stage_id
                            .and_then(|id| cached_monitors.iter().find(|m| m.id == id).cloned());
                        backend.set_stage_monitor(stage_mon);
                    }
                }
            }

            // Refresh OS window list & monitors every ~180ms
            if last_enum.elapsed() >= Duration::from_millis(180) {
                cached_windows = backend.enumerate_windows();
                cached_monitors = backend.enumerate_monitors();
                last_enum = Instant::now();
            }

            let cfg = shared.lock().unwrap().config.clone();

            let target_monitor = cfg
                .target_monitor_id
                .and_then(|id| cached_monitors.iter().find(|m| m.id == id).cloned())
                .or_else(|| cached_monitors.iter().find(|m| m.is_primary).cloned())
                .or_else(|| cached_monitors.first().cloned());

            if let Some(ref target_mon) = target_monitor {
                let partitioned =
                    WindowFilter::partition(&cached_windows, &cfg, Some(target_mon));

                let hidden_ids: Vec<u64> =
                    partitioned.hidden_front_to_back.iter().map(|w| w.id).collect();
                backend.sync_taskbar_hidden(&hidden_ids, cfg.hide_hidden_from_taskbar);

                let cursor_sample = backend.sample_cursor();
                let cursor_render =
                    match cursor_engine.resolve(cursor_sample, &cached_windows, &cfg) {
                        CursorRenderState::At(pt) => Some(pt),
                        CursorRenderState::Hidden => None,
                    };

                backend.render_frame(
                    target_mon,
                    &partitioned.visible_back_to_front,
                    cursor_render,
                    cfg.backdrop_rgb,
                    cfg.frozen,
                    cfg.show_desktop,
                    cfg.show_taskbar,
                );

                let mut guard = shared.lock().unwrap();
                guard.windows = cached_windows.clone();
                guard.monitors = cached_monitors.clone();
                guard.visible_count = partitioned.visible_back_to_front.len();
                guard.hidden_count = partitioned.hidden_front_to_back.len();
            }

            if should_emit {
                let snap = shared.lock().unwrap().snapshot();
                let _ = app_handle.emit("state-updated", snap);
            }

            let elapsed = frame_start.elapsed();
            if elapsed < Duration::from_millis(16) {
                std::thread::sleep(Duration::from_millis(16) - elapsed);
            }
        }
    });
}

#[tauri::command]
fn get_snapshot(state: State<'_, ManagedApp>) -> AppSnapshot {
    state.shared.lock().unwrap().snapshot()
}

#[tauri::command]
fn set_mode(mode: VisibilityMode, state: State<'_, ManagedApp>) -> AppSnapshot {
    let mut guard = state.shared.lock().unwrap();
    guard.config.mode = mode;
    guard.snapshot()
}

#[tauri::command]
fn set_cursor_mode(cursor_mode: CursorMode, state: State<'_, ManagedApp>) -> AppSnapshot {
    let mut guard = state.shared.lock().unwrap();
    guard.config.cursor_mode = cursor_mode;
    guard.snapshot()
}

#[tauri::command]
fn toggle_freeze(state: State<'_, ManagedApp>) -> AppSnapshot {
    let mut guard = state.shared.lock().unwrap();
    guard.config.frozen = !guard.config.frozen;
    guard.snapshot()
}

#[tauri::command]
fn toggle_window_visibility(window_id: u64, state: State<'_, ManagedApp>) -> AppSnapshot {
    let mut guard = state.shared.lock().unwrap();
    if let Some(win) = guard.windows.iter().find(|w| w.id == window_id).cloned() {
        WindowFilter::toggle_window(&win, &mut guard.config);
    }
    guard.snapshot()
}

#[tauri::command]
fn toggle_process_visibility(process_name: String, state: State<'_, ManagedApp>) -> AppSnapshot {
    let norm = WindowFilter::normalize_proc(&process_name);
    let mut guard = state.shared.lock().unwrap();
    match guard.config.mode {
        VisibilityMode::Whitelist => {
            if !guard.config.whitelist_processes.remove(&norm) {
                guard.config.whitelist_processes.insert(norm);
            }
        }
        VisibilityMode::Blacklist => {
            if !guard.config.blacklist_processes.remove(&norm) {
                guard.config.blacklist_processes.insert(norm);
            }
        }
    }
    guard.snapshot()
}

#[tauri::command]
fn unhide_all(state: State<'_, ManagedApp>) -> AppSnapshot {
    let _ = state.tx.send(EngineCommand::UnhideAll);
    state.shared.lock().unwrap().snapshot()
}

#[tauri::command]
fn cycle_hidden(forward: bool, state: State<'_, ManagedApp>) {
    let _ = state.tx.send(EngineCommand::CycleHidden { forward });
}

#[tauri::command]
fn set_target_monitor(monitor_id: Option<u64>, state: State<'_, ManagedApp>) -> AppSnapshot {
    let mut guard = state.shared.lock().unwrap();
    guard.config.target_monitor_id = monitor_id;
    guard.snapshot()
}

#[tauri::command]
fn set_stage_monitor(monitor_id: Option<u64>, state: State<'_, ManagedApp>) -> AppSnapshot {
    let snap = {
        let mut guard = state.shared.lock().unwrap();
        guard.config.stage_monitor_id = monitor_id;
        guard.snapshot()
    };
    let _ = state.tx.send(EngineCommand::ApplyStageMonitor);
    snap
}

#[tauri::command]
fn set_hide_from_taskbar(enabled: bool, state: State<'_, ManagedApp>) -> AppSnapshot {
    let mut guard = state.shared.lock().unwrap();
    guard.config.hide_hidden_from_taskbar = enabled;
    guard.snapshot()
}

#[tauri::command]
fn set_show_desktop(enabled: bool, state: State<'_, ManagedApp>) -> AppSnapshot {
    let mut guard = state.shared.lock().unwrap();
    guard.config.show_desktop = enabled;
    guard.snapshot()
}

#[tauri::command]
fn set_show_taskbar(enabled: bool, state: State<'_, ManagedApp>) -> AppSnapshot {
    let mut guard = state.shared.lock().unwrap();
    guard.config.show_taskbar = enabled;
    guard.snapshot()
}

#[tauri::command]
fn set_protect_control_bar(
    enabled: bool,
    app: AppHandle,
    state: State<'_, ManagedApp>,
) -> AppSnapshot {
    if let Some(win) = app.get_webview_window("control-bar") {
        let _ = win.set_content_protected(enabled);
    }
    let mut guard = state.shared.lock().unwrap();
    guard.config.protect_control_bar = enabled;
    guard.snapshot()
}

#[tauri::command]
fn set_presenter_visible(visible: bool, state: State<'_, ManagedApp>) {
    let _ = state.tx.send(EngineCommand::SetPresenterVisible(visible));
}

#[tauri::command]
fn quit_app(app: AppHandle, state: State<'_, ManagedApp>) {
    let _ = state.tx.send(EngineCommand::Shutdown);
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let shared = Arc::new(Mutex::new(SharedState {
        config: AppConfig::default(),
        windows: Vec::new(),
        monitors: Vec::new(),
        visible_count: 0,
        hidden_count: 0,
        presenter_visible: true,
        last_toast: None,
    }));

    let (tx, rx) = mpsc::channel::<EngineCommand>();

    let sc_hide_active = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyH);
    let sc_unhide_all = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyU);
    let sc_cycle_next = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::ArrowRight);
    let sc_cycle_prev = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::ArrowLeft);
    let sc_cursor_cycle = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyM);
    let sc_cursor_unhide = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyM);
    let sc_freeze = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyF);
    let sc_toggle_bar = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyB);
    let sc_toggle_mode = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyW);

    let tx_hotkeys = tx.clone();
    let tx_exit = tx.clone();

    let app = tauri::Builder::default()
        .manage(ManagedApp {
            shared: shared.clone(),
            tx: tx.clone(),
        })
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    if shortcut == &sc_hide_active {
                        let _ = tx_hotkeys.send(EngineCommand::ToggleActiveWindow);
                    } else if shortcut == &sc_unhide_all {
                        let _ = tx_hotkeys.send(EngineCommand::UnhideAll);
                    } else if shortcut == &sc_cycle_next {
                        let _ = tx_hotkeys.send(EngineCommand::CycleHidden { forward: true });
                    } else if shortcut == &sc_cycle_prev {
                        let _ = tx_hotkeys.send(EngineCommand::CycleHidden { forward: false });
                    } else if shortcut == &sc_cursor_cycle {
                        let _ = tx_hotkeys.send(EngineCommand::CycleCursorMode);
                    } else if shortcut == &sc_cursor_unhide {
                        let _ = tx_hotkeys.send(EngineCommand::ToggleForceShowCursor);
                    } else if shortcut == &sc_freeze {
                        let _ = tx_hotkeys.send(EngineCommand::ToggleFreeze);
                    } else if shortcut == &sc_toggle_mode {
                        let _ = tx_hotkeys.send(EngineCommand::ToggleMode);
                    } else if shortcut == &sc_toggle_bar {
                        if let Some(win) = app.get_webview_window("control-bar") {
                            if win.is_visible().unwrap_or(false) {
                                let _ = win.hide();
                            } else {
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                        }
                    }
                })
                .build(),
        )
        .setup(move |app| {
            // Hide Control Bar from capture & taskbar by default
            if let Some(win) = app.get_webview_window("control-bar") {
                let _ = win.set_skip_taskbar(true);
                let _ = win.set_content_protected(true);
            }

            let gs = app.global_shortcut();
            for sc in [
                sc_hide_active,
                sc_unhide_all,
                sc_cycle_next,
                sc_cycle_prev,
                sc_cursor_cycle,
                sc_cursor_unhide,
                sc_freeze,
                sc_toggle_bar,
                sc_toggle_mode,
            ] {
                let _ = gs.register(sc);
            }

            spawn_capture_engine(app.handle().clone(), shared.clone(), rx);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            set_mode,
            set_cursor_mode,
            toggle_freeze,
            toggle_window_visibility,
            toggle_process_visibility,
            unhide_all,
            cycle_hidden,
            set_target_monitor,
            set_stage_monitor,
            set_hide_from_taskbar,
            set_show_desktop,
            set_show_taskbar,
            set_protect_control_bar,
            set_presenter_visible,
            quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building HiddenGem application");

    app.run(move |_app_handle, event| {
        if matches!(event, RunEvent::Exit) {
            let _ = tx_exit.send(EngineCommand::Shutdown);
        }
    });
}
