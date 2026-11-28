const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { getCurrentWindow, LogicalSize } = window.__TAURI__.window;

const currentWindow = getCurrentWindow();

let state = null;
let activeDrawer = null; // null | "apps" | "settings"
let toastTimer = null;

const el = {
  btnMode: document.getElementById("btn-mode"),
  btnApps: document.getElementById("btn-apps"),
  counts: document.getElementById("counts"),
  btnCursor: document.getElementById("btn-cursor"),
  btnFreeze: document.getElementById("btn-freeze"),
  btnSettings: document.getElementById("btn-settings"),
  btnHideBar: document.getElementById("btn-hide-bar"),
  toast: document.getElementById("toast"),
  drawerApps: document.getElementById("drawer-apps"),
  drawerSettings: document.getElementById("drawer-settings"),
  searchInput: document.getElementById("search-input"),
  modeHint: document.getElementById("mode-hint"),
  windowList: document.getElementById("window-list"),
  btnPrevHidden: document.getElementById("btn-prev-hidden"),
  btnNextHidden: document.getElementById("btn-next-hidden"),
  btnUnhideAll: document.getElementById("btn-unhide-all"),
  selectTargetMonitor: document.getElementById("select-target-monitor"),
  selectStageMonitor: document.getElementById("select-stage-monitor"),
  chkDesktop: document.getElementById("chk-desktop"),
  chkShowTaskbar: document.getElementById("chk-show-taskbar"),
  chkTaskbar: document.getElementById("chk-taskbar"),
  chkProtect: document.getElementById("chk-protect"),
  chkPresenter: document.getElementById("chk-presenter"),
  btnQuit: document.getElementById("btn-quit"),
};

const CURSOR_LABELS = {
  smart_freeze: "🖱 Smart Freeze",
  smart_hide: "🖱 Smart Hide",
  always_show: "🖱 Always Show",
  always_hide: "🖱 Always Hide",
};

const CURSOR_NEXT = {
  smart_freeze: "smart_hide",
  smart_hide: "always_show",
  always_show: "always_hide",
  always_hide: "smart_freeze",
};

async function resizeWindow() {
  const h = activeDrawer ? 480 : 58;
  try {
    await currentWindow.setSize(new LogicalSize(500, h));
  } catch (_) {}
}

function setDrawer(name) {
  activeDrawer = activeDrawer === name ? null : name;
  el.drawerApps.classList.toggle("hidden", activeDrawer !== "apps");
  el.drawerSettings.classList.toggle("hidden", activeDrawer !== "settings");
  resizeWindow();
}

function showToast(msg) {
  if (!msg) return;
  el.toast.textContent = msg;
  el.toast.classList.remove("hidden");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.toast.classList.add("hidden"), 2000);
}

function render(snapshot) {
  state = snapshot;
  const cfg = snapshot.config;

  // Mode button
  const isWhitelist = cfg.mode === "whitelist";
  el.btnMode.textContent = isWhitelist ? "Whitelist" : "Blacklist";
  el.btnMode.classList.toggle("mode-whitelist", isWhitelist);
  el.btnMode.classList.toggle("mode-blacklist", !isWhitelist);
  el.modeHint.textContent = isWhitelist
    ? "Whitelist (Fail-Closed): Click windows to ALLOW clients to see them."
    : "Blacklist: Clients see all windows EXCEPT the ones marked Hidden.";

  // Counts
  el.counts.textContent = `${snapshot.visible_count}/${snapshot.windows.length}`;

  // Cursor button
  el.btnCursor.textContent = CURSOR_LABELS[cfg.cursor_mode] || "🖱 Smart";

  // Freeze button
  el.btnFreeze.textContent = cfg.frozen ? "▶" : "⏸";
  el.btnFreeze.classList.toggle("frozen", cfg.frozen);

  // Settings checkboxes
  el.chkDesktop.checked = cfg.show_desktop;
  el.chkShowTaskbar.checked = cfg.show_taskbar;
  el.chkTaskbar.checked = cfg.hide_hidden_from_taskbar;
  el.chkProtect.checked = cfg.protect_control_bar;
  el.chkPresenter.checked = snapshot.presenter_visible;

  // Window list
  const q = el.searchInput.value.trim().toLowerCase();
  el.windowList.innerHTML = "";
  for (const w of snapshot.windows) {
    if (
      q &&
      !w.title.toLowerCase().includes(q) &&
      !w.process_name.toLowerCase().includes(q)
    ) {
      continue;
    }
    const row = document.createElement("div");
    row.className = `win-row ${w.is_visible ? "visible" : ""}`;
    row.innerHTML = `
      <div class="win-info">
        <div class="win-title">${escapeHtml(w.title)}</div>
        <div class="win-proc">${escapeHtml(w.process_name)}${w.is_minimized ? " (minimized)" : ""}</div>
      </div>
      <span class="win-status ${w.is_visible ? "shown" : "hidden-tag"}">
        ${w.is_visible ? "SHOWN" : "HIDDEN"}
      </span>
    `;
    row.addEventListener("click", async () => {
      const next = await invoke("toggle_window_visibility", { windowId: w.id });
      render(next);
    });
    el.windowList.appendChild(row);
  }

  // Monitor selectors
  populateMonitorSelect(
    el.selectTargetMonitor,
    snapshot.monitors,
    cfg.target_monitor_id,
    "Primary Monitor (Auto)"
  );
  populateMonitorSelect(
    el.selectStageMonitor,
    snapshot.monitors,
    cfg.stage_monitor_id,
    "Windowed Presenter (Single Monitor)"
  );
}

