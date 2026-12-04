#!/usr/bin/env bash
# Download the pinned Virtual Display Driver (driver files only, no apps) and
# verify it against the reviewed hash, then unpack it into $1/VirtualDisplay.
# Project: https://github.com/VirtualDrivers/Virtual-Display-Driver (MIT)
set -euo pipefail
DEST="$1"
VERSION="26.12.3"
EXPECTED="9238068c6288e05445381e7bfb111d71e1a554d44f5f9293d5156d181c83c066"
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/trinix-ultra"
ZIP="$CACHE/VirtualDisplayDriver-$VERSION-x64.zip"
mkdir -p "$CACHE" "$DEST/VirtualDisplay"
[ -f "$ZIP" ] || curl -fsSL -o "$ZIP" "https://github.com/VirtualDrivers/Virtual-Display-Driver/releases/download/$VERSION/VirtualDisplayDriver-x64.Driver.Only.zip"
echo "$EXPECTED  $ZIP" | sha256sum -c --quiet - || { echo "Virtual display driver does not match the reviewed package" >&2; rm -f "$ZIP"; exit 1; }
python3 -m zipfile -e "$ZIP" "$DEST/VirtualDisplay"
[ -f "$CACHE/VDD-LICENSE" ] || curl -fsSL -o "$CACHE/VDD-LICENSE" "https://raw.githubusercontent.com/VirtualDrivers/Virtual-Display-Driver/$VERSION/LICENSE" || true
{ echo "Virtual Display Driver $VERSION (MttVDD) by VirtualDrivers / MikeTheTech"; echo "https://github.com/VirtualDrivers/Virtual-Display-Driver"; echo "Bundled unmodified (driver files only). Installed and removed by Trinix Ultra."; echo; cat "$CACHE/VDD-LICENSE" 2>/dev/null || echo "MIT License"; } > "$DEST/VirtualDisplay/LICENSE.txt"
