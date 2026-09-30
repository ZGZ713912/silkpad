# Hyprland adapter

Planned for P3. A Hyprland plugin that connects to `silkpadd` and injects
events directly into the compositor, bypassing libinput:

- `InputManager::onMouseWheel` with `WL_POINTER_AXIS_SOURCE_FINGER` for
  continuous scrolling and inertia
- `onSwipeBegin/Update/End` and `onPinch*` so Hyprland's own gestures
  (workspace swipe) and the `pointer-gestures` protocol keep working
- active window class, for per-app rules

Targets the Hyprland version installed on the development machine
(0.56.x at the time of writing).
