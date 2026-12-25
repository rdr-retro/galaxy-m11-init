# Galaxy M11 v33 — pasos de la ROM, de principio a fin

Fecha: 2026-12-20 (Europe/Madrid). Encargo de Raúl: empezar de nuevo la v33
documentando todos los pasos hasta completar y empaquetar la ROM.
Autorización previa de Raúl: «Sí, autorizo descargar, compilar y preparar la v33».

## Paso 0. Estado de partida

- ROM anterior entregada: v32 (`galaxy-m11-android2rust-twrp-v32.zip`,
  27 MB, sha256 `35c9c8b5…`), con los 4 commits de Claude de la mañana
  (hilos Java reales, GC, instalador de paquetes, apk-audit).
- Commit nuevo en GitHub tras la v32, revisado antes de empezar:
  `01caa49`, 14:53 CET, de Claude: «Recursos gráficos: formas vectoriales,
  nine-patch compilados y drawables por código». Toca la VM gráfica, así que
  afecta a la ruta del M11; no toca el init ni el instalador.
- La primera pasada de v33 se paró a petición de Raúl («Para de hacer la
  rom») y se empieza de nuevo desde aquí, documentándolo todo en este archivo.

## Paso 1. Revisar el clon local antes de tocar nada

- Clon: `~/workspace/goals/open-linux-based-operating-system/hidden_files/asteroid-rust`,
  rama `apk-open`.
- `git status`: HEAD local `9b15d96` «Recursos gráficos: formas vectoriales,
  nine-patch compilados y drawables por código» (el commit de Claude ya
  aplicado sobre la v32 en la pasada parada), con 2 archivos modificados sin
  commitear de aquella pasada: `crates/galaxy-m11-init/src/main.rs` (solo el
  texto del log `loop v32` → `loop v33`) y el instalador TWRP
  `tools/galaxy-m11/twrp/update-binary` (solo
  textos v32 → v33). Se revisan con `git diff` antes de reutilizarlos: son
  exactamente el cambio de versión que necesita la v33, nada más.
- Inventario de binarios locales que GitHub no lleva y que no se deben perder
  al sincronizar: APK del sistema (Launcher Éclair 2.0 `launcher.apk`,
  Market 2, ES File Explorer y las apps básicas), fuentes Droid Sans, iconos
  Froyo de la barra de estado, wallpaper y fotogramas de la bootanimation
  «asteroid» de Raúl. Viven en el clon local y dentro de los zips v28–v32.

## Paso 2. Descargar la última versión de GitHub

(Se rellena al ejecutar cada paso, con el resultado real.)

- `git fetch origin apk-open`: remoto en `01caa49` (2026-12-20 14:53:46 CET,
  «Recursos gráficos: formas vectoriales, nine-patch compilados y drawables
  por código»), sobre `3f62257` (la nota de la v32 ya subida).
- Comparación local contra remoto (`git diff HEAD FETCH_HEAD`): el código es
  idéntico; en local hay además 98 archivos que GitHub no lleva (binarios:
  60 fotogramas de bootanimation, fuentes Droid Sans, iconos de barra,
  wallpaper, APK de android-app, workflow local) y 2 cambios de modo de
  archivo. Es decir: el commit de Claude ya está aplicado en el clon local
  como `9b15d96` sin perder ningún binario. No se hace reset ni pull encima,
  que borraría esos binarios.
- Qué trae el commit (10 archivos, +1.389/−199): nuevo
  `crates/vm/src/shape.rs`, `<shape>`/`GradientDrawable` vectoriales al
  tamaño real de la vista, layer-list/inset conservando capas, nine-patch
  compilados de aapt, drawables por código con estados, volcado XML en
  `apk-res` y ajustes en `layout.rs`/`android.rs`/`gui.rs`/`png.rs`.

## Paso 3. Subir la versión a v33 en el código

- `crates/galaxy-m11-init/src/main.rs`: el log de arranque pasa a
  «loop v33: recursos gráficos vectoriales/nine-patch, …» (el resto igual:
  arranque interactivo, presupuesto por frame, arrastre del tirador,
  bootanimation en negro, sin precarga, multitarea acotada, batería real).
- Instalador TWRP `update-binary`: textos y archivos de registro v32 → v33
  (mensaje de instalación, `install-v33.txt`, diag, `android2rust-version`,
  log de instalación). Sin cambios de lógica: sigue comprobando
  `launcher.apk` Éclair, Market 2, init y manifest, y abortando sin tocar el
  boot si falta algo.
- Revisado con `git diff`: 2 archivos, solo textos de versión.

## Paso 4. Compilar el init del M11 (aarch64 musl estático)

