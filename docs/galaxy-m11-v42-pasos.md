# Galaxy M11 v42 — cámara: diagnóstico accionable

Fecha: 2026-12-20. Raúl: «En el v41 la cámara no funciona continúa arreglandolo».

## Estado honesto
La cámara aún NO captura frame real. No se finge. Falta el probe de su
teléfono: sin inventario HAL real, arrancar la mini-capa vendor sería a ciegas.
Búsqueda pública: sin inventario HAL del M11 publicado; confirmado m11q,
msm8953/SDM450, apps 32-bit, Treble con particiones dinámicas.

## Qué trae v42
- Sonda v41 mejorada: resumen al principio de camera-probe.txt
  (proveedor HAL, mm-qcamera, hwservicemanager, linker, gralloc, VINTF: SI/NO)
  y siguiente paso escrito en el propio informe.
- Inventario ampliado: hwservicemanager, servicemanager, gralloc.
- Copia exportable fácil: /external_sd/camera-probe.txt (SD, visible en
  TWRP/PC) además de /cache/android2rust/camera-probe.txt.
- Tests sonda 3/3. Init aarch64 musl estático 9.192.504 bytes,
  sha256 6bc1873ed174dc11fbf68d587f443ac63d025d5dd04b44b9a33742fc77cbab0e.
- Captura host 720x1560 sin excepciones. Zip 27.316.278 bytes, 30 archivos,
  unzip -t OK, sha256 8eef169d4f74e40657059f1e952273305eb9424848b2ff87d92758e4845fc9aa.

## Instalar y siguiente paso
TWRP → Install → v42 → reiniciar, sin wipe cache, cargando.
Esperar ~10 s tras el escritorio y enviar camera-probe.txt de la SD.
Con él: mini-capa vendor (bionic+binder+hwservicemanager+HAL) y primer frame.
