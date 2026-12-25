#!/usr/bin/env bash
# Compila la cámara de Android 17 (camera2, ImageReader, TextureView) (javac + d8) en un DEX que ASTEROID
# lleva dentro. Uso: asteroid-framework/camara/build.sh [salida.dex]
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
SDK=${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$HOME/Android/Sdk}}
BT=$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)
JAR=$(ls -d "$SDK"/platforms/android-37*/android.jar | sort -V | tail -1)
if [[ -z ${JAVA_HOME:-} ]]; then
    for d in "$HOME/Applications/android-studio/jbr" /opt/android-studio/jbr /usr/lib/jvm/*; do
        if [[ -x $d/bin/javac ]]; then JAVA_HOME=$d; break; fi
    done
fi
export JAVA_HOME PATH="${JAVA_HOME:?hace falta un JDK}/bin:$PATH"
OUT=$(realpath -m "${1:-../../crates/vm/assets/camara.dex}")
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
NDK=${NDK:-$SDK/ndk/27.0.12077973}
mkdir -p "$W"/{cls,dex,gen} "$(dirname "$OUT")"
python3 genera.py "$JAR" "$NDK/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/include/camera/NdkCameraMetadataTags.h" "$W/gen"
find src "$W/gen" -name '*.java' -print0 | xargs -0 javac -nowarn -Xlint:-options -source 17 -target 17 -classpath "$JAR" -d "$W/cls"
"$BT/d8" --release --min-api 34 --lib "$JAR" --output "$W/dex" $(find "$W/cls" -name '*.class')
cp "$W/dex/classes.dex" "$OUT"
echo "$OUT ($(stat -c %s "$OUT") bytes)"
