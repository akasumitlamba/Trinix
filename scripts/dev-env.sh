# Source this before building on a machine without the -dev packages
# (uses headers unpacked into ~/.local/trinix-sysroot by scripts/setup-linux-sysroot.sh).
SYSROOT="$HOME/.local/trinix-sysroot"
if [ -d "$SYSROOT/usr/lib/x86_64-linux-gnu/pkgconfig" ]; then
  export PKG_CONFIG_PATH="$SYSROOT/usr/lib/x86_64-linux-gnu/pkgconfig${PKG_CONFIG_PATH:+:${PKG_CONFIG_PATH}}"
  export LIBRARY_PATH="$SYSROOT/usr/lib/x86_64-linux-gnu${LIBRARY_PATH:+:$LIBRARY_PATH}"
fi
if [ -z "${LIBCLANG_PATH:-}" ]; then
  export LIBCLANG_PATH="$(dirname "$(ls /usr/lib/x86_64-linux-gnu/libclang-*.so.* /usr/lib/llvm-*/lib/libclang*.so* 2>/dev/null | head -1)")"
fi
GCC_INC="$(ls -d /usr/lib/gcc/x86_64-linux-gnu/*/include 2>/dev/null | sort -V | tail -1)"
[ -n "$GCC_INC" ] && export BINDGEN_EXTRA_CLANG_ARGS="-I$GCC_INC"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -1)}"
# Locally unpacked MinGW cross compiler (scripts/setup-windows-cross.sh) for building the Windows app on Linux.
[ -d "$HOME/.local/trinix-sysroot/mingw-bin" ] && export PATH="$HOME/.local/trinix-sysroot/mingw-bin:$PATH"
if command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
  MINGW_LIBDIR="$(dirname "$(x86_64-w64-mingw32-gcc -print-file-name=libstdc++.a)")"
  export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-L native=$MINGW_LIBDIR -C link-arg=-static -C link-arg=-static-libgcc"
fi
