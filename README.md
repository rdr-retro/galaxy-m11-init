# galaxy-m11-init — android2-rust como init en el Galaxy M11

Init en Rust (PID 1) que arranca android2-rust directamente sobre el
kernel stock de Samsung en un Galaxy M11 (SM-M115F), sin Android
debajo. Probado en hardware real el 2026-12-18: escritorio del
Launcher original de Android 2.2 Froyo pintado en el teléfono.

## Qué es

- Binario aarch64 musl estático (`android2rust-init`), sin
  dependencias dinámicas.
- Como PID 1 monta `/proc`, `/sys` y `/dev`, busca el sistema en
  `/cache/android2rust` (o en la SD externa), abre el framebuffer
  MDSS (`/dev/graphics/fb0`) y el táctil evdev
  (`/dev/input/event*`), y arranca el Launcher Froyo 2.2 con la
  barra de notificaciones blanca clásica.
- Render nativo a 720×1560 (densidad 2.0) desde la v13, con caché
  de fondo/iconos y repintado solo cuando algo cambia.
- Tacto 1:1 con scroll por arrastre e inercia, multitouch por
  slots; atrás = atrás, inicio = inicio, menú = menú.
- Nunca sale: si algo falla, pinta el error en pantalla y deja log
  en `/cache/android2rust/init.log` y en la SD externa
  (`android2rust-init.log`, `android2rust-stage.txt`).
- Arranque directo al escritorio: sin test de colores ni
  vibraciones de diagnóstico (v14); el error solo se pinta si
  algo falla.

El código completo es `src/main.rs` en esta carpeta. Depende de
los crates `android2-apk`, `android2-vm` y `asteroid-bridge` de
android2-rust (`../apk`, `../vm`, `../bridge`), así que se compila
dentro de ese workspace (`crates/galaxy-m11-init`).

## v34

- **Puente USB ASTEROID**: el móvil aparece en Ubuntu como puerto
  serie «ASTEROID» y `asteroid-ctl` lo maneja (capturas, toques,
  teclas, abrir apps midiendo tiempos de carga, fotogramas, memoria,
  log y errores). Ver `docs/asteroid-bridge.md` y la regla udev
  `tools/99-asteroid-bridge.rules`.
- Botón Menú clásico (KEYCODE_MENU) y recientes con Inicio mantenido.
- La bootanimation se embebe solo si están los 60 PNG en
  `assets/bootanimation/` (`build.rs`); si no, arranque en negro.
- `tools/make-rom.sh` empaqueta el zip TWRP con `manifest.json`.

## Compilar

Necesitas Rust con el target musl aarch64:

```bash
rustup target add aarch64-unknown-linux-musl
RUSTFLAGS="-C linker=rust-lld" cargo build --release \
  -p galaxy-m11-init --target aarch64-unknown-linux-musl
```

El binario queda en
`target/aarch64-unknown-linux-musl/release/android2rust-init`.

## Instalar en el M11

No se instala suelto: va dentro del zip flasheable por TWRP que
preparan las herramientas de `tools/galaxy-m11/` en este repo
(instalador, parcheo del boot y restauración). Resumen:

1. Bootloader desbloqueado y TWRP en el SM-M115F.
2. Vbmeta con verificación desactivada y firmado (el vacío sin
   firmar lo rechaza Samsung con «No sign info»).
3. Backup en TWRP y copia del boot original en la SD.
4. TWRP → Install → zip `galaxy-m11-android2rust-twrp-v15.zip`
   (o la versión vigente). Sin wipe cache: el sistema vive en
   `/cache/android2rust`.
5. Reiniciar y pulsar Power en el aviso de bootloader
   desbloqueado. Esperado: logo Samsung y directamente el escritorio
   Froyo a pantalla completa, sin colores ni vibraciones, con la
   barra de navegación blanca abajo.

El instalador parchea solo el ramdisk del boot (kernel Samsung
intacto), corrige `skip_initramfs → want_initramfs` y verifica la
escritura por SHA-256. Para volver: restaurar la copia del boot
desde TWRP o flashear la ROM oficial por Odin.

Guía completa, historial de versiones v1–v15 y riesgos:
[`docs/galaxy-m11.md`](../../docs/galaxy-m11.md).

## Repo propio

Copia de este crate en
<https://github.com/rdr-retro/galaxy-m11-init> (`main`), con la
guía en `docs/galaxy-m11.md`. Ojo: el crate depende de `../apk`
y `../vm` de android2-rust, así que se compila dentro de ese
workspace; el repo propio es el escaparate del init.

## Avisos

- Solo SM-M115F. En otro modelo puede no arrancar.
- Sin red, sonido ni telefonía de momento; la GPU Adreno no se
  puede usar desde el init porque sus drivers EGL necesitan el
  HAL de Android.
- Es un experimento: hazlo en un móvil de trasteo, con backup y
  la ROM oficial a mano.
