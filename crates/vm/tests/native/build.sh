#!/bin/sh
# Builds the fixture with the Android NDK, like an app's native library
# (packed relocations and RELR on, as modern NDK builds produce).
set -e
NDK=${ANDROID_NDK:-$HOME/Android/Sdk/ndk/27.0.12077973}
BIN=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin
cd "$(dirname "$0")"
for abi in x86_64:x86_64-linux-android26 arm64-v8a:aarch64-linux-android26; do
  dir=${abi%%:*}; tgt=${abi#*:}
  mkdir -p "$dir"
  "$BIN/clang" --target="$tgt" -shared -fPIC -O2 -Wl,--pack-dyn-relocs=android+relr \
    -Wl,--use-android-relr-tags -o "$dir/libnativetest.so" nativetest.c -llog
  "$BIN/clang++" --target="$tgt" -std=c++17 -shared -fPIC -O2 -ffp-contract=off -static-libstdc++ -s \
    -o "$dir/libcputest.so" cputest.cpp -llog
done
