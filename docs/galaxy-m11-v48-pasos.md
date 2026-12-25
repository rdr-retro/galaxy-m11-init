# Galaxy M11 v48 — núcleo en cache, WhatsApp en NAND

Fecha: 2026-12-22. La v47 instaló pero al arrancar salió
«Sistema no encontrado en NAND interna»: el init monta userdata
en crudo y no vio el sistema que TWRP dejó en
`/data/media/0/android2rust` (probable cifrado FBE: TWRP lo ve
descifrado, el init no; sin confirmar hasta leer el log).

## Arreglo v48

- Núcleo (~42 MB: 16 apps con Ajustes y Market 2, init,
  manifest) en `/cache/android2rust`, ruta sin cifrar probada
  v11-v44. El instalador exige cache montada y >20 MB libres
  tras limpiar restos parciales v45/v46, o aborta sin tocar
  boot.
- WhatsApp 2.27.1.71 (124 MB, no cabe en cache) en la NAND
  interna: `/sdcard/android2rust/apps/whatsapp.apk`. El init lo
  busca como app extra si userdata monta legible; si va
  cifrado, el sistema arranca igual sin WhatsApp.
- Init: preferencia cache > NAND > SD; lista en el log qué se
  ve en `/data`, `/data/media/0` y sus `apps/` para confirmar
  si userdata va cifrado.
- Bootanimation final y resto del sistema igual que v45-v47.

## Verificado

- Init aarch64 musl estático recompilado (ring con clang
  `--target=aarch64-linux-musl`): 12.222.784 bytes,
  sha256 `1a09b8dfdbb2cf6239168a8fddaddf6e32d3df83c0608c00a746fc02972c7181`.
- Simulación completa del instalador (boot.img v2 falso,
  bootpatch host, cpio sustituto Python porque el host no
  tiene cpio; en TWRP va el de busybox): exit 0, núcleo en
  cache con 16 apps y sin WhatsApp, WhatsApp
  124.111.312 bytes en NAND, init ELF en cache, boot
  parcheado, escrito y verificado por sha256.
- Zip 31 archivos, `unzip -t` OK, instalador BUILD=v48,
  manifest 0.1.0-v48, 134.019.402 bytes,
  sha256 `9681cd39e137d7c1b1a991a0739aeade850ec8c7bb348a73f737bb701847cd7a`.
- Hardware M11 sin probar. Si WhatsApp no aparece en el
  cajón, es el cifrado de userdata: pedir
  `android2rust-init.log` de la memoria interna.

## Instalar

TWRP → Install → v48 → reiniciar, sin wipe cache, cargando.
No hace falta SD. Si aborta, foto de la línea de error.