function populateMonitorSelect(selectEl, monitors, selectedId, defaultLabel) {
  const prev = selectEl.dataset.sig || "";
  const sig = JSON.stringify([monitors.map((m) => [m.id, m.name]), selectedId]);
  if (prev === sig) return;
  selectEl.dataset.sig = sig;

  selectEl.innerHTML = "";
  const opt0 = document.createElement("option");
  opt0.value = "";
  opt0.textContent = defaultLabel;
  selectEl.appendChild(opt0);

  for (const m of monitors) {
    const opt = document.createElement("option");
    opt.value = String(m.id);
    opt.textContent = m.name;
    if (selectedId === m.id) opt.selected = true;
    selectEl.appendChild(opt);
  }
}

function escapeHtml(str) {
  return str
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
}

// Button handlers
el.btnMode.addEventListener("click", async () => {
  if (!state) return;
  const nextMode = state.config.mode === "whitelist" ? "blacklist" : "whitelist";
  render(await invoke("set_mode", { mode: nextMode }));
});

el.btnApps.addEventListener("click", () => setDrawer("apps"));
el.btnSettings.addEventListener("click", () => setDrawer("settings"));

el.btnCursor.addEventListener("click", async () => {
  if (!state) return;
  const next = CURSOR_NEXT[state.config.cursor_mode] || "smart_freeze";
  render(await invoke("set_cursor_mode", { cursorMode: next }));
});

el.btnFreeze.addEventListener("click", async () => {
  render(await invoke("toggle_freeze"));
});

el.btnHideBar.addEventListener("click", async () => {
  await currentWindow.hide();
});

el.btnPrevHidden.addEventListener("click", () => invoke("cycle_hidden", { forward: false }));
el.btnNextHidden.addEventListener("click", () => invoke("cycle_hidden", { forward: true }));
el.btnUnhideAll.addEventListener("click", async () => {
  render(await invoke("unhide_all"));
});

el.searchInput.addEventListener("input", () => {
  if (state) render(state);
});

el.selectTargetMonitor.addEventListener("change", async () => {
  const val = el.selectTargetMonitor.value ? Number(el.selectTargetMonitor.value) : null;
  render(await invoke("set_target_monitor", { monitorId: val }));
});

el.selectStageMonitor.addEventListener("change", async () => {
  const val = el.selectStageMonitor.value ? Number(el.selectStageMonitor.value) : null;
  render(await invoke("set_stage_monitor", { monitorId: val }));
});

el.chkDesktop.addEventListener("change", async () => {
  render(await invoke("set_show_desktop", { enabled: el.chkDesktop.checked }));
});

el.chkShowTaskbar.addEventListener("change", async () => {
  render(await invoke("set_show_taskbar", { enabled: el.chkShowTaskbar.checked }));
});

el.chkTaskbar.addEventListener("change", async () => {
  render(await invoke("set_hide_from_taskbar", { enabled: el.chkTaskbar.checked }));
});

el.chkProtect.addEventListener("change", async () => {
  render(await invoke("set_protect_control_bar", { enabled: el.chkProtect.checked }));
});

el.chkPresenter.addEventListener("change", async () => {
  await invoke("set_presenter_visible", { visible: el.chkPresenter.checked });
});

el.btnQuit.addEventListener("click", () => invoke("quit_app"));

// Listen to live backend events (from hotkeys)
listen("state-updated", (event) => {
  const snap = event.payload;
  render(snap);
  if (snap.last_toast) showToast(snap.last_toast);
});

// Initial load + gentle 1s refresh while drawer is open
async function refresh() {
  try {
    const snap = await invoke("get_snapshot");
    render(snap);
  } catch (_) {}
}

refresh();
setInterval(() => {
  if (activeDrawer === "apps") refresh();
}, 1000);
