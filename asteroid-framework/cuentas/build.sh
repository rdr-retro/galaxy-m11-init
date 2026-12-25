#!/usr/bin/env bash
# Compila android.accounts de Android 17 (javac + d8) en un DEX que ASTEROID
# lleva dentro. Uso: asteroid-framework/cuentas/build.sh [salida.dex]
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
OUT=$(realpath -m "${1:-../../crates/vm/assets/cuentas.dex}")
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
mkdir -p "$W"/{cls,dex} "$(dirname "$OUT")"
find src -name '*.java' -print0 | xargs -0 javac -nowarn -Xlint:-options -source 17 -target 17 -classpath "$JAR" -d "$W/cls"
"$BT/d8" --release --min-api 34 --lib "$JAR" --output "$W/dex" $(find "$W/cls" -name '*.class')
cp "$W/dex/classes.dex" "$OUT"
echo "$OUT ($(stat -c %s "$OUT") bytes)"
