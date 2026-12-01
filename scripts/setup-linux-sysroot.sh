#!/usr/bin/env bash
# Without sudo: unpack PipeWire headers into ~/.local/trinix-sysroot so the
# desktop app builds on machines lacking libpipewire-0.3-dev.
# (With sudo you can instead: sudo apt install libpipewire-0.3-dev libclang-dev pkg-config)
set -euo pipefail
R="$HOME/.local/trinix-sysroot"; mkdir -p "$R/debs"; cd "$R/debs"
apt-get download libpipewire-0.3-dev libspa-0.2-dev
for f in *.deb; do dpkg -x "$f" "$R"; done
sed -i "s|^prefix=.*|prefix=$R/usr|" "$R"/usr/lib/x86_64-linux-gnu/pkgconfig/*.pc
ln -sf /usr/lib/x86_64-linux-gnu/libpipewire-0.3.so.0 "$R/usr/lib/x86_64-linux-gnu/libpipewire-0.3.so"
echo "Done. Run: source scripts/dev-env.sh"
