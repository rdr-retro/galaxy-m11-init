#!/bin/bash
# pc.sh SALIDA : compila el motor para Linux (sin pantalla), para pruebas de imagen
set -e
cd "$(dirname "$0")"; NDK=${NDK:-$HOME/Android/Sdk/ndk/27.0.12077973}; I=$(mktemp -d); trap 'rm -rf "$I"' EXIT
cp -r "$NDK"/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/include/{EGL,GLES2,GLES3,KHR} "$I"
# Sin X11: aquí no hay ventanas.
sed -i 's/defined(__unix__)/defined(NUNCA)/; s/#error "Platform not recognized"/typedef void *EGLNativeDisplayType; typedef unsigned long EGLNativePixmapType, EGLNativeWindowType;/' "$I/EGL/eglplatform.h"
gcc -O2 -Wall -D_GNU_SOURCE -I"$I" motor.c -o "$1" -ldl
