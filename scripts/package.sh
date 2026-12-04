#!/usr/bin/env bash
# Build every release artifact into dist/:
#   Linux .deb + .tar.gz, Windows portable .zip, Android release APK, SHA256SUMS.
# Usage: scripts/package.sh [linux] [windows] [android]   (default: all)
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/dev-env.sh
VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
TARGETS="${*:-linux windows android}"
mkdir -p dist

if [[ " $TARGETS " == *" linux "* ]]; then
  cargo build --release -p trinix-ultra
  PKG="$(mktemp -d)/trinix-ultra_${VERSION}_amd64"
  install -Dm755 target/release/trinix-ultra "$PKG/usr/bin/trinix-ultra"
  install -Dm644 packaging/linux/trinix-ultra.desktop "$PKG/usr/share/applications/trinix-ultra.desktop"
  for s in 48 72 96 144 192 256 512; do install -Dm644 "assets/icon-$s.png" "$PKG/usr/share/icons/hicolor/${s}x${s}/apps/trinix-ultra.png"; done
  install -Dm644 LICENSE "$PKG/usr/share/doc/trinix-ultra/copyright"
  mkdir -p "$PKG/DEBIAN"
  cat > "$PKG/DEBIAN/control" <<CONTROL
Package: trinix-ultra
Version: $VERSION
Architecture: amd64
Maintainer: Trinix Ultra contributors
Depends: libc6, libpipewire-0.3-0, pipewire-bin, pulseaudio-utils, xdg-desktop-portal
Recommends: xdg-desktop-portal-kde | xdg-desktop-portal-gnome
Section: net
Priority: optional
Description: One desk for your PCs, tablets and phones
 Share screens (mirror, remote view, second screen), keyboard and mouse
 across screen edges, clipboard, files, sound and microphones between
 Linux, Windows and Android devices on your local network.
CONTROL
  fakeroot dpkg-deb --build --root-owner-group "$PKG" "dist/trinix-ultra_${VERSION}_amd64.deb" >/dev/null
  tar -C "$PKG/usr" -czf "dist/TrinixUltra-${VERSION}-Linux-x86_64.tar.gz" bin share
  echo "Linux: dist/trinix-ultra_${VERSION}_amd64.deb"
fi

if [[ " $TARGETS " == *" windows "* ]]; then
  cargo build --release -p trinix-ultra --target x86_64-pc-windows-gnu
  W="$(mktemp -d)/TrinixUltra"
  mkdir -p "$W"
  cp target/x86_64-pc-windows-gnu/release/trinix-ultra.exe "$W/Trinix Ultra.exe"
  cp LICENSE NOTICE "$W/"
  cp docs/WINDOWS.md "$W/README-Windows.md"
  packaging/windows/fetch-vbcable.sh "$W"   # virtual microphone driver (official, hash-checked)
  packaging/windows/fetch-virtual-display.sh "$W"   # virtual display driver files only (pinned, hash-checked)
  (cd "$(dirname "$W")" && rm -f "$OLDPWD/dist/TrinixUltra-${VERSION}-Windows-Portable.zip" && python3 -m zipfile -c "$OLDPWD/dist/TrinixUltra-${VERSION}-Windows-Portable.zip" TrinixUltra)
  echo "Windows: dist/TrinixUltra-${VERSION}-Windows-Portable.zip"
  # Installer (NSIS: `sudo apt install nsis`, or unpacked by scripts/setup-windows-cross.sh)
  MAKENSIS="$(command -v makensis || echo "$HOME/.local/trinix-sysroot/nsis/usr/bin/makensis")"
  [ -d "$HOME/.local/trinix-sysroot/nsis/usr/share/nsis" ] && [ ! -x "$(command -v makensis || true)" ] && export NSISDIR="$HOME/.local/trinix-sysroot/nsis/usr/share/nsis"
  if [ -x "$MAKENSIS" ]; then
    "$MAKENSIS" -V2 -DVERSION="$VERSION" -DSRC="$W" -DICON="$PWD/assets/icon.ico" -DOUT="$PWD/dist/TrinixUltra-${VERSION}-Windows-Setup.exe" packaging/windows/installer.nsi
    echo "Windows: dist/TrinixUltra-${VERSION}-Windows-Setup.exe"
  else
    echo "Windows installer skipped: makensis not found"
  fi
fi

if [[ " $TARGETS " == *" android "* ]]; then
  scripts/build-android.sh release >/dev/null
  cp android/app/build/outputs/apk/release/app-release.apk "dist/TrinixUltra-${VERSION}-Android.apk"
  echo "Android: dist/TrinixUltra-${VERSION}-Android.apk"
fi

(cd dist && sha256sum ./*.deb ./*.tar.gz ./*.zip ./*.exe ./*.apk 2>/dev/null | sed 's#\./##' > SHA256SUMS)
ls -la dist
