# Galaxy M11 v43 — cámara: mini-capa vendor real

Fecha: 2026-12-20. Raúl: «hazlo espero que funcione». Sin parches ni sondas.

## Estado honesto
La cámara aún NO captura frame real en host (no hay M11 aquí) y no se finge.
V43 es el primer arranque real de la mini-capa vendor en el teléfono; el
resultado se lee en `/external_sd/camera-hal.txt` y `camera-hal.log`.

## Investigación (fuentes)
- Dump m11q (SM-M115F): builds Android 11 `M115FXXU2BUI3` y 12
  `M115FXXU5CWE3`, con `all_files.txt` y carpeta `vendor`:
  https://dumps.tadiphone.dev/dumps/samsung/m11q/tree/?h=m11qnsxx-user-11-RP1A.200720.012-M115FXXU2BUI3-release-keys
  La lista exacta de archivos de cámara no se pudo leer desde aquí
  (plain/clone fallaron); por eso v43 descubre el proveedor HAL en el
  propio vendor del teléfono en vez de inventar nombres.
- Logs de Raúl v40-v42: devtmpfs falla errno 19 (sin devtmpfs en el
  kernel), por eso `/dev/binder` no existía; vendor va dentro de `super`.

## Qué hace v43 al arrancar (5 s tras el escritorio, en fondo)
1. Crea nodos desde sysfs: binder, hwbinder, vndbinder, ion, ashmem,
   vídeo/media/v4l-subdev, kgsl.
2. Monta desde `super` (LP+dm lineal, ext4 ro,noload, con exec):
   `/vendor`, `/system`, `/product`, `/odm`. Persistente, no se desmonta.
3. Lista en el log los binarios `*camera*` reales de vendor/system y las
   líneas de cámara del VINTF manifest.
4. Arranca en orden Android: servicemanager, hwservicemanager,
   mm-qcamera-daemon (vendor o system) y cada
   `android.hardware.camera.provider@*-service*` de `/vendor/bin/hw`.
5. A los 3 s dice qué servicios siguen vivos y cuáles murieron (con su
   salida en `camera-hal.log`); comprueba registro con `lshal`/`service list`
   del propio sistema si existen.
6. Informe en `/external_sd/camera-hal.txt` + `.log` y en cache.

## Verificado aquí
- Tests init 10/10. Init aarch64 musl estático 9.264.304 bytes,
  sha256 c8adbba3bb9c31a2a0ceb0d9fb4279fa6951b9ec6e7ce5b84f9db40ea10286b5.
- Captura host Launcher sin excepciones (320x480, ruta apk-run).
- Zip 27.349.436 bytes, 30 archivos, `unzip -t` OK,
  sha256 e5a8a486c4a4423fb352f28d553f3754f49c44ee153eb3c953a79e86aee061c8.
  Mismo sistema/apps que v42, init e instalador BUILD=v43 nuevos.

## Instalar y siguiente paso
TWRP → Install → v43 → reiniciar, sin wipe cache, cargando.
Esperar ~15 s tras el escritorio, abrir Cámara y enviar
`/external_sd/camera-hal.txt` y `camera-hal.log`.
Si el proveedor HAL queda vivo y registrado, el siguiente paso es el
cliente HIDL que pida el primer frame; si muere, su error exacto dirá
qué pieza falta (propiedades, gralloc, SELinux…).
