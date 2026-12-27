#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-v0.1.1}"
ARCH="$(uname -m)"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="$ROOT/target/release-dist"
PKG_NAME="silkpad-${VERSION}-${ARCH}-linux-gnu"
STAGE="$OUT_DIR/$PKG_NAME"

rm -rf "$OUT_DIR"
mkdir -p "$STAGE/bin" "$STAGE/adapters/hyprland/src" "$STAGE/adapters/quickshell-ii" "$STAGE/dist"

echo "==> Building release binaries..."
cargo build --release --manifest-path "$ROOT/Cargo.toml"

install -m 755 "$ROOT/target/release/silkpadd" "$STAGE/bin/silkpadd"
install -m 755 "$ROOT/target/release/silkpadctl" "$STAGE/bin/silkpadctl"
strip "$STAGE/bin/silkpadd" "$STAGE/bin/silkpadctl" 2>/dev/null || true

install -m 644 "$ROOT/adapters/hyprland/Makefile" "$STAGE/adapters/hyprland/Makefile"
install -m 644 "$ROOT/adapters/hyprland/README.md" "$STAGE/adapters/hyprland/README.md"
install -m 644 "$ROOT/adapters/hyprland/src/main.cpp" "$STAGE/adapters/hyprland/src/main.cpp"

install -m 644 "$ROOT/adapters/quickshell-ii/Silkpad.qml" "$STAGE/adapters/quickshell-ii/Silkpad.qml"
install -m 644 "$ROOT/adapters/quickshell-ii/TrackpadConfig.qml" "$STAGE/adapters/quickshell-ii/TrackpadConfig.qml"
install -m 644 "$ROOT/adapters/quickshell-ii/README.md" "$STAGE/adapters/quickshell-ii/README.md"

install -m 644 "$ROOT/dist/70-silkpad.rules" "$STAGE/dist/70-silkpad.rules"
install -m 644 "$ROOT/dist/silkpad.service" "$STAGE/dist/silkpad.service"
install -m 644 "$ROOT/README.md" "$ROOT/README.en.md" "$ROOT/LICENSE-MIT" "$ROOT/LICENSE-APACHE" "$STAGE/"

cat >"$STAGE/install-release.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
mkdir -p "$HOME/.local/bin" "$HOME/.local/lib/silkpad" "$HOME/.config/systemd/user"

echo "==> Installing silkpadd & silkpadctl to ~/.local/bin..."
install -m 755 "$DIR/bin/silkpadd" "$HOME/.local/bin/silkpadd"
install -m 755 "$DIR/bin/silkpadctl" "$HOME/.local/bin/silkpadctl"

if pkg-config --exists hyprland 2>/dev/null; then
    echo "==> Building ABI-matched Hyprland native plugin..."
    make -C "$DIR/adapters/hyprland"
    install -m 755 "$DIR/adapters/hyprland/libsilkpad_hyprland.so" "$HOME/.local/lib/silkpad/libsilkpad_hyprland.so"
else
    echo "==> Hyprland headers not found; skipping native plugin (uinput backend works out of the box)."
fi

if [ -d "$HOME/.config/quickshell/ii" ]; then
    echo "==> Installing Quickshell ii Trackpad settings..."
    install -m 644 "$DIR/adapters/quickshell-ii/Silkpad.qml" "$HOME/.config/quickshell/ii/services/Silkpad.qml"
    install -m 644 "$DIR/adapters/quickshell-ii/TrackpadConfig.qml" "$HOME/.config/quickshell/ii/modules/settings/TrackpadConfig.qml"
fi

install -m 644 "$DIR/dist/silkpad.service" "$HOME/.config/systemd/user/silkpad.service"
systemctl --user daemon-reload || true

echo "==> Done! Start with: systemctl --user enable --now silkpad.service"
EOF
chmod +x "$STAGE/install-release.sh"

# 1. Full Linux prebuilt binary release archive
tar -C "$OUT_DIR" -czf "$OUT_DIR/${PKG_NAME}.tar.gz" "$PKG_NAME"

# 2. Clean reproducible source tarball (for self-compilation / AUR / distro packaging)
if git -C "$ROOT" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    git -C "$ROOT" archive --format=tar.gz --prefix="silkpad-${VERSION}/" HEAD \
        -o "$OUT_DIR/silkpad-${VERSION}-src.tar.gz"
fi

# 3. Standalone Quickshell ii frontend bundle
tar -C "$ROOT/adapters" -czf "$OUT_DIR/silkpad-quickshell-ii-${VERSION}.tar.gz" quickshell-ii

# 4. Optional prebuilt Hyprland native plugin for host Hyprland version
if pkg-config --exists hyprland 2>/dev/null; then
    HYPR_VER="$(pkg-config --modversion hyprland)"
    make -C "$ROOT/adapters/hyprland"
    HYPR_STAGE="$OUT_DIR/silkpad-hyprland-plugin-${VERSION}-hyprland-${HYPR_VER}-${ARCH}"
    mkdir -p "$HYPR_STAGE"
    install -m 755 "$ROOT/adapters/hyprland/libsilkpad_hyprland.so" "$HYPR_STAGE/libsilkpad_hyprland.so"
    install -m 644 "$ROOT/adapters/hyprland/README.md" "$HYPR_STAGE/README.md"
    tar -C "$OUT_DIR" -czf "$OUT_DIR/silkpad-hyprland-plugin-${VERSION}-hyprland-${HYPR_VER}-${ARCH}.tar.gz" \
        "$(basename "$HYPR_STAGE")"
fi

# 4. SHA256SUMS
(
    cd "$OUT_DIR"
    sha256sum *.tar.gz > SHA256SUMS.txt
)

echo "==> Release artifacts ready in $OUT_DIR:"
ls -lh "$OUT_DIR"/*.tar.gz "$OUT_DIR/SHA256SUMS.txt"
