<div align="center">

# silkpad

**macOS-grade Apple Magic Trackpad driver, continuous gesture engine & modern Wayland configurator for Linux.**

[![CI](https://github.com/ZGZ713912/silkpad/actions/workflows/ci.yml/badge.svg)](https://github.com/ZGZ713912/silkpad/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Rust](https://img.shields.io/badge/rust-1.80%2B-orange.svg)](https://www.rust-lang.org/)
[![Wayland / Hyprland](https://img.shields.io/badge/Wayland-Hyprland%201%3A1-00d2ff.svg)](adapters/hyprland/README.md)

*English* | [简体中文](README.zh-CN.md)

</div>

---

**silkpad** bypasses `libinput`'s hard-coded gesture thresholds and reads the raw Linux `evdev` multitouch Protocol B stream directly in Rust. It delivers **sub-millimeter zero-deadzone scrolling**, **high-damping macOS inertial coasting with lift-off spike rejection**, **sub-millisecond three-finger drag**, **true 1:1 follow-finger Hyprland workspace swipes**, and a **live visual configurator** embedded natively in [Quickshell (`illogical-impulse`)](adapters/quickshell-ii/README.md) as well as a standalone [Tauri + Svelte Studio](studio/).

> **Why another trackpad tool?**
> Tools like `fusuma`, `touchegg`, and `libinput-gestures` sit *above* `libinput`. By the time they see a gesture, `libinput` has already dropped the first 1.5–5 mm of movement, waited 80–180 ms to disambiguate fingers, and locked scroll axes for 100 ms. **silkpad** replaces that entire pipeline at the `evdev` layer — processing frames in **~5–12 µs (p50)** at native ~90 Hz Bluetooth report rate.

---

## Highlights

- **Zero-Deadzone Scroll + One-Euro Anti-Jitter** — Combines an adaptive One-Euro filter with a sign-cancelling micro-tremor noise gate (~0.28 mm breakout): rock-solid zero jitter when resting two fingers still, immediate butter-smooth motion when creeping slowly, and soft angular axis assist without 100 ms axis-lock stutter.
- **macOS High-Damping Inertia & Peel-Off Spike Rejection** — Uses a rolling 110 ms velocity window that discards capacitive fingertip peel-off frames (~22 ms before lift) and takes a spike-immune median launch speed, decaying with combined viscous exponential + Coulomb dry friction. Touching down stops coasting instantaneously.
- **macOS S-Curve Pointer Acceleration** — Pure monotonic velocity-gain curve for pixel-accurate micro-targeting and effortless cross-monitor flicks, plus click-jitter suppression and physical Clickfinger (`1F Left / 2F Right / 3F Middle`).
- **Sub-Millisecond Three-Finger Drag (with Drag Lock)** — macOS Accessibility-style three-finger drag with ~1.0 mm engagement and configurable reposition grace period (`320 ms` default) so you can lift and continue dragging across large monitors.
- **Continuous 1:1 Multi-Finger Gestures (3F / 4F / 5F)** — Coherence- and radial-ratio-based disambiguation separates parallel swipes from thumb-anchored 4F/5F pinches and spreads, with velocity-assisted flick commit, staggered-landing finger promotion, and post-gesture lift-off anti-bounce guard.
- **Dual Output Pipeline (Native Hyprland Plugin + `uinput` Fallback)** — Connects directly to Hyprland via [`libsilkpad_hyprland.so`](adapters/hyprland/README.md) for native `WL_POINTER_AXIS_SOURCE_FINGER` scrolling, `CUnifiedWorkspaceSwipeGesture` 1:1 cumulative workspace swiping, and Wayland `pointer-gestures` pinch-to-zoom; falls back seamlessly to `uinput` virtual pointer/keyboard + direct Hyprland IPC when unloaded.
- **Per-App Rules & Hot-Reload TOML Config** — Live active-window tracking (`activewindow>>`) enables app-specific gesture overrides (e.g., `firefox|zen|chromium` Back/Forward or tab switching), persisted atomically to `~/.config/silkpad/config.toml`.
- **Native Quickshell `ii` Settings + Standalone Studio** — Configure every physics curve and gesture visually with a live 1:1 Magic Trackpad contact canvas right inside `illogical-impulse` Settings (`Trackpad`), or inspect/replay recordings in `silkpad-studio`.

---

## Comparison

| Feature | `libinput` + `fusuma` / `touchegg` | **silkpad** |
| :--- | :---: | :---: |
| Scroll start deadzone | ~1.5 mm + 100 ms axis lock | **~0.28 mm** (One-Euro + soft axis assist) |
| Lift-off inertia spike rejection | No | **Yes** (tail-frame exclusion + median) |
| Stationary capacitive jitter filter | Fixed threshold | **Adaptive One-Euro + sign-cancelling gate** |
| Three-finger drag latency | High (libinput 80 ms + subprocess) | **< 1 ms** + macOS Drag Lock reposition grace |
| 1:1 follow-finger workspace swipe | Compositor-locked | **Any finger count** via native Hyprland plugin |
| 4F/5F thumb-anchored pinch vs swipe | Rigid / prone to misfire | **Radial-ratio + coherence disambiguation** |
| Live graphical configurator | Edit YAML manually | **Quickshell `ii` native UI + Live Pad Canvas** |
| Processing latency (MT1 BT) | ~10–80 ms | **~5–12 µs (p50)** |

---

## Architecture

```text
/dev/input/eventN (Magic Trackpad / MT Protocol B)
        │  EVIOCGRAB (auto-released by kernel on exit/crash)
        ▼
┌──────────────────────────────────────────────────────────────────────┐
│                         silkpadd (Rust Daemon)                       │
│  evdev MT-B + SYN_DROPPED resync ─▶ PalmFilter ─▶ One-Euro Pipeline  │
│  (Pointer S-curve · Scroll + Inertia · 3F Drag · Swipe/Pinch · Rules)│
└──────────────┬───────────────────────────────────────┬───────────────┘
               │                                       │
   $XDG_RUNTIME_DIR/silkpad-hypr.sock      $XDG_RUNTIME_DIR/silkpad.sock
        (Native Compositor Path)              (JSON-RPC 2.0, mode 0600)
               │                                       │
     ┌─────────┴──────────┐               ┌────────────┼────────────┐
     ▼                    ▼               ▼            ▼            ▼
Hyprland Plugin      uinput Fallback  Quickshell ii  silkpadctl  silkpad-studio
(libsilkpad_         (virtual pointer  (Trackpad     (CLI +       (Tauri 2 +
 hyprland.so)         & keyboard +      Settings +    JSON-RPC     Svelte 5
 1:1 WS / Pinch /     Hyprland IPC)     Live Canvas)  bridge)      Replay/Dev)
 Finger Scroll
```

### Workspace Layout

| Path | Responsibility |
| :--- | :--- |
| [`crates/silkpad-core`](crates/silkpad-core) | Pure, IO-free multitouch geometry, palm filter, macOS pointer curve, One-Euro scroll & high-damping inertia, continuous gesture state machine, JSONL recording/stats. Fully unit- and replay-tested. |
| [`crates/silkpad-input`](crates/silkpad-input) | `evdev` Protocol B state machine, `SYN_DROPPED` resync via `EVIOCGMTSLOTS`, `CLOCK_MONOTONIC` timestamps, Apple device profiles. |
| [`crates/silkpad-rules`](crates/silkpad-rules) | Atomic TOML config (`~/.config/silkpad/config.toml`), macOS defaults, per-app window-class rule matching. |
| [`crates/silkpad-output`](crates/silkpad-output) | `uinput` virtual pointer (hi-res wheels) & virtual keyboard (instant key combos), zero-fork Hyprland IPC + active window watcher, native plugin socket bridge. |
| [`crates/silkpad-proto`](crates/silkpad-proto) | Versioned JSON-RPC 2.0 wire protocol (`PROTOCOL_VERSION = 1`). |
| [`crates/silkpadd`](crates/silkpadd) | Low-latency daemon with Bluetooth sleep/reconnect recovery, 120 Hz inertia tick loop, and concurrent IPC server. |
| [`crates/silkpadctl`](crates/silkpadctl) | CLI (`list`, `watch`, `record`, `replay`, `stats`, `status`, `config`, `enable`, `reset-config`, `bridge`). |
| [`adapters/hyprland`](adapters/hyprland) | Native C++ Hyprland plugin (`libsilkpad_hyprland.so`) injecting directly into `CInputManager` and `CUnifiedWorkspaceSwipeGesture`. |
| [`adapters/quickshell-ii`](adapters/quickshell-ii) | Native Material 3 Trackpad settings page (`TrackpadConfig.qml`) & reactive service (`Silkpad.qml`) for `illogical-impulse`. |
| [`studio`](studio) | Standalone Tauri 2 + Svelte 5 recording inspector & visual debugger. |
| [`dist`](dist) | One-command installer (`install.sh`), `systemd --user` service, and `udev` `uaccess` rules. |

---

## Supported Hardware

| Device | USB / BT ID | Geometry | Status |
| :--- | :---: | :---: | :--- |
| **Apple Magic Trackpad 1** | `05ac:030e` | 132 × 112 mm (16 slots) | **Primary target — tested & calibrated on hardware** |
| **Apple Magic Trackpad 2** | `05ac:0265` | 160 × 114 mm | Built-in profile (Force Touch planned) |
| **Apple Magic Trackpad (USB-C)** | `05ac:0324` | 160 × 114 mm | Built-in profile (Force Touch planned) |
| **Generic Linux MT Touchpads** | Any | Auto-detected via `absinfo` | Supported (MT Protocol B, non-direct) |

---

## Quick Start

### Prerequisites

- **Rust** `1.80+` (`cargo`, `rustc`)
- **Linux input access**: either membership in the `input` group or install the scoped [`dist/70-silkpad.rules`](dist/70-silkpad.rules) `udev` rule
- *(Optional, recommended)* **Hyprland headers** (`pkg-config hyprland` + `g++`) for the native 1:1 Hyprland plugin
- *(Optional)* **Quickshell (`illogical-impulse`)** for the integrated desktop Trackpad Settings UI

### 1. Build & Install Everything

```bash
git clone https://github.com/ZGZ713912/silkpad.git
cd silkpad
./dist/install.sh
```

`dist/install.sh` builds release binaries (`silkpadd`, `silkpadctl`) into `~/.local/bin`, builds `libsilkpad_hyprland.so` into `~/.local/lib/silkpad` (when Hyprland headers are present), installs the `systemd --user` unit (`silkpad.service`), and copies the Quickshell `ii` frontend files if `~/.config/quickshell/ii` exists.

### 2. Start the Daemon & Load Native Hyprland Plugin

```bash
# Start silkpad daemon (and optionally enable on login)
systemctl --user enable --now silkpad.service

# Load native Hyprland 1:1 plugin (optional — falls back to uinput automatically if skipped)
hyprctl plugin load ~/.local/lib/silkpad/libsilkpad_hyprland.so

# Verify live connection & latency telemetry
silkpadctl status
```

To auto-load the Hyprland plugin on login, add to `~/.config/hypr/custom/execs.conf`:

```ini
exec-once = hyprctl plugin load ~/.local/lib/silkpad/libsilkpad_hyprland.so
```

> **Migrating from `fusuma` / `libinput-gestures`?**
> Once you verify `silkpad`, disable your old daemon to keep your session clean:
> `systemctl --user disable --now fusuma.service`

### 3. Open the Quickshell `ii` Trackpad Settings

See [`adapters/quickshell-ii/README.md`](adapters/quickshell-ii/README.md) to register `TrackpadConfig.qml` in `settings.qml` (1 entry), then open `ii` Settings → **Trackpad** for:
- Real-time 1:1 Magic Trackpad touch ellipse & motion trail preview
- **Point & Click** (tracking speed, macOS S-curve, tap-to-click, Clickfinger, 3-finger drag & Drag Lock, palm rejection)
- **Scroll & Zoom** (natural scroll, speed, soft axis assist, high-damping inertia τ, 2-finger pinch & Smart Zoom)
- **More Gestures** (macOS-style preset picker, custom Hyprland dispatchers, key combos, Quickshell IPC, shell commands, per-app class rules)
- **Feel & Tuning** (live physics sliders, backend switcher, real-time gesture recognition log)

---

## Default macOS Gesture Map

All gestures and actions are customizable live in the UI or `~/.config/silkpad/config.toml`:

| Gesture | Default Action |
| :--- | :--- |
| **1F Move / Tap / Click** | macOS S-curve pointer / Left Click |
| **2F Move** | Zero-deadzone smooth scroll + high-damping inertia (touch to stop) |
| **2F Tap / Click** | Right Click |
| **2F Double-Tap** | Smart Zoom (toggle Hyprland cursor zoom) |
| **2F Pinch / Spread** | Native Wayland Pinch-to-Zoom (`Ctrl +/-` fallback in `uinput` mode) |
| **3F Drag** | Instant macOS Three-Finger Drag (`320 ms` reposition Drag Lock) |
| **3F Tap / Click** | Middle Click |
| **4F Swipe Left / Right** | **1:1 Follow-Finger Workspace Swipe** |
| **4F Swipe Up** | Mission Control / `ii` Overview (`search.workspacesToggle`) |
| **4F Swipe Down** | Toggle Fullscreen (`fullscreen 1`) |
| **4F Pinch In** | App Launcher / Launchpad (`search.toggle`) |
| **4F Spread Out** | Control Center / Right Sidebar (`sidebarRight.toggle`) |
| **5F Pinch In** | Session Power Menu (`session.toggle`) |
| **5F Spread Out** | Toggle Top Bar (`bar.toggle`) |

*(Disable Three-Finger Drag in settings to activate 3-finger swipe rules such as Back/Forward or Mission Control.)*

---

## CLI Reference (`silkpadctl`)

```bash
silkpadctl list                     # Detect connected multitouch trackpads
silkpadctl status [--json]          # Live daemon state, backend, Hz, p50/p99 latency, recent gestures
silkpadctl config                   # Print active JSON configuration
silkpadctl reset-config             # Restore curated macOS defaults
silkpadctl enable false             # Pause & immediately release hardware back to libinput
silkpadctl enable true              # Resume exclusive handling
silkpadctl watch [--json]           # Stream live calibrated frames (mm)
silkpadctl record -n "test" -t 10   # Record raw frames to JSONL for offline regression testing
silkpadctl replay recordings/*.jsonl
silkpadctl stats recordings/*.jsonl # Report rate, interval jitter, contact size distributions
silkpadctl bridge --fps 45          # Stdin/stdout JSON-RPC 2.0 duplex bridge (used by Quickshell ii)
```

---

## Safety & Rollback

- **No stuck grabs**: `EVIOCGRAB` is tied to the daemon file descriptor; stopping `silkpadd`, pressing `Ctrl-C`, toggling off in `ii` Settings, or even `SIGKILL` immediately hands the trackpad back to the kernel/libinput.
- **Scoped IPC**: Unix sockets live under `$XDG_RUNTIME_DIR` with permissions `0600` (current user only; no network ports).
- **Instant disable**:
  ```bash
  systemctl --user stop silkpad.service
  hyprctl plugin unload ~/.local/lib/silkpad/libsilkpad_hyprland.so
  ```

---

## Development & Testing

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
make -C adapters/hyprland
```

For the standalone Tauri + Svelte Studio:

```bash
cd studio && pnpm install && pnpm tauri dev
```

---

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
