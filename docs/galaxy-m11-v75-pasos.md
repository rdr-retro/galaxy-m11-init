# Galaxy M11 v75 — compilado con lo que de verdad se usa

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

- **Compilación guiada por perfil + LTO `thin`**. Hasta la v74 iba sin LTO. Pasos:
  1. Compilar el init ARM con `-C profile-generate=/out/pgo`.
  2. Usarlo bajo `qemu-aarch64` con el guion de prueba (`A2R_PRUEBA`): Ajustes, listas,
     Reloj, Calendario, Archivos y tienda. El perfil cuenta pasos, no tiempo: vale emulado.
  3. `llvm-profdata merge` (componente `llvm-tools` de rustup, misma versión de LLVM).
  4. Recompilar con `-C profile-use=…` y `CARGO_PROFILE_RELEASE_LTO=thin` (unos 8 min).
  Un perfil algo viejo sigue valiendo: lo que haya cambiado se compila sin él.
- **Apps guardadas** (`background.rs`, `room_for`): eran 3 como mucho; ahora de 1 a 8 según
  `MemAvailable` y los objetos vivos.
- **`frame_fingerprint`**: 1024 puntos por imagen (eran 4096), con paso impar.
- Pendiente: la tienda tiene la pantalla parada unos 22 s la primera vez (es cálculo en el
  hilo principal, no espera).
