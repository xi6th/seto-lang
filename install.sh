#!/usr/bin/env bash
# Build Seto and install the `seto` command (with the compiler next to it).
#
#   ./install.sh                 installs into ~/.local/bin
#   PREFIX=/usr/local ./install.sh   installs into /usr/local/bin (needs write access)
#
# Afterwards: `seto hello.seto` compiles and runs a file, `seto new app` starts a project.
set -eu
cd "$(dirname "$0")"
need() { command -v "$1" >/dev/null 2>&1 || { echo "install: '$1' not found. $2" >&2; exit 1; }; }
need cargo "Install Rust from https://rustup.rs"
need as    "Install binutils (Debian/Ubuntu: sudo apt install binutils)"
need ld    "Install binutils (Debian/Ubuntu: sudo apt install binutils)"

echo "building..."
cargo build --release -q

bin="${PREFIX:-$HOME/.local}/bin"
mkdir -p "$bin"
# Copies, not links: the compiler carries its runtime inside, so the repository can be moved or deleted.
# `seto` looks for `setoc` in its own folder, so the two always go together.
install -m 755 target/release/setoc target/release/seto "$bin/"
echo "installed seto and setoc to $bin"

case ":$PATH:" in
  *":$bin:"*) ;;
  *) echo "note: $bin is not on your PATH. Add this to ~/.bashrc:  export PATH=\"$bin:\$PATH\"" ;;
esac
echo "try:  seto $(pwd)/examples/first.seto"
