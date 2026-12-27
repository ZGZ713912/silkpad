# Hyprland Native Adapter (`libsilkpad_hyprland.so`)

A lightweight Hyprland C++ plugin that registers a virtual native `IPointer`
(`silkpad-native`) inside Hyprland and connects to `silkpadd` over
`$XDG_RUNTIME_DIR/silkpad-hypr.sock` (`0600`) on Hyprland's Wayland event loop.

## What it provides (bypassing libinput completely)

- **Native finger-source smooth scrolling & inertia** (`WL_POINTER_AXIS_SOURCE_FINGER` / `CONTINUOUS`)
- **True 1:1 follow-finger workspace swipe** via `CUnifiedWorkspaceSwipeGesture` for any finger count configured in silkpad
- **Native Wayland pinch-to-zoom** (`onPinchBegin/Update/End`) forwarded directly to Wayland apps
- **Zero double pointer acceleration** (`SMotionEvent` injected directly)
- **Automatic reconnect & zero-downtime fallback**: if the plugin is unloaded, `silkpadd` seamlessly falls back to `uinput`

## Build & Load

```sh
cd adapters/hyprland
make
hyprctl plugin load "$(pwd)/libsilkpad_hyprland.so"
```
