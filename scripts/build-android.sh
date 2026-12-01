#!/usr/bin/env bash
# Build the Android app: Rust core (JNI) for ARM ABIs, then the APK.
# Usage: scripts/build-android.sh [debug|release]
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/dev-env.sh
MODE="${1:-debug}"
RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384" cargo ndk -t arm64-v8a -t armeabi-v7a -P 29 \
  -o android/app/src/main/jniLibs build --release -p txu-android
cd android
[ -f local.properties ] || echo "sdk.dir=$ANDROID_HOME" > local.properties
GRADLE="${GRADLE:-$(command -v gradle || ls "$HOME"/.gradle/wrapper/dists/gradle-9.3.1-bin/*/gradle-9.3.1/bin/gradle | head -1)}"
if [ "$MODE" = release ]; then
  KS="${TXU_KEYSTORE:-$HOME/.config/trinix-ultra/android-release.keystore}"
  if [ ! -f "$KS" ]; then
    mkdir -p "$(dirname "$KS")"
    keytool -genkeypair -keystore "$KS" -storepass "${TXU_KEYSTORE_PASSWORD:-trinixultra}" -keypass "${TXU_KEYSTORE_PASSWORD:-trinixultra}" \
      -alias trinixultra -keyalg RSA -keysize 3072 -validity 10000 -dname "CN=Trinix Ultra Local Release" -noprompt
    echo "Created release key at $KS (keep it to be able to update the app)"
  fi
  "$GRADLE" -q assembleRelease
  ls -la app/build/outputs/apk/release/
else
  "$GRADLE" -q assembleDebug
  ls -la app/build/outputs/apk/debug/
fi
