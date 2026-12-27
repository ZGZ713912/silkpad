# Quickshell `ii` (`illogical-impulse`) Trackpad Settings Frontend

Native Material 3 × macOS Trackpad Settings integration for [illogical-impulse](https://github.com/end-4/dots-hyprland) running on Quickshell.

## Files

- `Silkpad.qml` → `~/.config/quickshell/ii/services/Silkpad.qml`  
  Lazy-connected singleton service talking to `silkpadd` via `silkpadctl bridge --fps 45`. Zero background CPU overhead when the Settings window is closed.
- `TrackpadConfig.qml` → `~/.config/quickshell/ii/modules/settings/TrackpadConfig.qml`  
  Full macOS-style configurator with:
  - Real-time 1:1 Magic Trackpad contact canvas (ellipses, orientation, trails, click depression, live gesture/Hz/µs telemetry)
  - 4 tabs: **Point & Click**, **Scroll & Zoom**, **More Gestures** (preset picker + custom Hyprland/Quickshell/KeyCombo/Command + per-app rules), and **Feel & Tuning** (live physics sliders + gesture event feed)

## Setup

1. Run `./dist/install.sh` from the repository root (copies both `.qml` files automatically).
2. Add one entry to `root.pages` in `~/.config/quickshell/ii/settings.qml`:

```qml
{
    name: Translation.tr("Trackpad"),
    icon: "touch_app",
    component: "modules/settings/TrackpadConfig.qml"
},
```

3. Open Settings (`qs -p ~/.config/quickshell/ii/settings.qml`) and select **Trackpad**.
