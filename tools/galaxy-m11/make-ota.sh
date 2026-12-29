#!/bin/bash
# Prepara una actualización para el Galaxy M11 y la comprueba. No publica nada.
# Uso: make-ota.sh VERSION MIN_ARRANQUE INIT NOTAS.txt CLAVE_PRIVADA SALIDA
# Solo entran el programa y las apps propias de la lista de abajo: lo que no
# está en la lista no se publica nunca.
set -euo pipefail
[ $# -eq 6 ] || { sed -n 2,5p "$0"; exit 2; }
version=$1 min_boot=$2 init=$3 notes=$4 key=$5 out=$(realpath -m "$6")
root=$(cd "$(dirname "$0")/../.." && pwd)
assets=$root/crates/apk/assets
# nombre en el teléfono = archivo
own=(
    "launcher.apk=$assets/inicio.apk"
    "z17-wifi.apk=$assets/wifi.apk"
    "z17-actualizaciones.apk=$assets/actualizaciones.apk"
    "z17-instalar.apk=$assets/instalar.apk"
    "z17-telefono.apk=$assets/telefono.apk"
    "camera.apk=$assets/camara.apk"
)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
file -b "$init" | grep -q "ARM aarch64.*statically linked" || { echo "$init no es aarch64 estático" >&2; exit 1; }
strings -n 12 "$init" | grep "loop v$version:" > /dev/null || { echo "$init no es la v$version" >&2; exit 1; }
mkdir "$work/apps"
cp "$init" "$work/init"
for a in "${own[@]}"; do cp "${a#*=}" "$work/apps/${a%%=*}"; done
case "$(realpath "$key")" in "$root"/*) echo "la clave privada no puede estar en el repositorio" >&2; exit 1;; esac
cargo run -q --manifest-path "$root/Cargo.toml" -p asteroid-ota -- crear "$key" "$version" "$min_boot" "$notes" "$work" "$out"
echo "Etiqueta de la release: asteroid-ota-galaxy-m11-v$version"
