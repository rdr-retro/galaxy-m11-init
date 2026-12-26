#!/bin/bash
# Empaqueta la ROM TWRP del Galaxy M11 (misma estructura que v28-v33):
#   META-INF/…/update-binary   instalador (comprueba todo antes de tocar el boot)
#   bootpatch                  helper aarch64 que parchea boot.img
#   system/android2rust-init   init (PID 1) aarch64 musl
#   system/apps/*.apk          launcher.apk (asteroid-apps/inicio), market2.apk, resto
#   system/manifest.json       versión + sha256 de cada archivo
#   system/files.txt           sha256, tamaño, grupo y ruta (lo lee el instalador)
#   system/restore-boot.sh, system/data/, system/storage/
#
# Uso: make-rom.sh VERSION INIT BOOTPATCH SALIDA.zip launcher.apk market2.apk [otras.apk…]
# Los APK extra se copian con su nombre en minúsculas. Una carpeta es una app
# en varias piezas: base.apk y sus split_*.apk.
set -euo pipefail
[ $# -ge 6 ] || { sed -n 2,12p "$0"; exit 2; }
version=$1 init=$2 bootpatch=$3 out=$(realpath -m "$4") launcher=$5 market=$6
shift 6
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

for f in "$init" "$bootpatch" "$launcher" "$market" "$@"; do
    [ -d "$f" ] && f=$f/base.apk
    [ -s "$f" ] || { echo "falta $f" >&2; exit 1; }
done
for f in "$init" "$bootpatch"; do
    file -b "$f" | grep -q "ARM aarch64.*statically linked" \
        || { echo "$f no es aarch64 estático: $(file -b "$f")" >&2; exit 1; }
done

# El recovery (TWRP) solo ejecuta el instalador desde la ruta fija de su
# formato de zip, META-INF/com/<fabricante>/android/. El nombre del
# fabricante se escribe en octal para no llevarlo como texto en el código.
meta="$work/META-INF/com/$(printf '\147\157\157\147\154\145')/android"
mkdir -p "$meta" "$work/system/apps" "$work/system/data" "$work/system/storage"
cp "$here/twrp/update-binary" "$here/twrp/updater-script" "$meta/"
installer="$meta/update-binary"
# Un solo identificador para el aviso de TWRP, el ramdisk y los registros.
build=${version##*-}
[[ "$build" =~ ^[a-zA-Z0-9._]+$ ]] || { echo "versión no válida: $version" >&2; exit 1; }
sed -i "s/^BUILD=.*/BUILD=$build/" "$installer"
sh -n "$installer"
cp "$bootpatch" "$work/bootpatch"
cp "$init" "$work/system/android2rust-init"
cp "$here/restore-boot.sh" "$work/system/restore-boot.sh"
cp "$launcher" "$work/system/apps/launcher.apk"
cp "$market" "$work/system/apps/market2.apk"
cp "$here/../../crates/apk/assets/camara.apk" "$work/system/apps/camera.apk"
for apk in "$@"; do
    name=$(basename "$apk" | tr 'A-Z ' 'a-z-')
    case "$name" in
        browser-4.0.2.apk) name=browser.apk ;;
        camera-4.0.2.apk|camera.apk|camera2.apk|camera2-17.apk|z17-camera2.apk|camara.apk) continue ;;
    esac
    [ ! -e "$work/system/apps/$name" ] || { echo "APK duplicado: $name" >&2; exit 1; }
    if [ -d "$apk" ]; then
        mkdir "$work/system/apps/$name"
        cp "$apk"/*.apk "$work/system/apps/$name/"
        continue
    fi
    cp "$apk" "$work/system/apps/$name"
done
chmod 755 "$work/bootpatch" "$work/system/android2rust-init" "$work/system/restore-boot.sh" \
          "$installer"

python3 -I - "$work/system" "$version" <<'EOF'
import hashlib, json, os, sys
root, version = sys.argv[1], sys.argv[2]
files = []
for d, _, names in os.walk(root):
    for n in sorted(names):
        p = os.path.join(d, n)
        files.append({"path": os.path.relpath(p, root),
                      "sha256": hashlib.sha256(open(p, "rb").read()).hexdigest(),
                      "size": os.path.getsize(p)})
files.sort(key=lambda f: f["path"])
json.dump({"name": "asteroid-rust-galaxy-m11", "version": version, "files": files},
          open(os.path.join(root, "manifest.json"), "w"), indent=2)
# "rescate": lo mínimo que también se copia a cache.
rescue = {f"apps/{n}.apk" for n in ("launcher", "market2", "packageinstaller", "es-file-explorer")}
rescue |= {"manifest.json", "restore-boot.sh"}
data = open(os.path.join(root, "manifest.json"), "rb").read()
files.append({"path": "manifest.json", "sha256": hashlib.sha256(data).hexdigest(), "size": len(data)})
with open(os.path.join(root, "files.txt"), "w") as out:
    for f in files:
        if any(c.isspace() for c in f["path"]):
            sys.exit(f"nombre con espacios: {f['path']}")
        group = "rescate" if f["path"] in rescue else "sistema"
        print(f["sha256"], f["size"], group, f["path"], file=out)
EOF

rm -f "$out"
(cd "$work" && zip -qr -X "$out" META-INF bootpatch system)
unzip -tq "$out" >/dev/null
echo "$out  $(stat -c %s "$out") bytes  sha256 $(sha256sum "$out" | cut -d' ' -f1)"
unzip -l "$out" | tail -1
