<div align="center">

# silkpad

**macOS-grade Apple Magic Trackpad driver, continuous gesture engine & modern Wayland configurator for Linux.**

[![CI](https://github.com/ZGZ713912/silkpad/actions/workflows/ci.yml/badge.svg)](https://github.com/ZGZ713912/silkpad/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ZGZ713912/silkpad?color=00d2ff)](https://github.com/ZGZ713912/silkpad/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Rust](https://img.shields.io/badge/rust-1.80%2B-orange.svg)](https://www.rust-lang.org/)
[![Wayland / Hyprland](https://img.shields.io/badge/Wayland-Hyprland%201%3A1-00d2ff.svg)](adapters/hyprland/README.md)

[简体中文](README.md) | *English*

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

---

## Quick Start

### Option A: Prebuilt Release Tarball (No Rust Required)

Download the latest `silkpad-v*-x86_64-linux-gnu.tar.gz` from [GitHub Releases](https://github.com/ZGZ713912/silkpad/releases):

```bash
tar -xzf silkpad-v0.1.0-x86_64-linux-gnu.tar.gz
cd silkpad-v0.1.0-x86_64-linux-gnu
./install-release.sh
```

### Option B: Build from Source

```bash
git clone https://github.com/ZGZ713912/silkpad.git
cd silkpad
./dist/install.sh
```

### Start Daemon & Native Hyprland 1:1 Plugin

```bash
systemctl --user enable --now silkpad.service
hyprctl plugin load ~/.local/lib/silkpad/libsilkpad_hyprland.so
silkpadctl status
```

Add to `~/.config/hypr/custom/execs.conf` to auto-load the plugin on login:

```ini
exec-once = hyprctl plugin load ~/.local/lib/silkpad/libsilkpad_hyprland.so
```

See [`adapters/quickshell-ii/README.md`](adapters/quickshell-ii/README.md) to register the **Trackpad** page in Quickshell `ii` Settings.

---

## Default macOS Gesture Map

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
| **4F Swipe Up / Down** | Mission Control / `ii` Overview (`search.workspacesToggle`) / Toggle Fullscreen |
| **4F Pinch In / Spread Out** | App Launcher (`search.toggle`) / Control Center (`sidebarRight.toggle`) |
| **5F Pinch In / Spread Out** | Session Power Menu (`session.toggle`) / Toggle Top Bar (`bar.toggle`) |

---

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
