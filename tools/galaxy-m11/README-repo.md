# ASTEROID para el Galaxy M11

*Nosotros interpretamos, no copiamos.*

Un sistema escrito en Rust que arranca directamente sobre el kernel de un Samsung Galaxy M11 (SM-M115F), sin
Android debajo, y ejecuta aplicaciones de Android 2.0 a 17 con su propio intérprete.

Aquí están el **código completo del M11** y sus **actualizaciones**. El proyecto general, con la versión de
escritorio, está en [Asteroid-Rust](https://github.com/rdr-retro/Asteroid-Rust); este repositorio se genera
desde allí en cada versión con `tools/galaxy-m11/export-repo.sh`.

## Qué hay

| Carpeta | Contenido |
|---|---|
| `crates/galaxy-m11-init` | El programa que arranca el teléfono: pantalla, táctil, GPU, Wi-Fi, cámara, energía y actualizaciones |
| `crates/vm`, `crates/apk`, `crates/dex`, `crates/arm`, `crates/binder` | El intérprete, los APK y sus recursos |
| `crates/ota`, `crates/power`, `crates/bridge` | Actualizaciones firmadas, batería y puente USB (`asteroid-ctl`) |
| `asteroid-apps`, `asteroid-framework` | Apps propias (inicio, bloqueo, Wi-Fi, actualizaciones) y motores |
| `tools/galaxy-m11` | Crear la ROM para TWRP y las actualizaciones |
| `docs`, `project-documentation` | Pasos de cada versión y cómo funciona por dentro (en inglés) |

## Actualizar el teléfono

**Ajustes > About device > Updates.** El teléfono solo acepta versiones con nombre
`asteroid-ota-galaxy-m11-vNN` y firma válida. La primera instalación se hace con TWRP:
[`docs/galaxy-m11.md`](docs/galaxy-m11.md).

## Compilar

Hacen falta Rust, el destino musl y un compilador de C para aarch64 (lo usan HTTPS y SQLite):

```bash
rustup target add aarch64-unknown-linux-musl
tools/galaxy-m11/get-assets.sh   # baja de AOSP los iconos, las fuentes y el fondo
export CARGO_PROFILE_RELEASE_PANIC=unwind CARGO_PROFILE_RELEASE_OPT_LEVEL=3
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
cargo build --release -p galaxy-m11-init --target aarch64-unknown-linux-musl
```

El resultado es `target/aarch64-unknown-linux-musl/release/android2rust-init`.

## Avisos

- Solo para el SM-M115F. Es un experimento: haz antes una copia y ten a mano la ROM oficial.
- No incluye aplicaciones de terceros ni controladores del fabricante.
- Licencia en [`LICENSE`](LICENSE); lo que viene de otros proyectos, en [`NOTICE`](NOTICE).
