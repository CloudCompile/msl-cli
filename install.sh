#!/usr/bin/env bash
# Install msl: build the release binary and link msl + mystudylife into ~/.local/bin.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="${MSL_BIN:-$HOME/.local/bin}"
CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
if [ ! -x "$CARGO" ]; then
    CARGO="$(command -v cargo || true)"
fi
if [ -z "$CARGO" ] || ! command -v "$CARGO" >/dev/null 2>&1; then
    echo "cargo not found; install Rust from https://rustup.rs and rerun" >&2
    exit 1
fi

(cd "$HERE" && CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}" "$CARGO" build --release)

mkdir -p "$BIN"
ln -sf "$HERE/target/release/msl" "$BIN/msl"
ln -sf "$HERE/target/release/mystudylife" "$BIN/mystudylife"

mkdir -p "$HOME/.config/msl"
if [ ! -e "$HOME/.config/msl/config" ]; then
    umask 077
    cat > "$HOME/.config/msl/config" <<'CONFIG'
# msl credentials — chmod 600 this file
# email=
# password=
# provider=email
CONFIG
    chmod 600 "$HOME/.config/msl/config"
    echo "wrote template $HOME/.config/msl/config"
fi

echo "installed: $BIN/msl, $BIN/mystudylife  ->  $HERE/target/release"
"$BIN/msl" --help >/dev/null && echo "ok"
