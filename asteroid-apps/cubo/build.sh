#!/usr/bin/env bash
# Compila el cubo 3D (C, solo arm64-v8a): NDK + aapt2 + zipalign + apksigner.
# Uso: asteroid-apps/cubo/build.sh [salida.apk]
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
SDK=${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$HOME/Android/Sdk}}
NDK=${ANDROID_NDK:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}
BT=$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)
JAR=$(ls -d "$SDK"/platforms/android-3[67]*/android.jar | sort -V | tail -1)
if [[ -z ${JAVA_HOME:-} ]]; then
    for d in "$HOME/Applications/android-studio/jbr" /opt/android-studio/jbr /usr/lib/jvm/*; do
        if [[ -x $d/bin/java ]]; then JAVA_HOME=$d; break; fi
    done
fi
export JAVA_HOME PATH="${JAVA_HOME:?hace falta un JDK}/bin:$PATH"
OUT=$(realpath -m "${1:-../../crates/apk/assets/cubo.apk}")
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
GLUE=$NDK/sources/android/native_app_glue
mkdir -p "$W/lib/arm64-v8a"
"$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/clang" --target=aarch64-linux-android26 -shared -fPIC -O2 -Wall -s \
    -I"$GLUE" -o "$W/lib/arm64-v8a/libcubo.so" src/cubo.c "$GLUE/android_native_app_glue.c" \
    -u ANativeActivity_onCreate -landroid -lEGL -lGLESv3 -llog -lm
"$BT/aapt2" link -o "$W/app.apk" -I "$JAR" --manifest AndroidManifest.xml
(cd "$W" && zip -q -0 app.apk lib/arm64-v8a/libcubo.so)
"$BT/zipalign" -f -p 4 "$W/app.apk" "$W/lista.apk"
KEY=${DEBUG_KEYSTORE:-$HOME/.android/debug.keystore}
if [[ ! -f $KEY ]]; then
    mkdir -p "$(dirname "$KEY")"
    keytool -genkeypair -keystore "$KEY" -storepass android -keypass android -alias androiddebugkey \
        -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug"
fi
"$BT/apksigner" sign --ks "$KEY" --ks-pass pass:android --key-pass pass:android --out "$OUT" "$W/lista.apk"
rm -f "$OUT.idsig"
echo "$OUT ($(stat -c %s "$OUT") bytes)"
