#!/usr/bin/env bash
# Compila la pantalla de actualizaciones: aapt2 + javac + d8 + zipalign + apksigner.
# Uso: asteroid-apps/actualizaciones/build.sh [salida.apk]
# Sin argumentos deja el APK junto a las demás apps propias.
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
OUT=$(realpath -m "${1:-../../crates/apk/assets/actualizaciones.apk}")
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
mkdir -p "$W"/{gen,cls,dex,stubs} "$(dirname "$OUT")"
"$BT/aapt2" compile --dir res -o "$W/res.zip"
"$BT/aapt2" link -o "$W/app.apk" -I "$JAR" --manifest AndroidManifest.xml --java "$W/gen" "$W/res.zip"
# asteroid.os.Updates la pone el sistema: aquí solo hace falta para compilar.
javac -nowarn -source 17 -target 17 -Xlint:-options -d "$W/stubs" stubs/asteroid/os/Updates.java
find src "$W/gen" -name '*.java' -print0 | xargs -0 javac -nowarn -Xlint:-options -source 17 -target 17 \
    -classpath "$JAR:$W/stubs" -d "$W/cls"
"$BT/d8" --release --min-api 34 --lib "$JAR" --classpath "$W/stubs" --output "$W/dex" $(find "$W/cls" -name '*.class')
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
