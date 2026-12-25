# Galaxy M11 v62 — la GPU dibuja la interfaz

Fecha: 2026-12-24. Lleva todo lo de la [v61](galaxy-m11-v61-pasos.md) y se
instala encima; datos y apps se conservan.

## Qué añade

- **La GPU dibuja** pantallas, lienzos de las apps, bloqueo y animación de
  carga (`gpu.rs`, `record.rs`, `tools/galaxy-m11/gpu/motor.c`). La CPU solo
  pinta mientras el motor arranca o si falla.
- **Seguro:** si el teléfono se cuelga en los primeros 20 s de la GPU, el
  arranque siguiente pinta con la CPU y el de después lo vuelve a intentar.
- **Apps en varias piezas:** `apps/NOMBRE/base.apk` con sus `split_*.apk`.
- Las apps propias (Wi-Fi incluida) salen en español.

## Comprobado

- Fotogramas grabados del sistema, repetidos en el M11: inicio, cajón, Ajustes
  y carga a 60 fps. En el PC, 566 pruebas bien y 0 mal.
- Arranque en qemu e instalación simulada v61 → v62 con los datos intactos.

## Sin comprobar o pendiente

- El motor dentro del sistema en marcha solo se puede ver en el teléfono.
- 3D de apps de 64 bits: el teléfono solo trae controladores de 32.
- Sigue el banco de pruebas por USB; se quita al acabar con la GPU.
