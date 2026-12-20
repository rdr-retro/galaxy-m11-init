#!/bin/bash
# Empaqueta la ROM TWRP del Galaxy M11 (misma estructura que v28-v33):
#   META-INF/…/update-binary   instalador (comprueba todo antes de tocar el boot)
#   bootpatch                  helper aarch64 que parchea boot.img
#   system/android2rust-init   init (PID 1) aarch64 musl
#   system/apps/*.apk          launcher.apk (Éclair), market2.apk, resto
#   system/manifest.json       versión + sha256 de cada archivo
#   system/restore-boot.sh, system/data/, system/storage/
#
# Uso: make-rom.sh VERSION INIT BOOTPATCH SALIDA.zip launcher.apk market2.apk [otras.apk…]
# Los APK extra se copian con su nombre en minúsculas.
set -euo pipefail
[ $# -ge 6 ] || { sed -n 2,12p "$0"; exit 2; }
version=$1 init=$2 bootpatch=$3 out=$(realpath -m "$4") launcher=$5 market=$6
shift 6
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

for f in "$init" "$bootpatch" "$launcher" "$market" "$@"; do
    [ -s "$f" ] || { echo "falta $f" >&2; exit 1; }
done
for f in "$init" "$bootpatch"; do
    file -b "$f" | grep -q "ARM aarch64.*statically linked" \
        || { echo "$f no es aarch64 estático: $(file -b "$f")" >&2; exit 1; }
done

mkdir -p "$work/META-INF/com/google/android" "$work/system/apps" "$work/system/data" "$work/system/storage"
cp "$here/twrp/META-INF/com/google/android/update-binary" "$here/twrp/META-INF/com/google/android/updater-script" \
   "$work/META-INF/com/google/android/"
sh -n "$work/META-INF/com/google/android/update-binary"
cp "$bootpatch" "$work/bootpatch"
cp "$init" "$work/system/android2rust-init"
cp "$here/restore-boot.sh" "$work/system/restore-boot.sh"
cp "$launcher" "$work/system/apps/launcher.apk"
cp "$market" "$work/system/apps/market2.apk"
for apk in "$@"; do
    cp "$apk" "$work/system/apps/$(basename "$apk" | tr 'A-Z' 'a-z')"
done
chmod 755 "$work/bootpatch" "$work/system/android2rust-init" "$work/system/restore-boot.sh" \
          "$work/META-INF/com/google/android/update-binary"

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
json.dump({"name": "android2-rust-galaxy-m11", "version": version, "files": files},
          open(os.path.join(root, "manifest.json"), "w"), indent=2)
EOF

rm -f "$out"
(cd "$work" && zip -qr -X "$out" META-INF bootpatch system)
unzip -tq "$out" >/dev/null
echo "$out  $(stat -c %s "$out") bytes  sha256 $(sha256sum "$out" | cut -d' ' -f1)"
unzip -l "$out" | tail -1
