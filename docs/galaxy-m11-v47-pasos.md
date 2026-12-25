# Galaxy M11 v47 — sistema en NAND interna

Fecha: 2026-12-22. La v46 falló en el M11 de Raúl:
«ERROR: no pude extraer system/apps/whatsapp.apk (¿sin espacio?),
boot NO tocado». La cache es pequeña y el sistema de 173 MB
(WhatsApp 124 MB) no cabe en ella. Raúl no tiene SD externa.

## Arreglo v47

- Sistema completo en la NAND interna: el instalador lo deja en
  `/sdcard/android2rust` de TWRP, que es userdata
  (`/data/media/0/android2rust`). Nada en SD externa.
- El init busca `PARTNAME=userdata` en sysfs, monta `/data`
  (f2fs/ext4) y prefiere el sistema de la NAND interna antes que
  cache/SD, para que un sistema parcial viejo nunca lo tape.
- El instalador limpia el sistema parcial v45/v46 de cache
  (apps e init fuera; logs y datos quedan) y muestra `df` de la
  NAND y de cache antes de extraer.
- Mismas 17 apps que v45/v46: Ajustes, WhatsApp 2.27.1.71,
  Launcher Éclair, Market 2 y bootanimation final.

## Verificado

- Init aarch64 musl estático recompilado: 12.217.640 bytes,
  sha256 `8449c12e33978f47c4ce48f829b06ca71d2244c24246c37cee9a14b72f261385`.
- Simulación completa del instalador (boot.img falso v2,
  bootpatch host, cpio sustituto Python porque el host no tiene
  cpio; en TWRP va el de busybox): instala el sistema entero en
  la NAND simulada (WhatsApp 124.111.312 bytes, init ELF),
  limpia el parcial de cache conservando el log, parchea el
  boot, lo escribe y lo verifica por sha256. Exit 0.
- Zip 31 archivos, `unzip -t` OK, instalador BUILD=v47,
  manifest 0.1.0-v47,
  sha256 `0ba351526e99b4271b327bae3a32e2204afe8e797b36d017a04dd6b1b5133634`.
- Hardware M11 sin probar: montar userdata sin cifrar al
  arrancar es la parte nueva. Si no monta, el log queda en
  cache y en `android2rust-init.log` de la memoria interna.

## Instalar

TWRP → Install → v47 → reiniciar, sin wipe cache, cargando.
No hace falta SD. Si aborta, foto de la línea de error.
