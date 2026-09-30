# silkpad

macOS-grade trackpad handling for Linux: zero-deadzone scrolling, inertia,
1:1 multi-finger gestures, and a BetterTouchTool-style configurator.

> Status: early development (P0). Nothing here changes how your trackpad
> behaves yet. The current tools only read and record touch data.

## Why

libinput waits for fingers to move ~1.5 mm before it decides a two-finger
touch is a scroll, then locks the scroll axis after ~100 ms. That is what
makes small scrolls feel dead and then jump. The thresholds are hard-coded.
silkpad reads the raw multitouch stream itself and emits motion from the
first frame, correcting later if the gesture turns out to be something else.

## Architecture

```
/dev/input/eventN ──grab──▶ silkpadd (Rust backend)
                             tracker → recognisers → rule engine
                             │ JSON-RPC over $XDG_RUNTIME_DIR/silkpad.sock (0600)
          ┌──────────────────┼───────────────────┐
   compositor adapters   silkpad-studio       silkpadctl
   (Hyprland plugin,     (Tauri + Svelte,     (CLI)
    uinput fallback)      X11 / Wayland)
```

The backend is the product. Everything else is a client of its API.

| Path | What |
|---|---|
| `crates/silkpad-core` | Pure types and algorithms, no IO. Replay-testable. |
| `crates/silkpad-input` | evdev multitouch reader, `SYN_DROPPED` resync, device profiles. |
| `crates/silkpad-proto` | Wire protocol shared by the daemon and clients. |
| `crates/silkpad-rules` | Gesture → action rules (planned). |
| `crates/silkpadd` | The daemon (skeleton). |
| `crates/silkpadctl` | CLI: `list`, `watch`, `record`, `replay`, `stats`. |
| `studio/` | Configurator and live preview (Tauri 2 + Svelte 5). |
| `adapters/hyprland` | Hyprland plugin (planned). |
| `dist/` | udev rules, later systemd units and packaging. |

## Supported hardware

| Device | ID | Status |
|---|---|---|
| Magic Trackpad 1 | `05ac:030e` | primary target |
| Magic Trackpad 2 | `05ac:0265` | profile only, untested |
| Magic Trackpad (USB-C) | `05ac:0324` | profile only, untested |

Other multitouch touchpads are detected generically.

## Build

```sh
cargo build --release
./target/release/silkpadctl list
./target/release/silkpadctl watch
./target/release/silkpadctl record -n "slow two-finger scroll" -t 10
./target/release/silkpadctl stats recordings/rec-*.jsonl
```

Reading `/dev/input` needs either membership in the `input` group or the
udev rule in `dist/70-silkpad.rules`.

`record` does not grab the device unless you pass `--grab`, so the desktop
keeps working while you record. A grab is released by the kernel when the
process exits, including on a crash.

Studio:

```sh
cd studio
pnpm install
pnpm tauri dev
```

It needs webkit2gtk-4.1. For now it opens recordings; live data from the
daemon comes in P2.

## Roadmap

- **P0** ✓ workspace, evdev reader, record/replay, studio shell
- **P1** zero-deadzone scroll, inertia, pointer acceleration, uinput output
- **P2** daemon API, live studio preview and tuning
- **P3** Hyprland plugin: native axis/swipe/pinch, 1:1 workspace swipe
- **P4** three-finger drag, pinch and smart zoom, 4/5-finger gestures, palm rejection
- **P5** rule engine, per-app rules, studio gesture library
- **P6** packaging (AUR, systemd user unit), v0.1

Magic Trackpad 1 has no Force Touch or haptics, so those features are
out of scope for it.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at
your option.
