#!/usr/bin/env bash
# Download the official VB-CABLE driver pack (VB-Audio) and verify it against the
# reviewed hash, then unpack it into $1/VB-CABLE for the Windows packages.
set -euo pipefail
DEST="$1"
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/trinix-ultra"
ZIP="$CACHE/VBCABLE_Driver_Pack45.zip"
EXPECTED="b950e39f01af1d04ea623c8f6d8eb9b6ea5c477c637295fabf20631c85116bfb"
mkdir -p "$CACHE" "$DEST/VB-CABLE"
[ -f "$ZIP" ] || curl -fsSL -o "$ZIP" "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack45.zip"
echo "$EXPECTED  $ZIP" | sha256sum -c --quiet - || { echo "VB-CABLE archive does not match the reviewed package" >&2; rm -f "$ZIP"; exit 1; }
python3 -m zipfile -e "$ZIP" "$DEST/VB-CABLE"
cp "$(dirname "$0")/VB-CABLE-NOTICE.txt" "$DEST/VB-CABLE/"
