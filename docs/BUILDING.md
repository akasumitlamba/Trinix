# Building Trinix Ultra

## Requirements
- Rust (stable, 1.85+), `cargo-ndk` (`cargo install cargo-ndk`), Android targets: `rustup target add aarch64-linux-android armv7-linux-androideabi`
- Linux desktop: PipeWire headers + libclang (`sudo apt install libpipewire-0.3-dev libclang-dev pkg-config`) **or**, without sudo, `scripts/setup-linux-sysroot.sh`
- Android: SDK platform 35, build-tools, NDK 27 in `~/Android/Sdk` (or `ANDROID_HOME`), JDK 17+, Gradle 9.3 (wrapper settings in `android/gradle/wrapper`)
- Windows from Linux: `sudo apt install mingw-w64` **or** `scripts/setup-windows-cross.sh`, plus `rustup target add x86_64-pc-windows-gnu`

Always `source scripts/dev-env.sh` first (sets PKG_CONFIG_PATH, LIBCLANG_PATH, NDK and MinGW paths).

## Commands
```bash
cargo test -p txu-core -p trinix-ultra            # unit + pairing/codec tests
cargo run --release -p trinix-ultra               # desktop app (Linux)
cargo build --release -p trinix-ultra --target x86_64-pc-windows-gnu   # Windows exe (static, no DLLs)
scripts/build-android.sh [debug|release]          # JNI core + APK
scripts/package.sh                                # dist/: .deb, .tar.gz, Windows zip, APK, SHA256SUMS
```

The Android release key is created on first release build at `~/.config/trinix-ultra/android-release.keystore` (password from `TXU_KEYSTORE_PASSWORD`, default `trinixultra`). Keep it: updates must be signed with the same key.

## Test hooks (desktop)
- `--data-dir DIR --port N --name NAME` run extra instances side by side.
- `TXU_NO_EDGES=1` never asks the desktop for input capture.
- `TXU_DEBUG="view;wait:5000;file:/path;clip:text;kvm:0.5,0.5;click;key:30;role:second|mirror|own;speaker;mic;play-sound;push-edge"` scripts actions against the first connected device.
- `TXU_SCREENSHOT=out.png` saves a window screenshot after a few seconds.
- `cargo run -p trinix-ultra --example barrier_probe` / `push_probe` diagnose KDE input capture.
