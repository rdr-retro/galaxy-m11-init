#!/usr/bin/env python3
"""Prepara un APK moderno para la ROM: python3 -I repack-apk.py ENTRADA SALIDA [ABI]

Deja solo las librerías nativas de ABI (todas si no se da) y guarda los DEX,
resources.arsc y .so sin comprimir y alineados: ASTEROID los usa mapeados
desde el fichero, sin copiarlos a memoria. No toca ningún contenido; la firma
v2 del APK deja de valer (los META-INF se conservan)."""
import sys, zipfile

src, dst = sys.argv[1:3]
abi = sys.argv[3] if len(sys.argv) > 3 else None
with zipfile.ZipFile(src) as a, zipfile.ZipFile(dst, "w") as b:
    for i in a.infolist():
        n = i.filename
        if abi and n.startswith("lib/") and not n.startswith(f"lib/{abi}/"):
            continue
        raw = n.endswith((".dex", ".so")) or n == "resources.arsc"
        out = zipfile.ZipInfo(n, (2020, 1, 1, 0, 0, 0))
        out.compress_type = zipfile.ZIP_STORED if raw else i.compress_type
        if out.compress_type == zipfile.ZIP_STORED:
            align = 4096 if n.endswith(".so") else 4
            pos = b.fp.tell() + 30 + len(n.encode())
            pad = -pos % align
            if 0 < pad < 4:
                pad += align
            if pad:  # campo extra de relleno, como zipalign
                out.extra = b"\x35\xd9" + (pad - 4).to_bytes(2, "little") + bytes(pad - 4)
        b.writestr(out, a.read(i))
