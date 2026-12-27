#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
echo "==> Building silkpad release binaries..."
cargo build --release --manifest-path "$ROOT/Cargo.toml"

mkdir -p "$HOME/.local/bin" "$HOME/.local/lib/silkpad" "$HOME/.config/systemd/user"
install -m 755 "$ROOT/target/release/silkpadd" "$HOME/.local/bin/silkpadd"
install -m 755 "$ROOT/target/release/silkpadctl" "$HOME/.local/bin/silkpadctl"

if pkg-config --exists hyprland 2>/dev/null; then
    echo "==> Building Hyprland native plugin..."
    make -C "$ROOT/adapters/hyprland"
    install -m 755 "$ROOT/adapters/hyprland/libsilkpad_hyprland.so" "$HOME/.local/lib/silkpad/libsilkpad_hyprland.so"
fi

if [ -d "$HOME/.config/quickshell/ii" ]; then
    echo "==> Installing Quickshell ii Trackpad settings..."
    install -m 644 "$ROOT/adapters/quickshell-ii/Silkpad.qml" "$HOME/.config/quickshell/ii/services/Silkpad.qml"
    install -m 644 "$ROOT/adapters/quickshell-ii/TrackpadConfig.qml" "$HOME/.config/quickshell/ii/modules/settings/TrackpadConfig.qml"
fi

install -m 644 "$ROOT/dist/silkpad.service" "$HOME/.config/systemd/user/silkpad.service"
systemctl --user daemon-reload || true

echo "==> Done! Binaries in ~/.local/bin, plugin in ~/.local/lib/silkpad."