Comando (el documentado en `docs/galaxy-m11.md`):
`RUSTFLAGS="-C linker=rust-lld" cargo build --release -p galaxy-m11-init --target aarch64-unknown-linux-musl`
El init lleva la VM sin SQLite (`default-features = false`) y con TLS
(rustls), igual que en el teléfono.
- Resultado: compiló en 3 min 48 s (125 warnings conocidos de `asteroid-vm`,
  ningún error). Init nuevo: 8.489.024 bytes, ELF aarch64 musl estático,
  sha256 `52b3c9f7d8f11ef088e1df7b65442fe2a0f4a9b5ee478c687ba9b41d139ca330`.
  (En la v32 el init era 8.449.368 bytes: crece por los recursos gráficos.)

## Paso 5. Compilar la ruta host igual que el M11 y capturar

- Host sin SQLite y con TLS, como el teléfono:
  `cargo build --release -p asteroid-apk --bin apk-run --no-default-features --features window,tls`
  Resultado: compila sin errores.
- Captura de inicio a 720×1560, densidad 2, con barra de navegación,
  Launcher Éclair real y las 14 apps del sistema instaladas con `--install`
  (Market 2, ES File Explorer y las básicas), desde los APK del paquete v32:
  `galaxy-m11-v33-inicio-720x1560.png`. Log: «RESULTADO: ciclo de vida
  completado sin excepciones». Se ve el escritorio Éclair con widget Analog
  clock, iconos con etiqueta, tirador de cajón clásico y barras anchas.
- Secuencia de uso simulada con clics reales: abrir cajón con el tirador,
  atrás, abrir ES File Explorer desde el escritorio, Home. Resultado: ciclo
  completado sin excepciones (avisos internos conocidos de ES en el log, sin
  tumbar nada).
- Tests: la suite de librería `asteroid-vm` + `asteroid-apk` en release no
  terminó de compilar en 110 s y se cortó, igual que en v27–v32. No se da
  por verde. Lo verificado es la compilación del init y del host y la
  secuencia anterior sin excepciones.

## Paso 6. Empaquetar la ROM v33

- Base del paquete: el sistema de la v32 (mismos APK, fuentes, iconos,
  wallpaper y `bootpatch` aarch64, que no cambian en esta versión),
  descomprimido en una carpeta de trabajo.
- Se sustituye `system/android2rust-init` por el init v33 recién compilado.
- Se sustituye el instalador `META-INF/com/<fabricante>/android/update-binary`
  por el del repo con textos v33.
- `system/manifest.json`: versión `0.1.0-v32` → `0.1.0-v33` (los sha256 de
  apps y assets no cambian porque esos archivos no cambian).
- Carpetas vacías `system/data/` y `system/storage/` como en la v32.
- Permisos de ejecución en `bootpatch`, `update-binary` y el init.
- Zip final: `galaxy-m11-android2rust-twrp-v33.zip`, misma estructura que
  la v32 (65 archivos: instalador, `bootpatch`, `system/` con init, 15 APK,
  fuentes, iconos, wallpaper, manifest y restore-boot.sh).

## Paso 7. Verificar el zip

- Sintaxis del instalador comprobada con `sh -n`: OK.
- El instalador comprueba antes de tocar el boot que existen
  `apps/launcher.apk`, `apps/market2.apk`, `android2rust-init` y
  `manifest.json`, que el init y `bootpatch` son ELF ejecutables, y aborta
  sin escribir si falta algo. Los 4 archivos están en el zip.
- Integridad: `unzip -t` sin errores. Contenido: 65 archivos,
  43.436.898 bytes sin comprimir, igual estructura que la v32.
- Zip final: 27.456.770 bytes, sha256
  `a5ae5a526a719104691b02bbb19f312e9ad3f5505c593c57e8c436b43bb195e8`.
- Dentro van verificados: init v33 nuevo (8.489.024 bytes), `bootpatch`
  aarch64, Launcher Éclair 2.0, Market 2 e instalador con textos v33.

## Paso 8. Subir a GitHub

- Solo texto, como siempre: el conector no sube binarios (APK, fuentes,
  iconos y bootanimation quedan en local y dentro del zip).
- Archivos: `crates/galaxy-m11-init/src/main.rs`,
  `tools/galaxy-m11/twrp/update-binary`,
  nota de la v33 en `docs/galaxy-m11.md` y este documento de pasos en
  `docs/galaxy-m11-v33-pasos.md`, a `rdr-retro/Asteroid-Rust` rama `apk-open`.
- El repo `galaxy-m11-init` no se toca en esta versión: el init solo cambia
  el texto del log de versión, y el binario nuevo ya va dentro del zip.

## Cómo instalarla en el M11

TWRP → Install → `galaxy-m11-android2rust-twrp-v33.zip` → reiniciar → Power
en el aviso de bootloader. **Sin wipe cache** (el sistema vive en
`/cache/android2rust`), móvil cargando.

## Qué falta / honesto

- Sin probar en hardware todavía: falta el toque de Raúl en el M11.
- Suite completa de tests en release sin terminar de compilar, no dada por
  verde (paso 5).
- Lo nuevo de la v33 frente a la v32 es solo el commit de recursos gráficos
  de Claude; el resto del sistema es el de la v32.
