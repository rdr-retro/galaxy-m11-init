# Galaxy M11 v44 — última de GitHub (ace3c11)

Fecha: 2026-12-21. Raúl: descargar última de GitHub y preparar ROM M11.

## Cambios que trae (desde v43, commits de Claude)
- Código nativo real: enlazador ELF Android, bionic y JNI en Rust;
  WhatsApp oficial completa Application.onCreate en host (ace3c11).
- Perfil moderno minSdk>19, SystemUI/cortina Android 17, renombre a
  Asteroid-Rust (crates asteroid-*), Peek carga sus datos.
- galaxy-m11-init sin cambios (19739d7, v43).

## Arreglo nuestro para compilar en M11
El código nativo usaba símbolos glibc (mallinfo2, __clear_cache) que no
existen en musl: en musl mallinfo devuelve ceros y el vaciado de caché
aarch64 se hace con dc cvau/ic ivau. Sin esto el init no enlazaba.

## Verificado aquí
- Init aarch64 musl estático 10.895.856 bytes,
  sha256 2e9e0bf518d83ed4f407145b74d692d4ab30859e3232babdcff4954edfb28da7.
- bootpatch aarch64 estático compilado de tools/galaxy-m11/bootpatch.rs.
- Captura host Launcher 320x480 sin excepciones de ciclo de vida;
  ojo: barra SystemUI 17 y escritorio sin iconos (dispatchDraw sin
  implementar en Workspace/DragLayer, registrado en log).
- Zip 27.960.417 bytes, 30 archivos, unzip -t OK, instalador BUILD=v44,
  manifest 0.1.0-v44, 16 apps,
  sha256 1d47238eeaf1a0f25dd244d02f384ed291fa382133a90f87a9f466fa41a12644.
- Hardware M11 sin probar: falta el dedo de Raúl.

## Instalar
TWRP → Install → v44 → reiniciar, sin wipe cache, cargando.
