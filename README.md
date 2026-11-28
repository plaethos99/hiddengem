# HiddenGem — Selective Screen-Sharing Presenter

A clean, OS-native selective screen-sharing app for live client troubleshooting sessions (Google Meet, Zoom, Teams, etc.). Keep assistants (Antigravity, Claude Code), editors, terminals, and private notes open on your screen while sharing only the apps you approve.

## Features
- **Fail-Closed Whitelist & Blacklist Modes:** Show *only* approved apps/windows (Whitelist), or show your desktop *except* hidden apps (Blacklist).
- **OS-Native Capture (No DLL Injection, No Admin, No Disabling SIP):**
  - **Windows:** `Windows.Graphics.Capture` (WGC) per-window capture + Direct3D11 Z-order compositor into a single native Presenter Window.
  - **macOS:** `ScreenCaptureKit` (`SCContentFilter`) + Metal Presenter Window.
- **Smart Mouse Cursor (4 Modes):**
  - **Smart Freeze (Default):** Shows live cursor over visible apps, freezes it at the last visible position when you move over hidden apps.
  - **Smart Hide:** Shows live cursor over visible apps, hides it over hidden apps.
  - **Always Show** / **Always Hide**.
- **Taskbar Privacy:**
  - Floating Control Bar runs hidden from the taskbar (summon/hide via `Ctrl+Shift+B`).
  - Optional Windows `ITaskbarList` hiding removes hidden apps from the taskbar while hidden and restores them automatically on unhide or exit.
- **Presenter Window & Full-Screen Stage Mode:** Share the Presenter Window on a single monitor, or snap it borderless full-screen onto a 2nd monitor so you can use "Share Entire Screen".

## Global Hotkeys
| Shortcut | Action |
| :--- | :--- |
| `Ctrl+Shift+H` | Toggle hide/unhide for the currently active window |
| `Ctrl+Shift+U` | Unhide all hidden apps & restore taskbar buttons |
| `Ctrl+Alt+Right` | Cycle to next hidden app (brings it to focus locally) |
| `Ctrl+Alt+Left` | Cycle to previous hidden app |
| `Ctrl+Shift+M` | Cycle cursor mode (Smart Freeze → Smart Hide → Always Show → Always Hide) |
| `Ctrl+Alt+M` | Quick toggle: Force Show / Unhide mouse cursor |
| `Ctrl+Shift+F` | Freeze / Unfreeze Presenter frame (panic button) |
| `Ctrl+Shift+B` | Show / Hide the floating Control Bar |
| `Ctrl+Shift+W` | Switch between Whitelist and Blacklist modes |

## Downloads
Prebuilt portable **Windows `.exe`** and **macOS `.app`** artifacts are built automatically in **GitHub Actions** on every push to `main`.
