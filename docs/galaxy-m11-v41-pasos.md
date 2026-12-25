# Galaxy M11 v41 — pasos y estado de la cámara

Fecha: 2026-12-20 (Europe/Madrid). Autorización de Raúl: «Autorizo todo»
(descargar v40 de ambos repos conservando binarios, compilar, cámara,
captura, zip v41, .md y push).

## Estado honesto de la cámara

**La cámara aún no captura un frame real. No se finge.**
`Camera.open()` sigue fallando sin servicio de cámara, como en v40.
La v41 es el paso previo imprescindible: sonda automática de solo
lectura que, al arrancar en el M11, inventaría el vendor de Samsung
(HAL de cámara y su versión VINTF, proveedor, daemon Qualcomm, ABI
32/64) y los nodos binder/hwbinder/ion/video/media, guardando el
informe en `/cache/android2rust/camera-probe.txt`. Con ese informe se
decide la mini-capa vendor (tipo Halium) sin adivinar. Sin inventario
en hardware, ejecutar binarios del fabricante a ciegas no es viable:
faltan bionic, hwservicemanager, gralloc y propiedades Android.

## Pasos

1. Remoto revisado: sistema v40 `2b0c509` e init v40 `9b71501`,
   21:15 CET. Local ya traía v40 aplicado conservando binarios
   locales (APK, fuentes, iconos, bootanimation); no se hizo reset.
2. Código v41: `super_camera::probe_and_store()` (hilo de fondo a
   los 5 s del arranque, sin competir con el escritorio), bloqueo
   mutuo con `mountsuper`, líneas de cámara del manifiesto VINTF en
   el inventario, log `loop v41`, instalador `BUILD=v41`.
   No se ejecutan binarios del fabricante ni se monta /vendor.
3. Init compilado: `cargo build --release -p galaxy-m11-init
   --target aarch64-unknown-linux-musl` (rust-lld). ELF aarch64
   estático, 9.190.440 bytes, sha256
   `e21a517f7f439e0328c9c2f966a1348d200c915fee5cfbbe281e8f2f3ae23c17`.
4. Host ruta M11 compilado (`apk-run`, sin SQLite, TLS) y captura
   720×1560 densidad 2 con Launcher Éclair: ciclo de vida sin
   excepciones (`galaxy-m11-v41-inicio-720x1560.png`).
5. Empaquetado con `tools/galaxy-m11/make-rom.sh` 0.1.0-v41:
   init nuevo, bootpatch aarch64 de la v33, 16 APK del corpus local
   (Launcher Éclair, Market 2, ES, básicas; cámara/navegador del
   corpus local, las APK ICS 4.0.2 de v39/v40 no están en este clon).
   Zip: 27.315.067 bytes, 30 archivos, `unzip -t` OK, sha256
   `2b70939b8effc5ac5fe4a2bd7d563ce475114af0d0594685fa00fc0ca953390e`.
6. Push de texto a GitHub (binarios fuera, como siempre).

## Instalar y siguiente paso

TWRP → Install → `galaxy-m11-android2rust-twrp-v41.zip` → reiniciar.
**Sin wipe cache**, móvil cargando. Tras arrancar, el informe queda
en `/cache/android2rust/camera-probe.txt` (también por puente USB
con `asteroid-ctl --target usb mountsuper`). Con ese informe:
mini-capa vendor solo cámara y primer frame real.
