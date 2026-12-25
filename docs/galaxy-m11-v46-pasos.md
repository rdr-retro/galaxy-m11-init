# Galaxy M11 v46 — arreglo instalador v45

Fecha: 2026-12-22. La v45 falló en el M11 de Raúl:
«ERROR: android2rust-init no es ELF (magic ), boot NO tocado».

## Causa

El init del zip v45 SÍ es ELF aarch64 estático (14.914.920 bytes,
magic 7f454c46 verificado en el zip). El instalador descomprimía
todo el sistema (173 MB con WhatsApp) en /tmp de TWRP y después
lo duplicaba en cache con una copia stage: al llenarse tmpfs/cache,
el init quedaba vacío en el destino y la comprobación ELF abortó
sin tocar el boot. La v44 (27 MB) no tenía este problema de tamaño.

## Arreglo v46 (solo instalador, mismo sistema que v45)

- Cada archivo se extrae en streaming (`unzip -p`) directo a su
  destino `.new`, se verifica que no quede vacío y se renombra.
  Sin descomprimir todo en /tmp y sin copia stage duplicada.
- Comprobación ELF robusta: tamaño del init > 1 MB y magic leído
  con `dd | od`; el error ahora dice el tamaño. WhatsApp debe
  superar 100 MB o aborta sin tocar el boot.
- Mismo init, mismas 17 apps (Ajustes y WhatsApp 2.27.1.71
  incluidos) y misma bootanimation final que la v45.

## Verificado

- Simulación de extracción completa del zip v46 con la misma
  lógica del instalador: 17 APK, init 14.914.920 bytes magic
  7f454c46, WhatsApp 124.111.312 bytes.
- Zip 31 archivos, `unzip -t` OK, instalador BUILD=v46,
  manifest 0.1.0-v46,
  sha256 `3ea4d71f173b14016777f4671d98e5b13c4a25e9e3f0013611ca4cb5c6b41283`.
- Hardware M11 sin probar todavía.

## Instalar

TWRP → Install → v46 → reiniciar, sin wipe cache, cargando.
Si aborta, el error dirá el tamaño que quedó: foto de esa línea.
