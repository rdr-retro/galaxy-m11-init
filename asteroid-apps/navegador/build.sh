#!/usr/bin/env bash
# Compila Toby nav, el navegador por defecto de Asteroid:
# aapt2 + javac + d8 + zipalign + apksigner.
# Uso: asteroid-apps/navegador/build.sh [salida.apk]
# Sin argumentos deja el APK junto a las demás apps propias.
# El motor web no va en el APK: en Asteroid lo sirve la VM en Rust
# (Engine.render por HLE en crates/vm/src/jni.rs, mismo motor que
# Toby-webkit); el APK standalone con libtoby.so vive en Toby-webkit.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
SDK=${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$HOME/Android/Sdk}}
BT=$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)
JAR=$(ls -d "$SDK"/platforms/android-*/android.jar | sort -V | tail -1)
if [[ -z ${JAVA_HOME:-} ]]; then
    for d in "$HOME/Applications/android-studio/jbr" /opt/android-studio/jbr /usr/lib/jvm/*; do
        if [[ -x $d/bin/javac ]]; then JAVA_HOME=$d; break; fi
    done
fi
export JAVA_HOME PATH="${JAVA_HOME:?hace falta un JDK}/bin:$PATH"
OUT=$(realpath -m "${1:-../../crates/apk/assets/navegador.apk}")
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
mkdir -p "$W"/{gen,cls,dex} "$(dirname "$OUT")"
"$BT/aapt2" compile --no-crunch --dir res -o "$W/res.zip"
"$BT/aapt2" link -o "$W/app.apk" -I "$JAR" --manifest AndroidManifest.xml --java "$W/gen" "$W/res.zip"
find src "$W/gen" -name '*.java' -print0 | xargs -0 javac -encoding UTF-8 -nowarn -Xlint:-options -source 17 -target 17 \
    -classpath "$JAR" -d "$W/cls"
"$BT/d8" --release --min-api 30 --lib "$JAR" --output "$W/dex" $(find "$W/cls" -name '*.class')
(cd "$W/dex" && zip -q -0 "$W/app.apk" classes.dex)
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
