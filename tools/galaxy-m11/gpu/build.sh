#!/bin/bash
# build.sh : compila el motor de GPU de 32 bits (necesita el NDK de Android)
set -e
cd "$(dirname "$0")"
NDK=${NDK:-$HOME/Android/Sdk/ndk/27.0.12077973}
"$NDK"/toolchains/llvm/prebuilt/linux-x86_64/bin/armv7a-linux-androideabi29-clang -O2 -s -Wall -Wl,--dynamic-linker=/system/bin/bootstrap/linker -rdynamic motor.c rastro.c -o ../../../crates/galaxy-m11-init/assets/gpu-motor -ldl
