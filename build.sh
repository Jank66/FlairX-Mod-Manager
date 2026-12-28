#!/usr/bin/env bash
# Builds FlairX for Linux and puts the package into dist/VERSION.
# `./build.sh test` runs the tests first.
set -euo pipefail
cd "$(dirname "$0")"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

missing=()
command -v cargo >/dev/null || missing+=("Rust: https://rustup.rs")
command -v cc >/dev/null || missing+=("a C compiler (Debian, Ubuntu: build-essential; Fedora, Oracle: gcc)")
if ! command -v pkg-config >/dev/null || ! pkg-config --exists libudev; then
    missing+=("pkg-config and libudev (Debian, Ubuntu: pkg-config libudev-dev; Fedora, Oracle: pkgconf systemd-devel)")
fi
if [ ${#missing[@]} -gt 0 ]; then
    echo "Missing:" >&2
    printf '  %s\n' "${missing[@]}" >&2
    exit 1
fi

# From WSL the disks of Windows are slow, so only the result goes there.
case "$PWD" in
    /mnt/*) export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/flairx-target}" ;;
esac
if [ "${1:-}" = test ]; then cargo test; fi
cargo xtask package --target linux
