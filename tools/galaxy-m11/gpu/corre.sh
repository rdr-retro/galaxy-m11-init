#!/bin/bash
# corre.sh PRUEBA.c [seg] [args] : compila una prueba con el rastro y la ejecuta en el M11 por USB
set -e
D=$(cd "$(dirname "$0")"; pwd); NDK=${NDK:-$HOME/Android/Sdk/ndk/27.0.12077973}; O=$(mktemp -d); trap 'rm -rf "$O"' EXIT
N=$(basename "$1" .c)
"$NDK"/toolchains/llvm/prebuilt/linux-x86_64/bin/armv7a-linux-androideabi29-clang -O2 -s -rdynamic -Wl,--dynamic-linker=/system/bin/bootstrap/linker "$1" "$D/rastro.c" -I "$D" -o "$O/$N" -ldl
timeout 150 "$D/../../../target/release/asteroid-ctl" --target usb run "$O/$N" "${2:-40}" "${@:3}"
