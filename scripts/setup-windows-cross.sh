#!/usr/bin/env bash
# Without sudo: unpack a MinGW-w64 cross compiler into ~/.local/trinix-sysroot
# so `cargo build --target x86_64-pc-windows-gnu` works on Linux.
# (With sudo you can instead: sudo apt install mingw-w64)
set -euo pipefail
R="$HOME/.local/trinix-sysroot"; mkdir -p "$R/mingw-debs" "$R/mingw" "$R/mingw-bin"; cd "$R/mingw-debs"
apt-get download gcc-mingw-w64-x86-64-posix gcc-mingw-w64-x86-64-posix-runtime g++-mingw-w64-x86-64-posix gcc-mingw-w64-base binutils-mingw-w64-x86-64 mingw-w64-x86-64-dev mingw-w64-common
for f in *.deb; do dpkg -x "$f" "$R/mingw"; done
M="$R/mingw/usr/bin"
for t in gcc g++ c++ cpp gcc-ar gcc-nm gcc-ranlib; do ln -sf "$M/x86_64-w64-mingw32-$t-posix" "$R/mingw-bin/x86_64-w64-mingw32-$t"; done
for t in ar as dlltool ld nm objcopy objdump ranlib strip windres; do [ -e "$M/x86_64-w64-mingw32-$t" ] && ln -sf "$M/x86_64-w64-mingw32-$t" "$R/mingw-bin/"; done
apt-get download nsis nsis-common && for f in nsis*.deb; do dpkg -x "$f" "$R/nsis"; done
rustup target add x86_64-pc-windows-gnu
echo "Done. Run: source scripts/dev-env.sh"
