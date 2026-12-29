#!/bin/bash
# Deja en DESTINO (un clon de rdr-retro/galaxy-m11-init) el código completo del M11.
# Uso: export-repo.sh DESTINO
# Solo copia lo que está en el último commit; no hace commit ni sube nada.
set -euo pipefail
[ $# -eq 1 ] && [ -d "$1/.git" ] || { sed -n 2,4p "$0"; exit 2; }
out=$(realpath "$1"); cd "$(dirname "$0")/../.."
[ -z "$(git -C "$out" status --porcelain)" ] || { echo "$out tiene cambios sin guardar" >&2; exit 1; }
crates=(apk arm binder bridge dex galaxy-m11-init liquid-glass ota power vm)
paths=(.cargo .gitignore LICENSE NOTICE Cargo.toml vendor asteroid-apps asteroid-framework tools/galaxy-m11
    project-documentation docs/asteroid-bridge.md)
for c in "${crates[@]}"; do paths+=("crates/$c"); done
mapfile -t -O ${#paths[@]} paths < <(git ls-tree --name-only HEAD docs/ | grep '^docs/galaxy-m11')
git -C "$out" rm -rq --ignore-unmatch .
git archive HEAD "${paths[@]}" | tar -x -C "$out"
cp "$out/tools/galaxy-m11/README-repo.md" "$out/README.md"
members=$(printf '"crates/%s", ' "${crates[@]}")
sed -i "s#^members = .*#members = [${members%, }]#" "$out/Cargo.toml"
git -C "$out" add -A
echo "$(git -C "$out" ls-files | wc -l) archivos desde $(git rev-parse --short HEAD)"
